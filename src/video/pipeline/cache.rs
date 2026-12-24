//! Transcripts already made, so that trying another format, or resuming a cancelled job,
//! does not transcribe the same video again. Plain JSON in `<data>/transcripts`, on this
//! computer only; the most recent [`KEEP`] are kept.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ai::whisper::Segment;
use crate::infra::{diagnostics, fsx};

const KEEP: usize = 50;

/// The blocks of one video transcribed so far, in order.
#[derive(Default, Serialize, Deserialize)]
pub struct Transcript {
    pub blocks: Vec<Vec<Segment>>,
    /// Loudness of each second of every block; missing in the oldest files.
    #[serde(default)]
    pub loudness: Vec<Vec<f32>>,
    /// Language of every few seconds of each block (see `voices`); missing in the oldest
    /// files, and without a card.
    #[serde(default)]
    pub languages: Vec<Vec<String>>,
}

/// What a transcript depends on: change any of it and it is made again.
pub struct Key<'a> {
    pub video: &'a Path,
    pub model: &'a str,
    pub language: &'a str,
    pub block_secs: f64,
}

impl Key<'_> {
    /// `None` if the video's size or date cannot be read (then nothing is cached).
    pub fn file(&self, dir: &Path) -> Option<PathBuf> {
        let path = self.video.canonicalize().ok()?;
        let info = path.metadata().ok()?;
        let modified = info.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        let text = format!(
            "v2\n{}\n{}\n{}\n{}\n{}\n{}",
            path.display(),
            info.len(),
            modified.as_nanos(),
            self.model,
            self.language,
            self.block_secs
        );
        Some(dir.join(format!(
            "{}.json",
            crate::infra::hash::hex(Sha256::digest(text))
        )))
    }
}

/// An unreadable file counts as nothing transcribed.
pub fn load(file: &Path) -> Transcript {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// A failure is only logged: the job does not need the cache.
pub fn save(file: &Path, transcript: &Transcript) {
    let result = serde_json::to_vec(transcript)
        .map_err(anyhow::Error::from)
        .and_then(|bytes| fsx::atomic_write(file, &bytes));
    if let Err(e) = result {
        diagnostics::write(&format!("no se pudo guardar la transcripción: {e:#}"));
    }
}

/// Deletes the oldest transcripts beyond [`KEEP`].
pub fn prune(dir: &Path) {
    fsx::keep_newest(dir, KEEP);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transcript_is_found_again_until_something_changes() {
        let dir = std::env::temp_dir().join(format!("nexora-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("a.mp4");
        std::fs::write(&video, b"video").unwrap();
        let file = |language: &str| {
            Key {
                video: &video,
                model: "small",
                language,
                block_secs: 600.0,
            }
            .file(&dir)
            .unwrap()
        };
        let before = file("es");
        assert!(load(&before).blocks.is_empty());
        let blocks = vec![vec![Segment {
            start: 0.0,
            end: 2.0,
            text: "¿Qué tal?".into(),
            words: vec![0.0, 0.7],
            ..Default::default()
        }]];
        save(
            &before,
            &Transcript {
                blocks: blocks.clone(),
                ..Default::default()
            },
        );
        assert_eq!(load(&file("es")).blocks, blocks);
        assert_ne!(file("en"), before);
        std::fs::write(&video, b"another video").unwrap();
        assert_ne!(file("es"), before);
        std::fs::write(&before, b"{broken").unwrap();
        assert!(load(&before).blocks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
