//! Answers the AI already gave. The same question to the same model is not asked twice, so
//! trying another format, or going on after a cancellation, skips what was analysed. Any
//! change in the transcript, the skills or the options changes the question. Plain JSON in
//! `<data>/answers`, on this computer only; the most recent [`KEEP`] are kept.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::infra::{diagnostics, fsx};

/// A video of three hours takes about 45.
const KEEP: usize = 500;

pub type Item = Map<String, Value>;
pub type Items = Vec<Item>;

pub fn file(dir: &Path, model: &str, prompt: &str) -> PathBuf {
    let text = format!("v1\n{model}\n{prompt}");
    dir.join(format!(
        "{}.json",
        crate::infra::hash::hex(Sha256::digest(text))
    ))
}

/// `None` if it was not asked before, or the file cannot be read.
pub fn load(file: &Path) -> Option<Items> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// A failure is only logged: the question can be asked again.
pub fn save(file: &Path, items: &Items) {
    let result = serde_json::to_vec(items)
        .map_err(anyhow::Error::from)
        .and_then(|bytes| fsx::atomic_write(file, &bytes));
    if let Err(e) = result {
        diagnostics::write(&format!("no se pudo guardar la respuesta de la IA: {e:#}"));
    }
}

/// Deletes the oldest answers beyond [`KEEP`].
pub fn prune(dir: &Path) {
    fsx::keep_newest(dir, KEEP);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_question_to_the_same_model_is_reused() {
        let dir = std::env::temp_dir().join(format!("nexora-answers-{}", std::process::id()));
        let asked = file(&dir, "qwen", "¿Qué clips?");
        assert!(load(&asked).is_none());
        let items = crate::ai::moments::extract_json_array(r#"[{"inicio": 1, "fin": 30}]"#);
        save(&asked, &items);
        assert_eq!(load(&file(&dir, "qwen", "¿Qué clips?")), Some(items));
        assert_ne!(file(&dir, "llama", "¿Qué clips?"), asked);
        assert_ne!(file(&dir, "qwen", "¿Qué otros clips?"), asked);
        std::fs::write(&asked, b"{roto").unwrap();
        assert!(load(&asked).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
