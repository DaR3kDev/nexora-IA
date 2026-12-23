//! whisper.cpp on AMD and Intel cards, also the ones inside the processor. Its Windows
//! downloads only bring CUDA, but Ollama comes with the same engine for Vulkan: a folder
//! with `whisper-cli` and Ollama's libraries transcribes with any card, without
//! downloading anything.
//!
//! They are versions that were not made for each other and cards of every kind, so nothing
//! is taken for granted: the first time, this computer transcribes a little with the card
//! and with the processor, and the card is used only if it is faster and hears the same.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::infra::{fsx, home, process};

const LIBRARY: &str = "ggml-vulkan.dll";
/// On some NVIDIA cards this shortcut changes the text; the others do not have it.
pub const SAFE: (&str, &str) = ("GGML_VK_DISABLE_COOPMAT2", "1");

/// How the comparison ended, for one version of whisper.cpp.
#[derive(Serialize, Deserialize)]
struct Verdict {
    whisper: u64,
    good: bool,
}

/// Where Ollama keeps its libraries.
fn engine() -> Option<PathBuf> {
    let dir = process::find("ollama")?
        .parent()?
        .join("lib")
        .join("ollama");
    dir.join("vulkan").join(LIBRARY).is_file().then_some(dir)
}

fn folder() -> PathBuf {
    home::bin_dir().join("vulkan")
}

/// Another whisper.cpp needs another comparison.
fn version(exe: &Path) -> Option<u64> {
    let library = exe.with_file_name("whisper.dll");
    Some(library.metadata().ok()?.len())
}

/// `None` until it is compared.
fn verdict(exe: &Path) -> Option<bool> {
    let bytes = std::fs::read(folder().join("prueba.json")).ok()?;
    let verdict: Verdict = serde_json::from_slice(&bytes).ok()?;
    (Some(verdict.whisper) == version(exe)).then_some(verdict.good)
}

/// Whether it is worth trying on this computer.
pub fn usable() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
        && super::locate()
            .is_some_and(|exe| version(&exe).is_some() && verdict(&exe) != Some(false))
        && engine().is_some()
}

pub fn is_proven(exe: &Path) -> bool {
    verdict(exe) == Some(true)
}

pub fn remember(exe: &Path, good: bool) {
    let Some(whisper) = version(exe) else { return };
    if let Err(e) = fsx::write_json(&folder().join("prueba.json"), &Verdict { whisper, good }) {
        crate::infra::diagnostics::write(&format!("prueba de Vulkan sin guardar: {e:#}"));
    }
}

/// The engine, without the parts of Ollama that are only for its models.
fn is_needed(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".dll") && !name.starts_with("libllama") && !name.starts_with("libmtmd")
}

/// Puts together the `whisper-cli` that uses the card, once for each version.
pub fn prepare(exe: &Path) -> Result<PathBuf> {
    let folder = folder();
    let ready = folder.join("whisper-cli.exe");
    let library = folder.join("whisper.dll");
    if ready.is_file() && library.metadata().ok().map(|m| m.len()) == version(exe) {
        return Ok(ready);
    }
    let engine = engine().context("Ollama no trae el motor Vulkan")?;
    std::fs::create_dir_all(&folder)?;
    for dir in [engine.clone(), engine.join("vulkan")] {
        for entry in std::fs::read_dir(dir)?.flatten() {
            let name = entry.file_name();
            if entry.path().is_file() && is_needed(&name.to_string_lossy()) {
                std::fs::copy(entry.path(), folder.join(name))?;
            }
        }
    }
    std::fs::copy(exe, &ready)?;
    // The last one: its size says that everything is in place.
    std::fs::copy(exe.with_file_name("whisper.dll"), &library)?;
    Ok(ready)
}

/// Whether both heard the same, more or less: small differences are normal. `None` if
/// almost nothing is said, which proves nothing.
pub fn agree(card: &str, processor: &str) -> Option<bool> {
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            })
            .filter(|w| !w.is_empty())
            .collect()
    };
    let (card, processor) = (words(card), words(processor));
    if processor.len() < 8 {
        return None;
    }
    let known: HashSet<&String> = processor.iter().collect();
    let heard: HashSet<&String> = card.iter().collect();
    let missing = processor.iter().filter(|w| !heard.contains(w)).count();
    let invented = card.iter().filter(|w| !known.contains(w)).count();
    Some((missing + invented) * 3 <= processor.len())
}

#[test]
fn invented_text_is_noticed() {
    let said = "Es que todo eso lo aprendí en Cartago, no recuerdo la mitad de lo que pasó";
    assert_eq!(agree(said, said), Some(true));
    let close = "Es que todo eso lo aprendí en Cartago. No recuerdo la mitad de lo que paso";
    assert_eq!(agree(close, said), Some(true));
    let other = "Los copos estaban en todos los lugares y quiero decir que tenía que ser";
    assert_eq!(agree(other, said), Some(false));
    assert_eq!(agree("", said), Some(false));
    assert_eq!(agree("Hola", "Hola"), None);
}

#[test]
fn only_the_engine_is_copied() {
    assert!(is_needed("ggml-vulkan.dll") && is_needed("libomp.dll") && is_needed("ggml.dll"));
    assert!(!is_needed("libllama.dll") && !is_needed("llama-server.exe"));
}
