//! Video editing: cut clips, reframe them (landscape 1080p, vertical 9:16, split 50/50
//! camera + gameplay) and join several clips into one montage.
//!
//! Cut and reframe happen in ONE FFmpeg pass (also for the split
//! mode), and the montage uses the concat demuxer with stream copy: memory stays
//! flat whatever the number of clips.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};
use nexora_ui::CameraBox;
use serde::{Deserialize, Serialize};

use crate::infra::process::{command, is_cancelled, run};
use crate::video::media::{self, encoder::EncoderConfig};
use crate::video::subtitles::look;

/// Fractions of the source frame (0.0-1.0).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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

/// The camera as the user sees it, never so small or so far out that FFmpeg cannot cut it.
impl From<CameraBox> for Rect {
    fn from(b: CameraBox) -> Self {
        let b = b.inside();
        Self {
            x: b.x.into(),
            y: b.y.into(),
            w: b.w.into(),
            h: b.h.into(),
        }
    }
}

impl From<Rect> for CameraBox {
    fn from(r: Rect) -> Self {
        Self {
            x: r.x as f32,
            y: r.y as f32,
            w: r.w as f32,
            h: r.h as f32,
        }
        .inside()
    }
}

impl Default for Rect {
    fn default() -> Self {
        CameraBox::default().into()
    }
}

/// Where the camera is: one of [`CAMERA_PRESETS`], or the one drawn by the user.
#[derive(Debug, Clone, Copy)]
pub enum Camera {
    Preset(usize),
    Drawn(Rect),
}

impl From<usize> for Camera {
    fn from(preset: usize) -> Self {
        Self::Preset(preset)
    }
}

impl Camera {
    /// From the position in the options, whose last one is the drawn one.
    pub fn new(index: usize, drawn: impl Into<Rect>) -> Self {
        if index < CAMERA_PRESETS.len() {
            Self::Preset(index)
        } else {
            Self::Drawn(drawn.into())
        }
    }

    fn rect(self) -> Rect {
        match self {
            Self::Preset(i) => CAMERA_PRESETS[i.min(CAMERA_PRESETS.len() - 1)].1,
            // The settings are a file that anyone can change.
            Self::Drawn(rect) => CameraBox::from(rect).into(),
        }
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
    /// 16:9, letterboxed: lets clips from different sources be joined.
    Landscape,
    /// 9:16 centre crop (TikTok, Reels, Shorts).
    Vertical,
    /// 9:16: camera on top, gameplay below.
    Split { camera: Rect, game: Rect },
}

impl Layout {
    /// From the UI/settings index (0 Original, 1 Landscape, 2 Vertical, 3 Split).
    pub fn from_index(index: usize, camera: impl Into<Camera>) -> Self {
        match index {
            1 => Self::Landscape,
            2 => Self::Vertical,
            3 => Self::Split {
                camera: camera.into().rect(),
                game: DEFAULT_GAME,
            },
            _ => Self::Original,
        }
    }

    /// Its position and that of the camera in the options.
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
                    .unwrap_or(CAMERA_PRESETS.len()),
            ),
        }
    }

    /// The camera of a split video.
    pub fn camera(self) -> Rect {
        match self {
            Self::Split { camera, .. } => camera,
            _ => Rect::default(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Landscape => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Split { .. } => "Dividido",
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

/// Filters that give the source the shape of a layout (one input, one output). What will not
/// be seen, half of the frames of a 60 fps video and the sides, goes away before resizing,
/// which is the slow part. FFmpeg reads the video with the CPU on purpose: with a game open
/// the graphics card takes several times longer.
pub fn reframe(layout: Layout, (w, h): (u32, u32)) -> String {
    match layout {
        Layout::Original => format!("scale={w}:{h}:flags=lanczos"),
        Layout::Landscape => format!(
            "fps=30,scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1"
        ),
        Layout::Vertical => format!("fps=30,{}", fill(w, h)),
        Layout::Split { camera, game } => format!(
            "fps=30,split=2[c][g];[c]{},{}[top];[g]{},{}[bottom];[top][bottom]vstack=inputs=2",
            camera.crop(),
            fill(w, h / 2),
            game.crop(),
            fill(w, h - h / 2)
        ),
    }
}

/// Cuts what does not fit in the shape and resizes the rest to it.
fn fill(w: u32, h: u32) -> String {
    format!("crop='min(iw,ih*{w}/{h})':'min(ih,iw*{h}/{w})',scale={w}:{h}:flags=lanczos,setsar=1")
}

/// Video filter arguments for a layout (`-vf …` or `-filter_complex … -map [vout]`).
/// `subtitles` is the filter that draws them.
fn video_filter(
    layout: Layout,
    size: (u32, u32),
    enc: &EncoderConfig,
    subtitles: Option<&str>,
) -> Vec<String> {
    let last = match subtitles {
        Some(draw) => format!("{draw},{}", enc.final_filter()),
        None => enc.final_filter().to_string(),
    };
    let chain = reframe(layout, size);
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
    /// Of the clip.
    pub size: (u32, u32),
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
    a.extend(enc.read_args());
    // -ss before -i: fast seek; re-encoding keeps the cut frame-accurate.
    a.extend([
        "-ss".into(),
        format!("{start:.3}"),
        "-i".into(),
        req.source.to_string_lossy().into_owned(),
    ]);
    let subtitles = req.subtitles.map(look::filter);
    let silent = req.normalize && !req.source_has_audio;
    if silent {
        a.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(String::from));
    }
    a.extend(["-t".into(), format!("{length:.3}")]);
    a.extend(video_filter(
        req.layout,
        req.size,
        enc,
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
    a.extend(enc.video_args(req.size));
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
        // FFmpeg looks for relative paths next to the list, not in the working folder.
        let path = std::path::absolute(clip)?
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
        let args = video_filter(Layout::from_index(3, 1), (1080, 1920), &enc(), None);
        assert_eq!(args[0], "-filter_complex");
        assert!(
            args[1].starts_with(
                "[0:v]fps=30,split=2[c][g];[c]crop=iw*0.280:ih*0.350:iw*0.720:ih*0.000"
            )
        );
        assert!(args[1].ends_with("vstack=inputs=2,format=yuv420p[vout]"));
    }

    #[test]
    fn a_drawn_camera_survives_the_options_and_bad_numbers() {
        let drawn = Rect {
            x: 0.4,
            y: 0.3,
            w: 0.2,
            h: 0.4,
        };
        let layout = Layout::from_index(3, Camera::new(4, drawn));
        assert_eq!(layout.to_index(), (3, 4));
        let again = Layout::from_index(3, Camera::new(4, layout.camera()));
        assert_eq!(again, layout);
        assert_eq!(
            Layout::from_index(3, Camera::new(2, drawn)).to_index(),
            (3, 2)
        );
        let bad = Rect {
            x: 3.0,
            y: -1.0,
            w: 0.0,
            h: 9.0,
        };
        let Rect { x, y, w, h } = Layout::from_index(3, Camera::Drawn(bad)).camera();
        assert!(w > 0.0 && h > 0.0 && x >= 0.0 && y >= 0.0);
        assert!(x + w <= 1.0001 && y + h <= 1.0001);
    }

    #[test]
    fn cut_adds_margins_and_silent_audio() {
        let req = CutRequest {
            source: Path::new("in.mp4"),
            start: 10.0,
            end: 40.0,
            out: Path::new("out.mp4"),
            layout: Layout::Landscape,
            size: (3840, 2160),
            normalize: true,
            source_has_audio: false,
            subtitles: None,
        };
        let args = cut_args(&req, &enc());
        let joined = args.join(" ");
        assert!(joined.contains("-ss 9.500 -i in.mp4"));
        assert!(joined.contains("anullsrc=r=48000:cl=stereo"));
        assert!(joined.contains("-t 31.000"));
        assert!(joined.contains("pad=3840:2160"));
        assert!(joined.contains("-map 1:a:0"));
        assert!(joined.ends_with("-movflags +faststart out.mp4"));
    }

    #[test]
    fn subtitles_are_drawn_after_reframing_in_every_layout() {
        for index in 0..4 {
            let args = video_filter(
                Layout::from_index(index, 1),
                (1080, 1920),
                &enc(),
                Some("ass=c.ass"),
            );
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
