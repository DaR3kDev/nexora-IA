//! The data home: where settings, logs, downloaded models and temporary files live.
//!
//! Resolution order:
//! 1. `NEXORA_HOME` if set.
//! 2. Portable mode: a `.portable` file next to the executable → `<exe dir>/data`.
//! 3. Windows `%LOCALAPPDATA%\NexoraIA`, macOS `~/Library/Application Support/NexoraIA`,
//!    Linux `$XDG_DATA_HOME/nexora-ia` (or `~/.local/share/nexora-ia`).

use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::infra::{fsx, process};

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

/// How each clip was made, for the video editor.
pub fn edits_dir() -> PathBuf {
    dir().join("edits")
}

pub fn skills_dir() -> PathBuf {
    dir().join("skills")
}

pub fn temp_dir() -> PathBuf {
    dir().join("tmp")
}

fn settings_path() -> PathBuf {
    dir().join("settings.json")
}

/// User settings, persisted as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub format: u32,
    pub output_dir: Option<PathBuf>,
    /// 0 Original, 1 Horizontal 1080p, 2 Vertical 9:16, 3 Split 50/50.
    pub layout: usize,
    pub camera_preset: usize,
    pub max_clip_secs: u32,
    pub montage: bool,
    /// Draw what is said on the clips.
    pub subtitles: bool,
    pub language: String,
    pub ollama_model: Option<String>,
    pub whisper_model: Option<String>,
    pub software_encoder: bool,
    /// AI used by the assistant and the moment finder.
    pub active_provider: crate::ai::providers::ProviderKind,
    /// Model and URL per provider (tokens live in the system keychain, not here).
    pub providers: std::collections::BTreeMap<
        crate::ai::providers::ProviderKind,
        crate::ai::providers::ProviderSettings,
    >,
    /// The assistant explains failed jobs on its own.
    pub auto_help: bool,
    /// The first-run guide was completed or skipped.
    pub onboarded: bool,
    /// Skills in use, by folder name.
    pub skills: Vec<String>,
    /// The skill of the app was installed (it may have been deleted since).
    pub base_skill: bool,
    /// Niche or topic of the videos ("Minecraft con mods"); guides the AI.
    pub niche: String,
    pub kick: KickSettings,
}

/// A Kick channel whose new streams become clips on their own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Streamer {
    pub channel: String,
    /// Start of the last stream that was dealt with; only later ones are new.
    pub last: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KickSettings {
    pub streamers: Vec<Streamer>,
    pub auto: bool,
    /// Position in the page's list of qualities and of hours.
    pub quality: usize,
    pub hours: usize,
    /// Delete the downloaded stream once its clips are done.
    pub delete: bool,
}

impl Default for KickSettings {
    fn default() -> Self {
        Self {
            streamers: Vec::new(),
            auto: true,
            quality: 1,
            hours: 1,
            delete: false,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            format: 1,
            output_dir: None,
            layout: 0,
            camera_preset: 1,
            max_clip_secs: 90,
            montage: false,
            subtitles: true,
            language: "es".into(),
            ollama_model: None,
            whisper_model: None,
            software_encoder: false,
            active_provider: crate::ai::providers::ProviderKind::Ollama,
            providers: Default::default(),
            auto_help: true,
            onboarded: false,
            skills: Vec::new(),
            base_skill: false,
            niche: String::new(),
            kick: KickSettings::default(),
        }
    }
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &Settings) -> Result<()> {
    fsx::write_json(&settings_path(), settings)
}
