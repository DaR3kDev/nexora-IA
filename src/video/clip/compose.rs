//! A clip being edited: trim, format, subtitles, music and a picture on top.
//!
//! The preview and the exported file are made by the same FFmpeg filters, only at another
//! size, so what the user sees is what they get. Nothing is kept in memory: FFmpeg reads
//! the original video from the wanted second and sends the result.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nexora_ui::TextLook;

use crate::infra::home;
use crate::infra::process::{command, is_cancelled, run};
use crate::video::clip::editor::{Layout, reframe};
use crate::video::clip::quality::{Quality, even};
use crate::video::media::{self, encoder::EncoderConfig};
use crate::video::subtitles::{self, Cue, Style, look};

pub const PREVIEW_FPS: u32 = 30;
pub const PREVIEW_RATE: u32 = 48_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub path: PathBuf,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right, 4 centre.
    pub place: usize,
    /// Share of the frame's width.
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Composition {
    pub source: PathBuf,
    /// Size of the source as shown.
    pub frame: (u32, u32),
    pub has_audio: bool,
    /// Stretch of the source, in seconds.
    pub start: f64,
    pub end: f64,
    pub layout: Layout,
    pub quality: Quality,
    /// Pixels of the screen the preview fills: with fewer it looks blurry, more are wasted.
    pub screen: (u32, u32),
    /// Lines in source time; empty = no subtitles.
    pub cues: Vec<Cue>,
    pub text_size: usize,
    pub text_position: usize,
    pub look: TextLook,
    /// Volume of the video itself (1.0 = as recorded).
    pub voice: f32,
    /// Repeated until the clip ends.
    pub music: Option<(PathBuf, f32)>,
    pub picture: Option<Picture>,
}

fn arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

impl Composition {
    pub fn length(&self) -> f64 {
        (self.end - self.start).max(0.1)
    }

    fn style(&self) -> Style {
        Style::new(self.layout, self.frame)
            .following(self.look.follow)
            .adjusted(self.text_size, self.text_position)
    }

    /// Size of the exported video.
    fn size(&self) -> (u32, u32) {
        self.quality.size(self.layout, self.frame)
    }

    pub fn preview_size(&self) -> (u32, u32) {
        let (w, h) = self.size();
        let (w, h) = (w as f64, h as f64);
        let scale = (self.screen.0 as f64 / w)
            .min(self.screen.1 as f64 / h)
            .min(1.0);
        let side = |side: f64| (side * scale).round().max(2.0) as u32;
        (side(w), side(h))
    }

    /// The subtitles seen from `from` seconds into the clip.
    fn ass(&self, from: f64) -> Option<String> {
        let cues: Vec<Cue> = self
            .cues
            .iter()
            .filter(|c| c.is_inside(self.start, self.end) && !c.text.trim().is_empty())
            .cloned()
            .collect();
        (!cues.is_empty())
            .then(|| subtitles::render(&cues, self.start + from, self.style(), &self.look))
    }

    /// Writes the subtitles in `dir` and returns the filter that draws them.
    fn write_ass(&self, from: f64, dir: &Path) -> Result<Option<String>> {
        std::fs::create_dir_all(dir)?;
        let Some(text) = self.ass(from) else {
            return Ok(None);
        };
        look::place(&home::fonts_dir(), &self.look.font, dir)?;
        let file = dir.join("edicion.ass");
        std::fs::write(&file, text)?;
        Ok(Some(look::filter(&file)))
    }

    fn source_input(&self, from: f64) -> Vec<String> {
        vec![
            "-ss".into(),
            format!("{:.3}", self.start + from),
            "-t".into(),
            format!("{:.3}", self.length() - from),
            "-i".into(),
            arg(&self.source),
        ]
    }

    /// From input 0 (and the picture) to `[v]`.
    fn video_graph(&self, size: (u32, u32), picture: usize, ass: Option<&str>) -> String {
        let w = size.0;
        let mut graph = format!("[0:v]{},setsar=1", reframe(self.layout, size));
        if let Some(p) = &self.picture {
            let width = even(w as f64 * p.width);
            let margin = w / 25;
            let (x, y) = match p.place {
                0 => (format!("{margin}"), format!("{margin}")),
                1 => (format!("W-w-{margin}"), format!("{margin}")),
                2 => (format!("{margin}"), format!("H-h-{margin}")),
                3 => (format!("W-w-{margin}"), format!("H-h-{margin}")),
                _ => ("(W-w)/2".into(), "(H-h)/2".into()),
            };
            graph.push_str(&format!(
                "[base];[{picture}:v]scale={width}:-2,format=rgba[logo];[base][logo]overlay={x}:{y}"
            ));
        }
        if let Some(draw) = ass {
            graph.push_str(&format!(",{draw}"));
        }
        graph.push_str("[v]");
        graph
    }

    /// Voice and music to `[a]`, both from `from` seconds into the clip.
    fn audio_graph(&self, voice: &str, music: usize, from: f64) -> String {
        const FORMAT: &str = "aresample=48000,aformat=channel_layouts=stereo";
        let mut graph = format!("[{voice}]{FORMAT},volume={:.2},apad", self.voice);
        if let Some((_, volume)) = &self.music {
            let fade = (self.length() - from - 1.5).max(0.0);
            graph.push_str(&format!(
                "[voice];[{music}:a:0]atrim=start={from:.3},asetpts=PTS-STARTPTS,{FORMAT},volume={volume:.2},afade=t=out:st={fade:.3}:d=1.5,apad[music];\
                 [voice][music]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.95:level=false"
            ));
        }
        graph.push_str("[a]");
        graph
    }

    fn music_input(&self) -> Vec<String> {
        match &self.music {
            Some((path, _)) => vec!["-stream_loop".into(), "-1".into(), "-i".into(), arg(path)],
            None => Vec::new(),
        }
    }

    fn silence_input(&self) -> Vec<String> {
        if self.has_audio {
            Vec::new()
        } else {
            ["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]
                .map(String::from)
                .to_vec()
        }
    }

    fn voice_label(&self, silence: usize) -> String {
        if self.has_audio {
            "0:a:0".into()
        } else {
            format!("{silence}:a:0")
        }
    }

    /// Raw BGRA frames of [`Self::preview_size`] on stdout; only one if `still`.
    pub fn preview_video(&self, from: f64, still: bool, dir: &Path) -> Result<Command> {
        let ass = self.write_ass(from, dir)?;
        let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin"]
            .map(String::from)
            .to_vec();
        a.extend(self.source_input(from));
        if let Some(p) = &self.picture {
            a.extend(["-i".into(), arg(&p.path)]);
        }
        a.extend([
            "-filter_complex".into(),
            format!(
                "{};[v]fps={PREVIEW_FPS},format=bgra[out]",
                self.video_graph(self.preview_size(), 1, ass.as_deref())
            ),
            "-map".into(),
            "[out]".into(),
        ]);
        if still {
            a.extend(["-frames:v".into(), "1".into()]);
        }
        a.extend(["-f", "rawvideo", "pipe:1"].map(String::from));
        let mut cmd = command(std::path::absolute(media::ffmpeg()?)?);
        cmd.args(a).current_dir(dir);
        Ok(cmd)
    }

    /// Stereo 16-bit samples at [`PREVIEW_RATE`] on stdout.
    pub fn preview_audio(&self, from: f64) -> Result<Command> {
        let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin"]
            .map(String::from)
            .to_vec();
        a.extend(self.source_input(from));
        a.extend(self.music_input());
        a.extend(self.silence_input());
        let silence = 1 + self.music.is_some() as usize;
        a.extend([
            "-filter_complex".into(),
            self.audio_graph(&self.voice_label(silence), 1, from),
            "-map".into(),
            "[a]".into(),
            "-t".into(),
            format!("{:.3}", self.length() - from),
        ]);
        a.extend(["-f", "s16le", "-ar", "48000", "-ac", "2", "pipe:1"].map(String::from));
        let mut cmd = command(media::ffmpeg()?);
        cmd.args(a);
        Ok(cmd)
    }

    fn export_args(&self, enc: &EncoderConfig, ass: Option<&str>, out: &Path) -> Vec<String> {
        let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
            .map(String::from)
            .to_vec();
        a.extend(enc.input_args());
        a.extend(self.source_input(0.0));
        a.extend(self.music_input());
        let mut next = 1 + self.music.is_some() as usize;
        let picture = next;
        if let Some(p) = &self.picture {
            a.extend(["-i".into(), arg(&p.path)]);
            next += 1;
        }
        a.extend(self.silence_input());
        a.extend([
            "-filter_complex".into(),
            format!(
                "{};[v]{}[out];{}",
                self.video_graph(self.size(), picture, ass),
                enc.final_filter(),
                self.audio_graph(&self.voice_label(next), 1, 0.0)
            ),
            "-map".into(),
            "[out]".into(),
            "-map".into(),
            "[a]".into(),
            "-t".into(),
            format!("{:.3}", self.length()),
        ]);
        a.extend(enc.video_args(self.size()));
        a.extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(String::from));
        a.push(arg(out));
        a
    }

    /// Writes the finished video. A hardware encoder that fails falls back to libx264.
    pub fn export(
        &self,
        enc: &EncoderConfig,
        out: &Path,
        dir: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let ass = self.write_ass(0.0, dir)?;
        let ffmpeg = std::path::absolute(media::ffmpeg()?)?;
        let attempt = |enc: &EncoderConfig| {
            let mut cmd = command(&ffmpeg);
            cmd.args(self.export_args(enc, ass.as_deref(), out))
                .current_dir(dir);
            run(cmd, "ffmpeg (exportar)", cancel, false).map(|_| ())
        };
        match attempt(enc) {
            Err(e) if enc.encoder.is_hardware() && !is_cancelled(&e) => {
                crate::infra::diagnostics::write(&format!(
                    "exportar con {} falló, usando libx264: {e:#}",
                    enc.encoder.ffmpeg_name()
                ));
                attempt(&enc.as_software())
            }
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::media::encoder::Encoder;

    fn composition() -> Composition {
        Composition {
            source: "in.mp4".into(),
            frame: (1281, 720),
            has_audio: true,
            start: 10.0,
            end: 40.0,
            layout: Layout::Vertical,
            quality: Quality::Auto,
            screen: (960, 720),
            cues: vec![Cue {
                start: 12.0,
                end: 14.0,
                text: "Hola".into(),
                words: Vec::new(),
            }],
            text_size: 1,
            text_position: 0,
            look: TextLook::plain(),
            voice: 1.0,
            music: None,
            picture: None,
        }
    }

    fn export(c: &Composition) -> String {
        let enc = EncoderConfig {
            encoder: Encoder::Software,
            x264_preset: "fast",
            threads: 0,
        };
        c.export_args(&enc, Some("ass=edicion.ass"), Path::new("out.mp4"))
            .join(" ")
    }

    #[test]
    fn sizes_are_even_and_fit_the_preview() {
        let mut c = composition();
        assert_eq!(c.size(), (1080, 1920));
        assert_eq!(c.preview_size(), (405, 720));
        // Pixel by pixel on a large screen, never larger than the video itself.
        c.screen = (1500, 1111);
        assert_eq!(c.preview_size(), (625, 1111));
        c.screen = (9000, 9000);
        assert_eq!(c.preview_size(), (1080, 1920));
        c.quality = Quality::FourK;
        assert_eq!(c.size(), (2160, 3840));
        c.screen = (960, 720);
        c.layout = Layout::Original;
        assert_eq!(c.size().0 % 2, 0);
        assert_eq!(c.preview_size().0, 960);
    }

    #[test]
    fn plain_export_uses_only_the_video() {
        let args = export(&composition());
        assert!(args.contains("-ss 10.000 -t 30.000 -i in.mp4"));
        assert_eq!(args.matches("-i ").count(), 1);
        assert!(args.contains("[0:a:0]") && !args.contains("amix"));
        assert!(args.contains("ass=edicion.ass[v]"));
    }

    #[test]
    fn inputs_are_numbered_with_music_picture_and_a_silent_video() {
        let mut c = composition();
        c.has_audio = false;
        c.music = Some(("song.mp3".into(), 0.3));
        c.picture = Some(Picture {
            path: "logo.png".into(),
            place: 1,
            width: 0.2,
        });
        let args = export(&c);
        assert!(args.contains("-stream_loop -1 -i song.mp3 -i logo.png -f lavfi -i anullsrc"));
        assert!(args.contains("[1:a:0]atrim") && args.contains("[2:v]scale=216:-2"));
        assert!(args.contains("[3:a:0]aresample"));
    }

    #[test]
    fn subtitles_follow_the_preview_position() {
        let c = composition();
        assert!(c.ass(0.0).unwrap().contains("0:00:02.00,0:00:04.00"));
        assert!(c.ass(1.0).unwrap().contains("0:00:01.00,0:00:03.00"));
        let mut cut = c.clone();
        cut.start = 20.0;
        assert!(cut.ass(0.0).is_none());
    }
}
