//! How each clip was made (original video, cut and what is said), so the editor can open
//! it from the original: with another format, a longer cut or the subtitles corrected.
//! Small JSON files in `<data>/edits`, on this computer only.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ai::whisper::Segment;
use crate::infra::fsx;
use crate::video::clip::editor::Rect;
use crate::video::subtitles::look::Look;

const KEEP: usize = 300;
/// Text kept around the clip, in seconds, in case it is made longer.
const AROUND: f64 = 60.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub title: String,
    pub source: PathBuf,
    pub start: f64,
    pub end: f64,
    pub layout: usize,
    pub camera: usize,
    /// The one drawn by the user, if it is not in a corner.
    #[serde(default)]
    pub camera_box: Rect,
    #[serde(default)]
    pub quality: usize,
    pub subtitles: bool,
    #[serde(default)]
    pub look: Look,
    pub segments: Vec<Segment>,
}

impl Recipe {
    /// What is said in the clip.
    pub fn spoken(&self) -> String {
        spoken_in(&self.segments, self.start, self.end)
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// Size of the clip: another file with the same name is not this clip.
    bytes: u64,
    recipe: Recipe,
}

/// What is said between two moments.
pub fn spoken_in(segments: &[Segment], start: f64, end: f64) -> String {
    segments
        .iter()
        .filter(|s| s.end > start && s.start < end && !s.game)
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The segments worth keeping for a clip.
pub fn nearby(segments: &[Segment], start: f64, end: f64) -> Vec<Segment> {
    segments
        .iter()
        .filter(|s| s.end > start - AROUND && s.start < end + AROUND)
        .cloned()
        .collect()
}

fn file(dir: &Path, clip: &Path) -> Result<PathBuf> {
    let clip = clip.canonicalize()?;
    let key = Sha256::digest(clip.to_string_lossy().as_bytes());
    Ok(dir.join(format!("{}.json", crate::infra::hash::hex(key))))
}

pub fn save(dir: &Path, clip: &Path, recipe: Recipe) -> Result<()> {
    let saved = Saved {
        bytes: clip.metadata()?.len(),
        recipe,
    };
    fsx::atomic_write(&file(dir, clip)?, &serde_json::to_vec(&saved)?)?;
    fsx::keep_newest(dir, KEEP);
    Ok(())
}

/// `None` if the clip was not made here or its original video is gone.
pub fn load(dir: &Path, clip: &Path) -> Option<Recipe> {
    of(dir, clip).filter(|r| r.source.is_file())
}

/// The recipe of a clip even if its original video is gone.
pub fn of(dir: &Path, clip: &Path) -> Option<Recipe> {
    let bytes = std::fs::read(file(dir, clip).ok()?).ok()?;
    let saved: Saved = serde_json::from_slice(&bytes).ok()?;
    (saved.bytes == clip.metadata().ok()?.len()).then_some(saved.recipe)
}

/// The last clips made, newest first.
pub fn recent(dir: &Path, count: usize) -> Vec<Recipe> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files
        .into_iter()
        .filter_map(|(_, path)| {
            let saved: Saved = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            Some(saved.recipe)
        })
        .take(count)
        .collect()
}

/// What is said in a clip made here, also after editing it.
pub fn spoken(dir: &Path, clip: &Path) -> String {
    let original = clip.file_stem().and_then(|stem| {
        let stem = stem.to_string_lossy();
        let name = stem.strip_suffix("_editado")?;
        Some(clip.with_file_name(format!("{name}.mp4")))
    });
    load(dir, clip)
        .or_else(|| load(dir, &original?))
        .map(|r| r.spoken())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_finds_its_recipe_until_the_file_changes() {
        let dir = std::env::temp_dir().join(format!("nexora-recipe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (clip, source) = (dir.join("clip.mp4"), dir.join("original.mp4"));
        std::fs::write(&clip, b"clip").unwrap();
        std::fs::write(&source, b"original").unwrap();
        let segment = |start: f64| Segment {
            start,
            end: start + 2.0,
            text: "Hola".into(),
            ..Default::default()
        };
        let recipe = Recipe {
            title: "Clip".into(),
            source: source.clone(),
            start: 100.0,
            end: 130.0,
            layout: 2,
            camera: 1,
            camera_box: Rect::default(),
            quality: 3,
            subtitles: true,
            look: Look::default(),
            segments: nearby(
                &[segment(10.0), segment(110.0), segment(500.0)],
                100.0,
                130.0,
            ),
        };
        assert_eq!(recipe.segments.len(), 1);
        save(&dir, &clip, recipe.clone()).unwrap();
        assert_eq!(load(&dir, &clip), Some(recipe));
        assert_eq!(load(&dir, &source), None);
        assert_eq!(recent(&dir, 5).len(), 1);
        assert_eq!(spoken(&dir, &clip), "Hola");
        assert_eq!(spoken(&dir, &dir.join("clip_editado.mp4")), "Hola");
        std::fs::write(&clip, b"another").unwrap();
        assert_eq!(load(&dir, &clip), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
