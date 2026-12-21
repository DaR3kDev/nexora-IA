//! Video editing: cut clips, reframe them (landscape 1080p, vertical 9:16, split 50/50
//! camera + gameplay) and join several clips into one montage.
//!
//! Cut and reframe happen in ONE FFmpeg pass (also for the split
//! mode), and the montage uses the concat demuxer with stream copy: memory stays
//! flat whatever the number of clips.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::infra::process::{command, is_cancelled, run};
use crate::video::media::{self, encoder::EncoderConfig};

/// Fractions of the source frame (0.0-1.0).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn crop(&self) -> String {
        format!(
            "crop=iw*{:.3}:ih*{:.3}:iw*{:.3}:ih*{:.3}",
            self.w, self.h, self.x, self.y
        )
    }
}

/// Where the streamer's camera sits in the source video.
pub const CAMERA_PRESETS: [(&str, Rect); 4] = [
    (
        "Arriba izquierda",
        Rect {
            x: 0.0,
            y: 0.0,
            w: 0.28,
            h: 0.35,
        },
    ),
    (
        "Arriba derecha",
        Rect {
            x: 0.72,
            y: 0.0,
            w: 0.28,
            h: 0.35,
        },
    ),
    (
        "Abajo izquierda",
        Rect {
            x: 0.0,
            y: 0.65,
            w: 0.28,
            h: 0.35,
        },
    ),
    (
        "Abajo derecha",
        Rect {
            x: 0.72,
            y: 0.65,
            w: 0.28,
            h: 0.35,
        },
    ),
];

pub const DEFAULT_GAME: Rect = Rect {
    x: 0.15,
    y: 0.0,
    w: 0.70,
    h: 1.0,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Keeps the source framing.
    Original,
    /// 1920x1080, letterboxed: lets clips from different sources be joined.
    Landscape,
    /// 1080x1920 centre crop (TikTok, Reels, Shorts).
    Vertical,
    /// 1080x1920: camera on top, gameplay below.
    Split { camera: Rect, game: Rect },
}

impl Layout {
    /// From the UI/settings index (0 Original, 1 Landscape, 2 Vertical, 3 Split).
    pub fn from_index(index: usize, camera_preset: usize) -> Self {
        match index {
            1 => Self::Landscape,
            2 => Self::Vertical,
            3 => Self::Split {
                camera: CAMERA_PRESETS[camera_preset.min(3)].1,
                game: DEFAULT_GAME,
            },
            _ => Self::Original,
        }
    }

    /// The `(index, camera_preset)` that [`Layout::from_index`] takes.
    pub fn to_index(self) -> (usize, usize) {
        match self {
            Self::Original => (0, 1),
            Self::Landscape => (1, 1),
            Self::Vertical => (2, 1),
            Self::Split { camera, .. } => (
                3,
                CAMERA_PRESETS
                    .iter()
                    .position(|(_, rect)| *rect == camera)
                    .unwrap_or(1),
            ),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Landscape => "Horizontal 1080p",
            Self::Vertical => "Vertical 9:16",
            Self::Split { .. } => "Split 50/50",
        }
    }

    /// Clips joined in a montage need one common size and frame rate.
    pub fn for_montage(self) -> Self {
        if self == Self::Original {
            Self::Landscape
        } else {
            self
        }
    }
}

/// Filters that give the source the shape of a layout (one input, one output).
pub fn reframe(layout: Layout, normalize: bool) -> String {
    match layout {
        Layout::Original if !normalize => "null".into(),
        Layout::Original | Layout::Landscape => "scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30".into(),
        Layout::Vertical => "scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,setsar=1,fps=30".into(),
        Layout::Split { camera, game } => {
            let fit = "scale=1080:960:force_original_aspect_ratio=increase,crop=1080:960,setsar=1";
            format!(
                "split=2[c][g];[c]{},{fit}[top];[g]{},{fit}[bottom];[top][bottom]vstack=inputs=2,fps=30",
                camera.crop(),
                game.crop()
            )
        }
    }
}

/// Video filter arguments for a layout (`-vf …` or `-filter_complex … -map [vout]`).
/// `subtitles` is the name of an ASS file in FFmpeg's working folder.
fn video_filter(
    layout: Layout,
    enc: &EncoderConfig,
    normalize: bool,
    subtitles: Option<&str>,
) -> Vec<String> {
    let last = match subtitles {
        Some(file) => format!("ass={file},{}", enc.final_filter()),
        None => enc.final_filter().to_string(),
    };
    let chain = reframe(layout, normalize);
    if matches!(layout, Layout::Split { .. }) {
        vec![
            "-filter_complex".into(),
            format!("[0:v]{chain},{last}[vout]"),
            "-map".into(),
            "[vout]".into(),
        ]
    } else {
        vec![
            "-vf".into(),
            format!("{chain},{last}"),
            "-map".into(),
            "0:v:0".into(),
        ]
    }
}

pub struct CutRequest<'a> {
    pub source: &'a Path,
    pub start: f64,
    pub end: f64,
    pub out: &'a Path,
    pub layout: Layout,
    /// Common audio format (48 kHz stereo, silent track if the source has none): needed
    /// to join clips without re-encoding.
    pub normalize: bool,
    pub source_has_audio: bool,
    /// ASS file to draw on the clip.
    pub subtitles: Option<&'a Path>,
}

/// Seconds added before and after each moment so speech is not cut mid-word.
pub const MARGIN: f64 = 0.5;

/// Video time of the first frame of a clip whose moment begins at `start`.
pub fn clip_start(start: f64) -> f64 {
    (start - MARGIN).max(0.0)
}

fn cut_args(req: &CutRequest, enc: &EncoderConfig) -> Vec<String> {
    let start = clip_start(req.start);
    let end = (req.end + MARGIN).max(start + 0.5);
    let length = end - start;

    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y"]
        .map(String::from)
        .to_vec();
    a.extend(enc.input_args());
    // -ss before -i: fast seek; re-encoding keeps the cut frame-accurate.
    a.extend([
        "-ss".into(),
        format!("{start:.3}"),
        "-i".into(),
        req.source.to_string_lossy().into_owned(),
    ]);
    let subtitles = req
        .subtitles
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned());
    let silent = req.normalize && !req.source_has_audio;
    if silent {
        a.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(String::from));
    }
    a.extend(["-t".into(), format!("{length:.3}")]);
    a.extend(video_filter(
        req.layout,
        enc,
        req.normalize,
        subtitles.as_deref(),
    ));
    a.extend([
        "-map".into(),
        if silent {
            "1:a:0".into()
        } else {
            "0:a:0?".into()
        },
    ]);
    a.extend(enc.video_args());
    a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
    if req.normalize {
        a.extend(["-ar", "48000", "-ac", "2"].map(String::from));
    }
    a.extend([
        "-movflags".into(),
        "+faststart".into(),
        req.out.to_string_lossy().into_owned(),
    ]);
    a
}

/// Cuts one clip. A hardware encoder that fails falls back to libx264 automatically.
/// Returns the encoder config that worked (so later clips skip the broken one).
pub fn cut(
    req: &CutRequest,
    enc: &EncoderConfig,
    cancel: Option<&AtomicBool>,
) -> Result<EncoderConfig> {
    if !req.source.exists() {
        bail!("No se encontró el video: {}", req.source.display());
    }
    if let Some(dir) = req.out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // With subtitles FFmpeg runs in their folder: a full path (`C:\\…`, quotes, commas)
    // cannot be written reliably inside a filter. The other paths must then be absolute.
    let ffmpeg = std::path::absolute(media::ffmpeg()?)?;
    let (source, out) = (
        std::path::absolute(req.source)?,
        std::path::absolute(req.out)?,
    );
    let req = &CutRequest {
        source: &source,
        out: &out,
        ..*req
    };
    let ffmpeg_cut = |enc: &EncoderConfig| {
        let mut cmd = command(&ffmpeg);
        cmd.args(cut_args(req, enc));
        if let Some(dir) = req.subtitles.and_then(Path::parent) {
            cmd.current_dir(dir);
        }
        cmd
    };
    match run(ffmpeg_cut(enc), "ffmpeg (cortar clip)", cancel, false) {
        Ok(_) => Ok(enc.clone()),
        Err(e) if is_cancelled(&e) => Err(e),
        Err(e) if enc.encoder.is_hardware() => {
            crate::infra::diagnostics::write(&format!(
                "codificador {} falló, usando libx264: {e:#}",
                enc.encoder.ffmpeg_name()
            ));
            let software = enc.as_software();
            run(ffmpeg_cut(&software), "ffmpeg (cortar clip)", cancel, false)?;
            Ok(software)
        }
        Err(e) => Err(e),
    }
}

/// Joins clips with identical format into one video, without re-encoding.
pub fn montage(clips: &[PathBuf], out: &Path, cancel: Option<&AtomicBool>) -> Result<()> {
    if clips.is_empty() {
        bail!("No hay clips para el montaje");
    }
    let list = out.with_extension("txt");
    let mut text = String::new();
    for clip in clips {
        let path = clip
            .to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "'\\''");
        text.push_str(&format!("file '{path}'\n"));
    }
    std::fs::write(&list, text)?;
    let mut cmd = command(media::ffmpeg()?);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
    ])
    .arg(&list)
    .args(["-c", "copy", "-movflags", "+faststart"])
    .arg(out);
    let result = run(cmd, "ffmpeg (montaje)", cancel, false);
    let _ = std::fs::remove_file(&list);
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::media::encoder::Encoder;

    fn enc() -> EncoderConfig {
        EncoderConfig {
            encoder: Encoder::Software,
            x264_preset: "fast",
            threads: 0,
        }
    }

    #[test]
    fn split_graph_uses_split_and_vstack() {
        let args = video_filter(Layout::from_index(3, 1), &enc(), true, None);
        assert_eq!(args[0], "-filter_complex");
        assert!(
            args[1].starts_with("[0:v]split=2[c][g];[c]crop=iw*0.280:ih*0.350:iw*0.720:ih*0.000")
        );
        assert!(args[1].ends_with("vstack=inputs=2,fps=30,format=yuv420p[vout]"));
    }

    #[test]
    fn cut_adds_margins_and_silent_audio() {
        let req = CutRequest {
            source: Path::new("in.mp4"),
            start: 10.0,
            end: 40.0,
            out: Path::new("out.mp4"),
            layout: Layout::Landscape,
            normalize: true,
            source_has_audio: false,
            subtitles: None,
        };
        let args = cut_args(&req, &enc());
        let joined = args.join(" ");
        assert!(joined.contains("-ss 9.500 -i in.mp4"));
        assert!(joined.contains("anullsrc=r=48000:cl=stereo"));
        assert!(joined.contains("-t 31.000"));
        assert!(joined.contains("-map 1:a:0"));
        assert!(joined.ends_with("-movflags +faststart out.mp4"));
    }

    #[test]
    fn subtitles_are_drawn_after_reframing_in_every_layout() {
        for index in 0..4 {
            let args = video_filter(Layout::from_index(index, 1), &enc(), false, Some("c.ass"));
            let end = args[1].trim_end_matches("[vout]");
            assert!(end.ends_with("ass=c.ass,format=yuv420p"), "{end}");
        }
    }

    #[test]
    fn original_becomes_landscape_for_montage() {
        assert_eq!(Layout::Original.for_montage(), Layout::Landscape);
        assert_eq!(Layout::Vertical.for_montage(), Layout::Vertical);
    }
}
