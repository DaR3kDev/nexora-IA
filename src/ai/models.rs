//! Whisper model catalogue and download (ggml files from the whisper.cpp project).
//!
//! Downloads go through [`download::to_file_checked`] (constant memory, `.part` file).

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

/// SHA-256 of each file, as published in that repository.
fn checksum(name: &str) -> Option<&'static str> {
    Some(match name {
        "tiny-q5_1" => "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
        "base-q5_1" => "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
        "small-q5_1" => "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        "medium-q5_0" => "19fea4b380c3a618ec4723c3eef2eb785ffba0d0538cf43f8f235e7b3b34220f",
        "large-v3-turbo-q5_0" => "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        _ => return None,
    })
}

#[test]
fn every_model_has_its_checksum() {
    for (name, ..) in WHISPER_MODELS {
        assert_eq!(checksum(name).map(str::len), Some(64), "{name}");
    }
}

/// Tells voice from silence (Silero), so that Whisper does not write what nobody said.
const SILENCE_URL: &str =
    "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v6.2.0.bin";
const SILENCE_SHA: &str = "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987";

pub fn silence_path() -> PathBuf {
    home::models_dir().join("ggml-silero-v6.2.0.bin")
}

/// Less than 1 MB, only the first time.
pub fn download_silence(cancel: Option<&AtomicBool>) -> Result<PathBuf> {
    let target = silence_path();
    if !target.is_file() {
        download::to_file_checked(SILENCE_URL, &target, Some(SILENCE_SHA), &|_, _| {}, cancel)
            .context("No se pudo descargar el detector de silencios")?;
    }
    Ok(target)
}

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
    download::to_file_checked(&url, &target, checksum(name), progress, cancel)
        .with_context(|| format!("No se pudo descargar el modelo {name}"))?;
    Ok(target)
}
