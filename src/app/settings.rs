//! What the user chose, kept as JSON in the data home.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use nexora_ui::TextLook;
use serde::{Deserialize, Serialize};

use crate::ai::providers::{self, ProviderKind, ProviderSettings, Resolved};
use crate::infra::{diagnostics, fsx, home};
use crate::system::profile::Profile;
use crate::video::clip::editor::Rect;
use crate::video::subtitles::look::Look;

/// User settings, persisted as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub format: u32,
    pub output_dir: Option<PathBuf>,
    /// 0 Original, 1 Horizontal, 2 Vertical (9:16), 3 Dividido.
    pub layout: usize,
    pub camera_preset: usize,
    /// The camera drawn by the user, when the preset is the last one.
    pub camera_box: Rect,
    /// 0 automatic, 1 1080p, 2 2K, 3 4K.
    pub quality: usize,
    pub max_clip_secs: u32,
    /// 0 the best ones, 1 five, 2 ten, 3 all; per video.
    pub clip_count: usize,
    /// Audio track with the streamer's voice, from 1; 0 finds it.
    pub microphone: usize,
    pub montage: bool,
    /// Wait for the user to choose the moments before cutting them.
    pub ask_first: bool,
    /// Draw what is said on the clips.
    pub subtitles: bool,
    pub look: Look,
    pub language: String,
    pub ollama_model: Option<String>,
    pub whisper_model: Option<String>,
    pub software_encoder: bool,
    /// AI used by the assistant and the moment finder.
    pub active_provider: ProviderKind,
    /// Model and URL per provider (tokens live in the system keychain, not here).
    pub providers: BTreeMap<ProviderKind, ProviderSettings>,
    /// The assistant explains failed jobs on its own.
    pub auto_help: bool,
    /// USD a month from which the app warns; 0 is no limit.
    pub ai_limit: u32,
    /// The first-run guide was completed or skipped.
    pub onboarded: bool,
    /// Skills in use, by folder name.
    pub skills: Vec<String>,
    /// The skill of the app was installed (it may have been deleted since).
    pub base_skill: bool,
    /// The same for the one about streams, which came later.
    pub streams_skill: bool,
    /// Niche or topic of the videos ("Minecraft con mods"); guides the AI.
    pub niche: String,
    pub kick: KickSettings,
    /// Width, height and whether it filled the screen, when it was last closed.
    pub window: Option<(f32, f32, bool)>,
}

/// A Kick channel whose new streams become clips on their own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Streamer {
    pub channel: String,
    /// Start of the last stream that was dealt with; only later ones are new.
    pub last: String,
    /// Where their camera is, if it is not the one of "Crear clips": the position in the
    /// options and the drawn one.
    #[serde(default)]
    pub camera: Option<(usize, Rect)>,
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
            camera_box: Default::default(),
            quality: 0,
            max_clip_secs: 90,
            clip_count: 0,
            microphone: 0,
            montage: false,
            ask_first: true,
            subtitles: true,
            look: (&TextLook::default()).into(),
            language: "es".into(),
            ollama_model: None,
            whisper_model: None,
            software_encoder: false,
            active_provider: ProviderKind::Ollama,
            providers: Default::default(),
            auto_help: true,
            ai_limit: 0,
            onboarded: false,
            skills: Vec::new(),
            base_skill: false,
            streams_skill: false,
            niche: String::new(),
            kick: KickSettings::default(),
            window: None,
        }
    }
}

impl Settings {
    /// One provider, with what the user changed in it.
    pub fn provider(&self, kind: ProviderKind, profile: Option<&Profile>) -> Resolved {
        providers::resolve(
            kind,
            self.providers.get(&kind),
            self.ollama_model.as_deref(),
            profile,
        )
    }

    /// The AI in use.
    pub fn active_ai(&self, profile: Option<&Profile>) -> Resolved {
        self.provider(self.active_provider, profile)
    }

    /// The AI the clip job should use when it is not the local Ollama.
    pub fn remote_ai(&self, profile: Option<&Profile>) -> Option<Resolved> {
        let r = self.active_ai(profile);
        (r.kind != ProviderKind::Ollama).then_some(r)
    }
}

pub fn load() -> Settings {
    load_or_copy().0
}

/// The settings and, if part of them could not be read, the copy of the file as it was:
/// the next change is saved over it.
pub fn load_or_copy() -> (Settings, Option<PathBuf>) {
    read(&home::settings_file())
}

fn read(path: &Path) -> (Settings, Option<PathBuf>) {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                diagnostics::write(&format!("no se pudieron leer los ajustes: {e}"));
            }
            return (Settings::default(), None);
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    // Some editors add a mark at the beginning.
    let text = text.trim_start_matches('\u{feff}');
    let error = match serde_json::from_str(text) {
        Ok(settings) => return (settings, None),
        Err(e) => e,
    };
    let copy = path.with_extension("roto.json");
    let copied = std::fs::write(&copy, &bytes);
    diagnostics::write(&format!(
        "ajustes dañados ({error}); copia en {}: {copied:?}",
        copy.display()
    ));
    (rescue(text), Some(copy))
}

/// Every setting that can be read; the default for the others.
fn rescue(text: &str) -> Settings {
    use serde_json::Value;
    let (Ok(Value::Object(saved)), Ok(Value::Object(mut good))) = (
        serde_json::from_str(text),
        serde_json::to_value(Settings::default()),
    ) else {
        return Settings::default();
    };
    for (key, value) in saved {
        let Some(default) = good.insert(key.clone(), value) else {
            // Not a setting of this version.
            good.remove(&key);
            continue;
        };
        if serde_json::from_value::<Settings>(Value::Object(good.clone())).is_err() {
            good.insert(key, default);
        }
    }
    serde_json::from_value(Value::Object(good)).unwrap_or_default()
}

#[test]
fn one_bad_setting_does_not_lose_the_others() {
    let dir = std::env::temp_dir().join(format!("nexora-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    assert!(read(&path).1.is_none());

    let saved = Settings {
        niche: "Minecraft".into(),
        montage: true,
        ..Default::default()
    };
    let text = serde_json::to_string(&saved).unwrap();
    std::fs::write(&path, format!("\u{feff}{text}")).unwrap();
    let (found, copy) = read(&path);
    assert!(found.montage && copy.is_none());

    let broken = text.replace("\"language\":\"es\"", "\"language\":7");
    assert_ne!(broken, text);
    std::fs::write(&path, &broken).unwrap();
    let (found, copy) = read(&path);
    assert_eq!(
        (found.niche.as_str(), found.montage, found.language.as_str()),
        ("Minecraft", true, "es")
    );
    assert_eq!(std::fs::read_to_string(copy.unwrap()).unwrap(), broken);

    std::fs::write(&path, "{\"niche\":").unwrap();
    assert!(read(&path).1.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

pub fn save(settings: &Settings) -> Result<()> {
    fsx::write_json(&home::settings_file(), settings)
}

#[test]
fn settings_round_trip() {
    let mut settings = Settings {
        active_provider: ProviderKind::Groq,
        ..Default::default()
    };
    settings.providers.insert(
        ProviderKind::Groq,
        ProviderSettings {
            model: "x".into(),
            base_url: String::new(),
        },
    );
    let json = serde_json::to_string(&settings).unwrap();
    assert!(json.contains("\"activeProvider\":\"groq\""));
    let back: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.active_provider, ProviderKind::Groq);
    assert_eq!(back.providers[&ProviderKind::Groq].model, "x");
}
