//! Local AI through Ollama (`http://127.0.0.1:11434`).
//!
//! Ollama itself picks CUDA (NVIDIA), ROCm/Vulkan (AMD), Vulkan (Intel) or Metal
//! (Apple). We only send `num_gpu: 0` to force the CPU when the profile says so, and a
//! fixed `num_ctx` so the KV cache does not take gigabytes of RAM.

use std::io::{BufRead, BufReader};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::moments::{self, Durations, Moment, rating};
use crate::ai::providers::ProviderKind;
use crate::ai::providers::usage::{self, Area, Tokens};
use crate::ai::whisper::Segment;
use crate::infra::process::{check, is_cancelled};
use crate::infra::{diagnostics, home};
use crate::system::profile::{FALLBACK_OLLAMA_MODEL, Profile};

pub mod answers;
pub mod library;
pub mod pull;
pub mod roomy;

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
        Ok(self.installed_sizes()?.into_iter().map(|m| m.0).collect())
    }

    /// Name and size in bytes of each model.
    pub fn installed_sizes(&self) -> Result<Vec<(String, u64)>> {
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
            .filter_map(|m| Some((m["name"].as_str()?.to_string(), m["size"].as_u64()?)))
            .filter(|(name, _)| !roomy::is_ours(name))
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

    /// Asks for JSON output. An empty string means the request failed; the only error is
    /// that the user cancelled. The answer comes in pieces, read in another thread: when
    /// nobody waits for them any more the connection closes, and Ollama stops working.
    pub fn generate(
        &self,
        model: &str,
        prompt: &str,
        opts: &GenerateOptions,
        cancel: Option<&AtomicBool>,
    ) -> Result<String> {
        // Sometimes a model repeats itself without end: the longest answer takes half of this,
        // and what was already written is still read.
        const LONGEST: u32 = 1500;
        let mut options = json!({
            "temperature": 0.3,
            "num_ctx": opts.num_ctx,
            "num_predict": LONGEST,
        });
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
            "stream": true,
            "keep_alive": "5m",
            "options": options,
        });
        let (tx, rx) = mpsc::channel::<Result<Value>>();
        let agent = self.agent.clone();
        let url = format!("{}/api/generate", self.base);
        thread::spawn(move || {
            let response = match agent.post(url).send_json(&payload) {
                Ok(response) => response,
                Err(e) => {
                    let _ = tx.send(Err(e.into()));
                    return;
                }
            };
            for line in BufReader::new(response.into_body().into_reader()).lines() {
                let piece = line
                    .map_err(anyhow::Error::from)
                    .and_then(|line| Ok(serde_json::from_str(&line)?));
                let failed = piece.is_err();
                if tx.send(piece).is_err() || failed {
                    return;
                }
            }
        });

        let mut answer = String::new();
        let error = loop {
            check(cancel)?;
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(piece)) => {
                    if let Some(error) = piece["error"].as_str() {
                        break error.to_string();
                    }
                    answer.push_str(piece["response"].as_str().unwrap_or_default());
                    if piece["done"] == true {
                        let count = |name: &str| piece[name].as_u64().unwrap_or(0);
                        let used = Tokens {
                            calls: 1,
                            input: count("prompt_eval_count"),
                            output: count("eval_count"),
                        };
                        usage::record(ProviderKind::Ollama, model, Area::Clips, used);
                        return Ok(answer);
                    }
                }
                Ok(Err(e)) => break format!("{e:#}"),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break "la respuesta se cortó".into(),
            }
        };
        diagnostics::write(&format!(
            "Ollama ({model}, num_gpu={:?}) falló: {error}",
            opts.num_gpu
        ));
        Ok(String::new())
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
            _ if profile.tier <= crate::system::profile::Tier::Low => 2500,
            _ => 4800,
        }
    }

    /// Room for what the user thought of other clips.
    pub fn taste_chars(&self, profile: &Profile) -> usize {
        match self {
            Backend::Remote(r) if !crate::ai::providers::preset(r.kind).local => 4000,
            _ if profile.tier <= crate::system::profile::Tier::Low => 800,
            _ => 1600,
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
    /// What was said right before the block.
    pub before: &'a str,
    /// Seconds that are much louder than the rest of the video.
    pub peaks: &'a [usize],
}

struct Question<'a> {
    prompt: &'a str,
    model: &'a str,
    profile: &'a Profile,
    extra_ctx: u32,
    /// Whether an answer is worth keeping: a bad one is asked again the next time.
    good: &'a dyn Fn(&[answers::Item]) -> bool,
}

/// The answer it gave before to this same question, or a new one.
fn ask(
    backend: &Backend,
    q: &Question,
    log: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
) -> Result<answers::Items> {
    let who = match backend {
        Backend::Ollama(ollama) => format!("{} {}", ollama.base, q.model),
        Backend::Remote(r) => format!("{} {}", r.base_url.as_deref().unwrap_or(""), r.label()),
    };
    let file = answers::file(&home::answers_dir(), &who, q.prompt);
    if let Some(found) = answers::load(&file) {
        log("   La IA ya respondió a esta parte: se reutiliza".into());
        return Ok(found);
    }
    let found = ask_now(backend, q, log, cancel)?;
    if (q.good)(&found) {
        answers::save(&file, &found);
    }
    Ok(found)
}

/// One model, retrying on CPU when the GPU answer is empty.
fn ask_now(
    backend: &Backend,
    q: &Question,
    log: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
) -> Result<answers::Items> {
    let Question {
        prompt,
        model,
        profile,
        extra_ctx,
        ..
    } = *q;
    let ollama = match backend {
        Backend::Ollama(ollama) => *ollama,
        Backend::Remote(provider) => {
            let answer = match crate::ai::providers::complete_unless(
                provider,
                prompt,
                Area::Clips,
                cancel,
            ) {
                Ok(answer) => answer,
                Err(e) if is_cancelled(&e) => return Err(e),
                Err(e) => {
                    log(format!("   La IA ({}) falló: {e:#}", provider.label()));
                    String::new()
                }
            };
            let found = moments::extract_json_array(&answer);
            if found.is_empty() && !answer.is_empty() {
                let preview: String = answer.chars().take(300).collect();
                diagnostics::write(&format!("IA sin momentos válidos: {preview:?}"));
            }
            return Ok(found);
        }
    };
    let mut opts = GenerateOptions {
        num_gpu: profile.ollama_num_gpu,
        num_ctx: profile.ollama_num_ctx + extra_ctx,
        threads: profile.ollama_threads,
    };
    let mut answer = ollama.generate(model, prompt, &opts, cancel)?;
    if answer.trim().is_empty() && opts.num_gpu != Some(0) {
        log(format!(
            "   Reintentando {model} en CPU tras fallo con GPU…"
        ));
        opts.num_gpu = Some(0);
        answer = ollama.generate(model, prompt, &opts, cancel)?;
    }
    let found = moments::extract_json_array(&answer);
    if found.is_empty() && !answer.is_empty() {
        let preview: String = answer.chars().take(300).collect();
        diagnostics::write(&format!("Ollama sin momentos válidos: {preview:?}"));
    }
    Ok(found)
}

/// Room for the skills, so that they do not push the transcript out (3 bytes per token).
fn guide_ctx(guide: Option<&str>) -> u32 {
    guide.map_or(0, |g| (g.len() / 3).next_multiple_of(256) as u32)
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
    let mut transcript = moments::format_segments(req.segments, backend.prompt_chars(req.profile));
    if transcript.trim().is_empty() {
        return Ok(Vec::new());
    }
    if !req.peaks.is_empty() {
        let peaks: Vec<String> = req.peaks.iter().map(|p| format!("{p}s")).collect();
        transcript = format!(
            "(El volumen sube mucho, quizá por gritos o risas, hacia: {})\n{transcript}",
            peaks.join(", ")
        );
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
        req.before,
    );
    let extra_ctx = guide_ctx(req.guide) + guide_ctx(Some(req.before));

    let read = |items: &[answers::Item], fallback: bool| {
        moments::normalize(
            items,
            range_min,
            range_max,
            min_clips,
            max_clips,
            req.durations,
            fallback,
        )
    };
    let question = Question {
        prompt: &prompt,
        model: req.model,
        profile: req.profile,
        extra_ctx,
        good: &|items| !read(items, false).is_empty(),
    };
    let mut candidates = ask(backend, &question, log, cancel)?;
    if candidates.is_empty()
        && req.model != FALLBACK_OLLAMA_MODEL
        && matches!(backend, Backend::Ollama(o) if o.has_model(FALLBACK_OLLAMA_MODEL))
    {
        check(cancel)?;
        log(format!(
            "   Cambiando de '{}' a '{FALLBACK_OLLAMA_MODEL}'…",
            req.model
        ));
        let question = Question {
            model: FALLBACK_OLLAMA_MODEL,
            ..question
        };
        candidates = ask(backend, &question, log, cancel)?;
    }
    Ok(read(&candidates, true))
}

/// What is needed to compare the moments of one video.
pub struct RateRequest<'a> {
    pub segments: &'a [Segment],
    pub niche: &'a str,
    /// The same guide the moments were found with.
    pub guide: Option<&'a str>,
    pub model: &'a str,
    pub profile: &'a Profile,
}

/// Compares moments of one video side by side: a score from 0 to 100 for each one the AI
/// rated.
pub fn rate_moments(
    backend: &Backend,
    req: &RateRequest,
    moments: &[Moment],
    log: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Option<u8>>> {
    let mut out = Vec::new();
    for part in moments.chunks(rating::batch(backend.prompt_chars(req.profile))) {
        check(cancel)?;
        let prompt = rating::prompt(part, req.segments, req.niche, req.guide);
        let question = Question {
            prompt: &prompt,
            model: req.model,
            profile: req.profile,
            extra_ctx: guide_ctx(req.guide),
            good: &|items| rating::read(items, part.len()).iter().all(Option::is_some),
        };
        let answer = ask(backend, &question, log, cancel)?;
        out.extend(rating::read(&answer, part.len()));
    }
    Ok(out)
}

/// How much each moment resembles the clips that were useful to the user (`good`) and not
/// the others (`bad`), from 0 to 100.
pub fn rate_taste(
    backend: &Backend,
    req: &RateRequest,
    moments: &[Moment],
    (good, bad): (&str, &str),
    log: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Option<u8>>> {
    let extra_ctx = guide_ctx(Some(good)) + guide_ctx(Some(bad));
    let mut out = Vec::new();
    for part in moments.chunks(rating::batch(backend.prompt_chars(req.profile))) {
        check(cancel)?;
        let prompt = rating::taste_prompt(part, req.segments, good, bad);
        let question = Question {
            prompt: &prompt,
            model: req.model,
            profile: req.profile,
            extra_ctx,
            good: &|items| {
                let read = rating::read_taste(items, part.len());
                read.iter().all(Option::is_some)
            },
        };
        let answer = ask(backend, &question, log, cancel)?;
        out.extend(rating::read_taste(&answer, part.len()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    use super::*;

    /// An Ollama that writes one piece and then goes on forever. Says when it was left.
    #[test]
    fn cancelling_does_not_wait_for_the_answer() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ollama = Ollama {
            base: format!("http://{}", server.local_addr().unwrap()),
            ..Ollama::new()
        };
        let left = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let _ = socket.read(&mut [0; 4096]);
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(20) {
                if socket.write_all(b"{\"response\":\" \"}\n").is_err() {
                    return true;
                }
                thread::sleep(Duration::from_millis(20));
            }
            false
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let button = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            button.store(true, Ordering::Relaxed);
        });
        let opts = GenerateOptions {
            num_gpu: None,
            num_ctx: 1024,
            threads: 0,
        };
        let started = Instant::now();
        let error = ollama
            .generate("x", "hola", &opts, Some(&cancel))
            .unwrap_err();
        assert!(is_cancelled(&error));
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(left.join().unwrap(), "the connection stayed open");
    }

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
