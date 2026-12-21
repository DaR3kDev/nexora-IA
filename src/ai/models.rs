//! Whisper model catalogue and download (ggml files from the whisper.cpp project).
//!
//! Downloads go through [`download::to_file`] (constant memory, `.part` file).

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};

use crate::infra::{download, home};

const BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

/// (name, approximate download size in MB, RAM needed in MB, description).
pub const WHISPER_MODELS: &[(&str, u64, u64, &str)] = &[
    ("tiny-q5_1", 32, 300, "Mínimo, para equipos muy limitados"),
    ("base-q5_1", 60, 400, "Ligero (4-8 GB RAM)"),
    ("small-q5_1", 190, 700, "Equilibrado (recomendado sin GPU)"),
    (
        "medium-q5_0",
        540,
        1500,
        "Preciso (GPU de 4 GB o 32 GB RAM)",
    ),
    (
        "large-v3-turbo-q5_0",
        550,
        1600,
        "Máxima precisión rápida (GPU de 6 GB+)",
    ),
];

pub fn is_known(name: &str) -> bool {
    WHISPER_MODELS.iter().any(|(n, ..)| *n == name)
}

pub fn whisper_path(name: &str) -> PathBuf {
    home::models_dir().join(format!("ggml-{name}.bin"))
}

pub fn whisper_installed(name: &str) -> bool {
    std::fs::metadata(whisper_path(name))
        .map(|m| m.len() > 1024 * 1024)
        .unwrap_or(false)
}

/// Downloads a Whisper model if missing. `progress(downloaded_mb, total_mb)`.
pub fn download_whisper(
    name: &str,
    progress: &dyn Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<PathBuf> {
    if !is_known(name) {
        bail!("Modelo de Whisper desconocido: {name}");
    }
    let target = whisper_path(name);
    if whisper_installed(name) {
        return Ok(target);
    }
    let url = format!("{BASE_URL}/ggml-{name}.bin");
    download::to_file(&url, &target, progress, cancel)
        .with_context(|| format!("No se pudo descargar el modelo {name}"))?;
    Ok(target)
}
