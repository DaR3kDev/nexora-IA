//! Before any long work: tools present, AI reachable, Whisper model ready.

use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};

use super::{Emitter, Job};
use crate::ai::Ollama;
use crate::ai::providers;
use crate::ai::whisper::Whisper;
use crate::ai::whisper::models;
use crate::infra::diagnostics;
use crate::infra::process::is_cancelled;
use crate::system::hardware;
use crate::system::profile::Profile;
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
    let whisper_name = match &job.whisper_model {
        Some(name) => name.clone(),
        None => {
            // The recommended one is downloaded if it is missing; a lighter one is only for
            // when it does not fit now.
            let name = Some(&profile.whisper_model)
                .filter(|name| models::whisper_installed(name))
                .and_then(|_| {
                    profile.best_voice(&models::whisper_installed, hardware::free_ram_mb())
                })
                .unwrap_or(&profile.whisper_model);
            if name != profile.whisper_model {
                out.log(format!(
                    "Voz: se usa '{name}', que ya tienes y cabe en la memoria libre."
                ));
            }
            name.to_string()
        }
    };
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
    if !models::silence_path().is_file() {
        out.log("Descargando el detector de silencios (menos de 1 MB, solo la primera vez)…");
    }
    let whisper = match models::download_silence(cancel) {
        Ok(model) => whisper.skipping_silence(model),
        Err(e) if is_cancelled(&e) => return Err(e),
        // Without internet it transcribes as always.
        Err(e) => {
            diagnostics::write(&format!("{e:#}"));
            out.log("Aviso: sin el detector de silencios, Whisper puede inventar frases donde nadie habla.");
            whisper
        }
    };
    let whisper = if profile.whisper_vulkan {
        whisper.with_vulkan()
    } else {
        whisper
    };
    Ok(Ready {
        llm,
        whisper,
        whisper_name,
    })
}

/// Picks the LLM: the user's choice, else the best installed one for this computer now.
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
    let free = hardware::free_ram_mb();
    if let Some(model) = profile.best_llm(&has, free) {
        if !has(&profile.ollama_model) {
            out.log(format!(
                "El modelo recomendado '{}' no está instalado; se usa '{model}'.",
                profile.ollama_model
            ));
        } else if model != profile.ollama_model {
            out.log(format!(
                "Hay poca memoria libre: se usa '{model}' en lugar de '{}'.",
                profile.ollama_model
            ));
        }
        if let Some(mb) = profile.short_of_ram(model, free) {
            out.log(format!(
                "Aviso: faltan unos {:.1} GB de memoria libre. Cierra otros programas para que no vaya lento.",
                mb as f64 / 1024.0
            ));
        }
        return Ok(model.into());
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
