//! How each clip was made (original video, cut and what is said), so the editor can open
//! it from the original: with another format, a longer cut or the subtitles corrected.
//! Small JSON files in `<data>/edits`, on this computer only.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ai::whisper::Segment;
use crate::infra::fsx;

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
    pub subtitles: bool,
    pub segments: Vec<Segment>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// Size of the clip: another file with the same name is not this clip.
    bytes: u64,
    recipe: Recipe,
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
    Ok(dir.join(format!("{key:x}.json")))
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
    let bytes = std::fs::read(file(dir, clip).ok()?).ok()?;
    let saved: Saved = serde_json::from_slice(&bytes).ok()?;
    (saved.bytes == clip.metadata().ok()?.len() && saved.recipe.source.is_file())
        .then_some(saved.recipe)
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
        };
        let recipe = Recipe {
            title: "Clip".into(),
            source: source.clone(),
            start: 100.0,
            end: 130.0,
            layout: 2,
            camera: 1,
            subtitles: true,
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
        std::fs::write(&clip, b"another").unwrap();
        assert_eq!(load(&dir, &clip), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
