//! Before any long work: tools present, AI reachable, Whisper model ready.

use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};

use super::{Emitter, Job};
use crate::ai::Ollama;
use crate::ai::models;
use crate::ai::providers;
use crate::ai::whisper::Whisper;
use crate::system::profile::{FALLBACK_OLLAMA_MODEL, Profile};
use crate::video::media;

pub struct Ready {
    /// Name of the AI shown in the log and the report.
    pub llm: String,
    pub whisper: Whisper,
    pub whisper_name: String,
}

pub fn check(
    job: &Job,
    profile: &Profile,
    ollama: &Ollama,
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Ready> {
    media::ffmpeg()?;
    media::ffprobe()?;
    let llm = match &job.remote_ai {
        Some(provider) => {
            providers::build_model(provider)?;
            provider.label()
        }
        None => {
            if !ollama.is_running() {
                bail!(
                    "Ollama no está en ejecución. Ábrelo (o ejecuta 'ollama serve') y vuelve a intentar, o elige otra IA en la pestaña IA."
                );
            }
            choose_model(ollama, job, profile, out)?
        }
    };
    let whisper_name = job
        .whisper_model
        .clone()
        .unwrap_or_else(|| profile.whisper_model.clone());
    if !models::whisper_installed(&whisper_name) {
        out.log(format!(
            "Descargando modelo de Whisper '{whisper_name}' (solo la primera vez)…"
        ));
        models::download_whisper(
            &whisper_name,
            &|mb, total| out.progress(0, 0, 1, format!("Descargando Whisper: {mb} / {total} MB")),
            cancel,
        )?;
    }
    let whisper = Whisper::new(
        models::whisper_path(&whisper_name),
        &job.language,
        profile.whisper_threads,
        profile.whisper_gpu,
    )?;
    Ok(Ready {
        llm,
        whisper,
        whisper_name,
    })
}

/// Picks the LLM: the user's choice, else the profile's if installed, else the fallback.
fn choose_model(ollama: &Ollama, job: &Job, profile: &Profile, out: &Emitter) -> Result<String> {
    if let Some(model) = job.ollama_model.as_deref().filter(|m| !m.trim().is_empty()) {
        return Ok(model.trim().to_string());
    }
    let installed = ollama.installed_models()?;
    let has = |m: &str| {
        installed
            .iter()
            .any(|i| i == m || i.strip_suffix(":latest") == Some(m))
    };
    if has(&profile.ollama_model) {
        return Ok(profile.ollama_model.clone());
    }
    if has(FALLBACK_OLLAMA_MODEL) {
        out.log(format!(
            "El modelo recomendado '{}' no está instalado; se usa '{FALLBACK_OLLAMA_MODEL}'.",
            profile.ollama_model
        ));
        return Ok(FALLBACK_OLLAMA_MODEL.into());
    }
    if let Some(any) = installed
        .iter()
        .find(|m| m.starts_with("qwen"))
        .or(installed.first())
    {
        out.log(format!("Usando el modelo instalado '{any}'."));
        return Ok(any.clone());
    }
    bail!(
        "Ollama no tiene modelos instalados. Ejecuta: ollama pull {} (o usa 'Preparar modelos').",
        profile.ollama_model
    )
}
