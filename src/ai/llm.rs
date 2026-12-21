//! Local AI through Ollama (`http://127.0.0.1:11434`).
//!
//! Ollama itself picks CUDA (NVIDIA), ROCm/Vulkan (AMD), Vulkan (Intel) or Metal
//! (Apple). We only send `num_gpu: 0` to force the CPU when the profile says so, and a
//! fixed `num_ctx` so the KV cache does not take gigabytes of RAM.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::moments::{self, Durations, Moment};
use crate::ai::whisper::Segment;
use crate::infra::diagnostics;
use crate::infra::process::check;
use crate::system::profile::{FALLBACK_OLLAMA_MODEL, Profile};

mod pull;

/// Generation can take minutes on a CPU-only machine.
const GENERATE_TIMEOUT: Duration = Duration::from_secs(1200);

pub struct Ollama {
    base: String,
    agent: ureq::Agent,
    quick: ureq::Agent,
}

/// `OLLAMA_HOST` can be "0.0.0.0:11434", "localhost" or a full URL.
fn base_url() -> String {
    let host = std::env::var("OLLAMA_HOST").unwrap_or_default();
    let host = host.trim().trim_end_matches('/');
    if host.is_empty() {
        return "http://127.0.0.1:11434".into();
    }
    let with_scheme = if host.contains("://") {
        host.to_string()
    } else {
        format!("http://{host}")
    };
    let authority = with_scheme.split("://").nth(1).unwrap_or_default();
    let has_port = authority
        .rsplit_once(':')
        .is_some_and(|(_, p)| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    let with_port = if has_port {
        with_scheme
    } else {
        format!("{with_scheme}:11434")
    };
    with_port.replace("0.0.0.0", "127.0.0.1")
}

/// Options for one generation request.
pub struct GenerateOptions {
    pub num_gpu: Option<i32>,
    pub num_ctx: u32,
    pub threads: usize,
}

impl Default for Ollama {
    fn default() -> Self {
        Self::new()
    }
}

impl Ollama {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(GENERATE_TIMEOUT))
            .build()
            .into();
        let quick = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        Self {
            base: base_url(),
            agent,
            quick,
        }
    }

    pub fn is_running(&self) -> bool {
        self.quick
            .get(format!("{}/api/version", self.base))
            .call()
            .is_ok()
    }

    pub fn installed_models(&self) -> Result<Vec<String>> {
        let tags: Value = self
            .quick
            .get(format!("{}/api/tags", self.base))
            .call()
            .context("Ollama no responde. Ábrelo o ejecuta 'ollama serve'.")?
            .body_mut()
            .read_json()?;
        Ok(tags["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["name"].as_str().map(str::to_string))
            .collect())
    }

    pub fn has_model(&self, model: &str) -> bool {
        let wanted = if model.contains(':') {
            model.to_string()
        } else {
            format!("{model}:latest")
        };
        self.installed_models()
            .map(|list| list.contains(&wanted))
            .unwrap_or(false)
    }

    /// Asks for JSON output. An empty string means the request failed.
    pub fn generate(&self, model: &str, prompt: &str, opts: &GenerateOptions) -> String {
        let mut options = json!({ "temperature": 0.3, "num_ctx": opts.num_ctx });
        if let Some(n) = opts.num_gpu {
            options["num_gpu"] = json!(n);
        }
        if opts.threads > 0 {
            options["num_thread"] = json!(opts.threads);
        }
        let payload = json!({
            "model": model,
            "prompt": prompt,
            "format": "json",
            "stream": false,
            "keep_alive": "5m",
            "options": options,
        });
        let result = self
            .agent
            .post(format!("{}/api/generate", self.base))
            .send_json(&payload)
            .and_then(|mut r| {
                r.body_mut()
                    .with_config()
                    .limit(16 * 1024 * 1024)
                    .read_json::<Value>()
            });
        match result {
            Ok(body) => body["response"].as_str().unwrap_or_default().to_string(),
            Err(e) => {
                diagnostics::write(&format!(
                    "Ollama ({model}, num_gpu={:?}) falló: {e}",
                    opts.num_gpu
                ));
                String::new()
            }
        }
    }

    /// Frees the model from RAM/VRAM right away (`keep_alive: 0`).
    pub fn unload(&self, model: &str) {
        let _ = self
            .quick
            .post(format!("{}/api/generate", self.base))
            .send_json(json!({ "model": model, "keep_alive": 0 }));
    }
}

/// Which AI answers: local Ollama (native API, with RAM controls) or any provider
/// from the IA page through Strands Agents.
pub enum Backend<'a> {
    Ollama(&'a Ollama),
    Remote(&'a crate::ai::providers::Resolved),
}

impl Backend<'_> {
    /// Transcript characters per question. Cloud models read a whole block at once; local
    /// ones have the small context that keeps RAM low.
    pub fn prompt_chars(&self, profile: &Profile) -> usize {
        match self {
            Backend::Remote(r) if !crate::ai::providers::preset(r.kind).local => 40_000,
            _ => profile.prompt_chars,
        }
    }

    /// Room for the text of the skills in each question.
    pub fn guide_chars(&self, profile: &Profile) -> usize {
        match self {
            Backend::Remote(r) if !crate::ai::providers::preset(r.kind).local => 20_000,
            _ if profile.tier == crate::system::profile::Tier::Low => 2500,
            _ => 3500,
        }
    }
}

/// Settings for finding moments in one block.
pub struct FindRequest<'a> {
    pub segments: &'a [Segment],
    pub min_clips: usize,
    pub max_clips: usize,
    pub durations: Durations,
    pub model: &'a str,
    pub profile: &'a Profile,
    /// Active skills and niche, as text for the question.
    pub guide: Option<&'a str>,
}

/// One model, retrying on CPU when the GPU answer is empty.
fn ask(
    backend: &Backend,
    prompt: &str,
    model: &str,
    profile: &Profile,
    extra_ctx: u32,
    log: &dyn Fn(String),
) -> Vec<serde_json::Map<String, Value>> {
    let ollama = match backend {
        Backend::Ollama(ollama) => *ollama,
        Backend::Remote(provider) => {
            let answer = crate::ai::providers::complete(provider, prompt).unwrap_or_else(|e| {
                log(format!("   La IA ({}) falló: {e:#}", provider.label()));
                String::new()
            });
            let found = moments::extract_json_array(&answer);
            if found.is_empty() && !answer.is_empty() {
                let preview: String = answer.chars().take(300).collect();
                diagnostics::write(&format!("IA sin momentos válidos: {preview:?}"));
            }
            return found;
        }
    };
    let mut opts = GenerateOptions {
        num_gpu: profile.ollama_num_gpu,
        num_ctx: profile.ollama_num_ctx + extra_ctx,
        threads: profile.ollama_threads,
    };
    let mut answer = ollama.generate(model, prompt, &opts);
    if answer.trim().is_empty() && opts.num_gpu != Some(0) {
        log(format!(
            "   Reintentando {model} en CPU tras fallo con GPU…"
        ));
        opts.num_gpu = Some(0);
        answer = ollama.generate(model, prompt, &opts);
    }
    let found = moments::extract_json_array(&answer);
    if found.is_empty() && !answer.is_empty() {
        let preview: String = answer.chars().take(300).collect();
        diagnostics::write(&format!("Ollama sin momentos válidos: {preview:?}"));
    }
    found
}

/// Finds the best moments of a block (ported from `buscar_momentos_con_ollama`).
pub fn find_moments(
    backend: &Backend,
    req: &FindRequest,
    log: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Moment>> {
    if req.segments.is_empty() {
        return Ok(Vec::new());
    }
    check(cancel)?;
    let min_clips = req.min_clips.max(1);
    let max_clips = req.max_clips.max(min_clips);
    let range_min = req
        .segments
        .iter()
        .map(|s| s.start)
        .fold(f64::INFINITY, f64::min);
    let range_max = req
        .segments
        .iter()
        .map(|s| s.end)
        .fold(f64::NEG_INFINITY, f64::max);
    if range_max <= range_min {
        return Ok(Vec::new());
    }
    let transcript = moments::format_segments(req.segments, backend.prompt_chars(req.profile));
    if transcript.trim().is_empty() {
        return Ok(Vec::new());
    }
    let target = if range_max - range_min >= 120.0 {
        max_clips
    } else {
        min_clips
    };
    let prompt = moments::build_prompt(
        range_min,
        range_max,
        target,
        req.durations,
        &transcript,
        req.guide,
    );
    // Room for the skills, so that they do not push the transcript out (3 bytes per token).
    let extra_ctx = req
        .guide
        .map_or(0, |g| (g.len() / 3).next_multiple_of(256) as u32);

    let mut candidates = ask(backend, &prompt, req.model, req.profile, extra_ctx, log);
    if candidates.is_empty()
        && req.model != FALLBACK_OLLAMA_MODEL
        && matches!(backend, Backend::Ollama(_))
    {
        check(cancel)?;
        log(format!(
            "   Cambiando de '{}' a '{FALLBACK_OLLAMA_MODEL}'…",
            req.model
        ));
        candidates = ask(
            backend,
            &prompt,
            FALLBACK_OLLAMA_MODEL,
            req.profile,
            extra_ctx,
            log,
        );
    }
    Ok(moments::normalize(
        &candidates,
        range_min,
        range_max,
        min_clips,
        max_clips,
        req.durations,
        true,
    ))
}

#[cfg(test)]
mod tests {
    use super::base_url;

    #[test]
    fn ollama_host_forms() {
        // SAFETY: tests in this module are the only ones touching OLLAMA_HOST.
        unsafe { std::env::set_var("OLLAMA_HOST", "0.0.0.0") };
        assert_eq!(base_url(), "http://127.0.0.1:11434");
        unsafe { std::env::set_var("OLLAMA_HOST", "http://gpu-box:8080/") };
        assert_eq!(base_url(), "http://gpu-box:8080");
        unsafe { std::env::remove_var("OLLAMA_HOST") };
        assert_eq!(base_url(), "http://127.0.0.1:11434");
    }
}
