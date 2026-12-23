//! How the subtitles look: letter, colours, border and how they follow the voice.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nexora_ui::{Follow, TextBorder, TextLook};
use serde::{Deserialize, Serialize};

use crate::infra::fsx;

/// Folder, next to the ASS file, with the letters the user added.
pub const FONTS_DIR: &str = "letras";
/// A letter with every script takes less.
const MAX_FONT_BYTES: u64 = 40 * 1024 * 1024;

/// [`TextLook`] as it is saved. The default is the plain text clips had at first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Look {
    pub font: String,
    /// 0xRRGGBB.
    pub color: u32,
    pub accent: u32,
    /// Position in [`Follow::ALL`] and [`TextBorder::ALL`].
    pub follow: usize,
    pub border: usize,
    pub uppercase: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self::from(&TextLook::plain())
    }
}

impl From<&TextLook> for Look {
    fn from(look: &TextLook) -> Self {
        Self {
            font: look.font.clone(),
            color: look.color,
            accent: look.accent,
            follow: look.follow.index(),
            border: look.border.index(),
            uppercase: look.uppercase,
        }
    }
}

impl From<&Look> for TextLook {
    fn from(look: &Look) -> Self {
        Self {
            font: look.font.clone(),
            color: look.color & 0xFF_FFFF,
            accent: look.accent & 0xFF_FFFF,
            follow: Follow::from_index(look.follow),
            border: TextBorder::from_index(look.border),
            uppercase: look.uppercase,
        }
    }
}

fn is_font(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["ttf", "otf", "ttc"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Name of the letter in a file, as FFmpeg looks for it.
fn family(bytes: &[u8]) -> Option<String> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    face.names()
        .into_iter()
        .filter(|name| name.name_id == ttf_parser::name_id::FAMILY)
        .find_map(|name| name.to_string())
        .filter(|name| !name.trim().is_empty())
}

/// Copies a letter of the user to `dir` and returns its name.
pub fn add_font(dir: &Path, path: &Path) -> Result<String> {
    ensure!(is_font(path), "elige un archivo .ttf, .otf o .ttc");
    ensure!(
        path.metadata()?.len() <= MAX_FONT_BYTES,
        "el archivo es demasiado grande"
    );
    let bytes = std::fs::read(path)?;
    let name = family(&bytes).context("el archivo no es una tipografía válida")?;
    std::fs::create_dir_all(dir)?;
    let file = path.file_name().context("el archivo no tiene nombre")?;
    fsx::atomic_write(&dir.join(file), &bytes)?;
    Ok(name)
}

fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_font(p))
        .collect()
}

/// The letters added so far, to draw them in the window.
pub fn added(dir: &Path) -> Vec<Vec<u8>> {
    files(dir)
        .iter()
        .filter_map(|path| std::fs::read(path).ok())
        .collect()
}

/// Leaves the letter `font` next to the subtitles in `work`, if the user added it: a full
/// path cannot be written reliably inside a filter.
pub fn place(fonts: &Path, font: &str, work: &Path) -> Result<()> {
    for path in files(fonts) {
        let bytes = std::fs::read(&path)?;
        if family(&bytes).is_some_and(|name| name == font) {
            let dir = work.join(FONTS_DIR);
            std::fs::create_dir_all(&dir)?;
            let file = dir.join(path.file_name().unwrap_or_default());
            if !file.is_file() {
                std::fs::write(file, bytes)?;
            }
        }
    }
    Ok(())
}

/// The filter that draws an ASS file, for FFmpeg running in its folder.
pub fn filter(ass: &Path) -> String {
    let file = ass.file_name().unwrap_or_default().to_string_lossy();
    if ass.with_file_name(FONTS_DIR).is_dir() {
        format!("ass={file}:fontsdir={FONTS_DIR}")
    } else {
        format!("ass={file}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_survives_being_saved_and_old_files_stay_plain() {
        for (_, look) in TextLook::designs() {
            let saved = serde_json::to_string(&Look::from(&look)).unwrap();
            let read: Look = serde_json::from_str(&saved).unwrap();
            assert_eq!(TextLook::from(&read), look);
        }
        let old: Look = serde_json::from_str("{}").unwrap();
        assert_eq!(TextLook::from(&old).follow, Follow::Still);
        let odd: Look = serde_json::from_str(r#"{"follow": 99, "border": 99}"#).unwrap();
        assert_eq!(TextLook::from(&odd).follow, Follow::Still);
    }

    #[test]
    fn only_letters_are_added() {
        let dir = std::env::temp_dir().join(format!("nexora-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (fake, other) = (dir.join("a.ttf"), dir.join("a.exe"));
        std::fs::write(&fake, b"not a font").unwrap();
        std::fs::write(&other, b"x").unwrap();
        let fonts = dir.join("fonts");
        assert!(add_font(&fonts, &fake).is_err() && add_font(&fonts, &other).is_err());
        place(&fonts, "Arial", &dir).unwrap();
        assert!(!dir.join(FONTS_DIR).exists());
        assert_eq!(filter(&dir.join("c.ass")), "ass=c.ass");
        std::fs::create_dir_all(dir.join(FONTS_DIR)).unwrap();
        assert_eq!(filter(&dir.join("c.ass")), "ass=c.ass:fontsdir=letras");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
