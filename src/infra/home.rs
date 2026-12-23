//! The data home: where settings, logs, downloaded models and temporary files live.
//!
//! Resolution order:
//! 1. `NEXORA_HOME` if set.
//! 2. Portable mode: a `.portable` file next to the executable → `<exe dir>/data`.
//! 3. Windows `%LOCALAPPDATA%\NexoraIA`, macOS `~/Library/Application Support/NexoraIA`,
//!    Linux `$XDG_DATA_HOME/nexora-ia` (or `~/.local/share/nexora-ia`).

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::infra::process;

static HOME: OnceLock<PathBuf> = OnceLock::new();

pub fn dir() -> &'static PathBuf {
    HOME.get_or_init(resolve)
}

/// Must be called before anything reads [`dir`] (for `--home`).
pub fn set_override(path: PathBuf) {
    let _ = HOME.set(path);
}

fn resolve() -> PathBuf {
    if let Some(home) = std::env::var_os("NEXORA_HOME") {
        return PathBuf::from(home);
    }
    // The tests never touch the settings of who runs them.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("nexora-test-{}", std::process::id()));
    }
    if let Some(exe) = process::exe_dir()
        && exe.join(".portable").exists()
    {
        return exe.join("data");
    }
    platform_dir()
}

#[cfg(windows)]
fn platform_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("NexoraIA")
}

#[cfg(target_os = "macos")]
fn platform_dir() -> PathBuf {
    user_home().join("Library/Application Support/NexoraIA")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| user_home().join(".local/share"))
        .join("nexora-ia")
}

#[cfg(unix)]
fn user_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

pub fn models_dir() -> PathBuf {
    std::env::var_os("NEXORA_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir().join("models"))
}

/// Tools Nexora installs by itself (whisper.cpp). Searched by `process::find`.
pub fn bin_dir() -> PathBuf {
    dir().join("bin")
}

pub fn logs_dir() -> PathBuf {
    dir().join("logs")
}

/// Transcripts kept to avoid transcribing a video twice.
pub fn transcripts_dir() -> PathBuf {
    dir().join("transcripts")
}

/// What the AI answered, to avoid asking it twice.
pub fn answers_dir() -> PathBuf {
    dir().join("answers")
}

/// How each clip was made, for the video editor.
pub fn edits_dir() -> PathBuf {
    dir().join("edits")
}

/// Every clip made and where it is.
pub fn history_file() -> PathBuf {
    dir().join("historial.json")
}

pub fn skills_dir() -> PathBuf {
    dir().join("skills")
}

/// What the user thought of each clip.
pub fn taste_file() -> PathBuf {
    dir().join("gustos.json")
}

/// Letters for the subtitles that the user added.
pub fn fonts_dir() -> PathBuf {
    dir().join("letras")
}

pub fn temp_dir() -> PathBuf {
    dir().join("tmp")
}

pub fn settings_file() -> PathBuf {
    dir().join("settings.json")
}
