//! FFmpeg/FFprobe: duration, audio blocks for Whisper, and the H.264 encoder choice.
//! Each call is its own process, so memory is released as soon as it finishes.

pub mod encoder;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};

use crate::infra::process::{self, command, run};

pub fn ffmpeg() -> Result<PathBuf> {
    process::require("ffmpeg")
}

pub fn ffprobe() -> Result<PathBuf> {
    process::require("ffprobe")
}

/// Duration in seconds.
pub fn duration_secs(path: &Path) -> Result<f64> {
    if !path.exists() {
        bail!("No se encontró el archivo: {}", path.display());
    }
    let mut cmd = command(ffprobe()?);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(path);
    let out = run(cmd, "ffprobe", None, true)?;
    match out.trim().parse::<f64>() {
        Ok(d) if d.is_finite() && d > 0.0 => Ok(d),
        _ => bail!("ffprobe no pudo leer la duración de {}", path.display()),
    }
}

/// Does the file have an audio track?
pub fn has_audio(path: &Path) -> bool {
    let Ok(probe) = ffprobe() else { return true };
    let mut cmd = command(probe);
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "a",
        "-show_entries",
        "stream=index",
        "-of",
        "csv=p=0",
    ])
    .arg(path);
    run(cmd, "ffprobe", None, true)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(true)
}

/// The name of each audio track, in order; empty if it has none.
pub fn audio_tracks(path: &Path) -> Vec<String> {
    let Ok(probe) = ffprobe() else {
        return Vec::new();
    };
    let mut cmd = command(probe);
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "a",
        "-show_entries",
        "stream=index:stream_tags=title,handler_name",
        "-of",
        "json",
    ])
    .arg(path);
    let json = run(cmd, "ffprobe", None, true).unwrap_or_default();
    let probe: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let name = |stream: &serde_json::Value| {
        let tags = &stream["tags"];
        let name = tags["title"].as_str().or(tags["handler_name"].as_str());
        name.unwrap_or_default().to_string()
    };
    let streams = probe["streams"].as_array();
    streams.into_iter().flatten().map(name).collect()
}

/// Width and height as shown: phone videos are often stored sideways with a rotation mark.
pub fn frame_size(path: &Path) -> Result<(u32, u32)> {
    let mut cmd = command(ffprobe()?);
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height:stream_side_data=rotation",
        "-of",
        "json",
    ])
    .arg(path);
    let out = run(cmd, "ffprobe", None, true)?;
    match parse_frame_size(&out) {
        Some(size) => Ok(size),
        None => bail!("ffprobe no pudo leer el tamaño de {}", path.display()),
    }
}

fn parse_frame_size(json: &str) -> Option<(u32, u32)> {
    let probe: serde_json::Value = serde_json::from_str(json).ok()?;
    let stream = &probe["streams"][0];
    let side = |key: &str| {
        let value = u32::try_from(stream[key].as_u64()?).ok()?;
        (value > 0).then_some(value)
    };
    let (width, height) = (side("width")?, side("height")?);
    let sideways = stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["rotation"].as_f64())
        .any(|r| (r.abs() % 180.0 - 90.0).abs() < 1.0);
    Some(if sideways {
        (height, width)
    } else {
        (width, height)
    })
}

/// Whether this FFmpeg can draw subtitles (some builds come without libass).
pub fn can_draw_subtitles() -> bool {
    let Ok(exe) = ffmpeg() else { return false };
    let mut cmd = command(exe);
    cmd.args(["-hide_banner", "-h", "filter=ass"]);
    run(cmd, "ffmpeg", None, true).is_ok_and(|text| text.contains("Filter ass"))
}

/// Extracts one block of audio straight from the video as 16 kHz mono WAV (Whisper's
/// input), of the audio track `track` (from 0). The full-length WAV is never written: only the current block exists.
pub fn extract_audio_block(
    video: &Path,
    track: usize,
    start: f64,
    length: f64,
    out: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut cmd = command(ffmpeg()?);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-ss",
        &format!("{start:.3}"),
        "-t",
        &format!("{length:.3}"),
        "-i",
    ])
    .arg(video)
    .args(["-map", &format!("0:a:{track}")])
    .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
    .arg(out);
    run(cmd, "ffmpeg (audio)", cancel, false).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::parse_frame_size;

    #[test]
    fn rotated_videos_swap_width_and_height() {
        let plain = r#"{"streams":[{"width":1280,"height":720}]}"#;
        assert_eq!(parse_frame_size(plain), Some((1280, 720)));
        let phone =
            r#"{"streams":[{"width":1920,"height":1080,"side_data_list":[{"rotation":-90}]}]}"#;
        assert_eq!(parse_frame_size(phone), Some((1080, 1920)));
        assert_eq!(parse_frame_size(r#"{"streams":[]}"#), None);
    }
}
