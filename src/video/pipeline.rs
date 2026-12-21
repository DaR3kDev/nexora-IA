//! The full job: several videos → transcription → AI moments → clips (+ montage).
//!
//! Memory plan (the reason for the three separate phases, one file each):
//! 1. [`transcription`]: every video, block by block. Only Whisper is in memory, and only
//!    while a block is processed (it is a separate process).
//! 2. [`analysis`]: the LLM reads the text. Whisper is gone; the LLM is unloaded at the end.
//! 3. [`editing`]: one FFmpeg at a time. No model is resident any more.
//!
//! Peak RAM is therefore max(Whisper, LLM, FFmpeg) instead of their sum, and the only
//! data kept between phases is text (a 3-hour video is well under 1 MB of segments).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::ai::moments::Durations;
use crate::ai::skills::{self, Skill};
use crate::ai::{Backend, Ollama};
use crate::infra::{fsx, home};
use crate::system::profile::Profile;
use crate::video::editor::Layout;
use crate::video::media::encoder::EncoderConfig;

mod analysis;
mod cache;
mod editing;
mod preflight;
mod report;
mod transcription;

pub const MIN_CLIPS_PER_BLOCK: usize = 1;
pub const MAX_CLIPS_PER_BLOCK: usize = 2;

#[derive(Debug, Clone)]
pub struct Job {
    pub videos: Vec<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub layout: Layout,
    pub montage: bool,
    /// Draw what is said on the clips.
    pub subtitles: bool,
    /// Guides for the AI, and the niche or topic of the videos.
    pub skills: Vec<Skill>,
    pub niche: String,
    pub max_clip_secs: f64,
    pub language: String,
    pub ollama_model: Option<String>,
    /// AI from the IA page when it is not the local Ollama (cloud, llama.cpp…).
    pub remote_ai: Option<crate::ai::providers::Resolved>,
    pub whisper_model: Option<String>,
    pub keep_temp: bool,
}

/// A clip that was just written.
#[derive(Debug, Clone)]
pub struct ClipInfo {
    pub path: PathBuf,
    pub title: String,
    /// File name of the source video (or "Todos los videos" for the montage).
    pub source: String,
    pub secs: f64,
    /// Why it was chosen, if a skill asked for it.
    pub note: String,
}

pub enum Event {
    Log(String),
    Progress { fraction: f32, label: String },
    Clip(ClipInfo),
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub output_dir: PathBuf,
    pub clips: Vec<PathBuf>,
    pub montage: Option<PathBuf>,
}

/// Log lines and progress for the UI (or the console).
struct Emitter<'a> {
    emit: &'a dyn Fn(Event),
}

impl Emitter<'_> {
    fn log(&self, text: impl Into<String>) {
        let text = text.into();
        crate::infra::diagnostics::write(&text);
        (self.emit)(Event::Log(text));
    }

    /// Phase weights: transcription 60 %, AI 25 %, editing 15 %.
    fn progress(&self, phase: usize, done: usize, total: usize, label: impl Into<String>) {
        let (base, weight) = [(0.0, 0.60), (0.60, 0.25), (0.85, 0.15)][phase.min(2)];
        let part = if total == 0 {
            1.0
        } else {
            done as f32 / total as f32
        };
        (self.emit)(Event::Progress {
            fraction: base + weight * part.clamp(0.0, 1.0),
            label: label.into(),
        });
    }
}

fn default_output_dir(videos: &[PathBuf]) -> PathBuf {
    let first = &videos[0];
    let parent = first
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    parent.join("nexora_clips")
}

pub fn run(
    job: &Job,
    profile: &Profile,
    encoder: &EncoderConfig,
    emit: &dyn Fn(Event),
    cancel: &AtomicBool,
) -> Result<Summary> {
    let out = Emitter { emit };
    let cancel = Some(cancel);
    if job.videos.is_empty() {
        bail!("Agrega al menos un video");
    }
    for video in &job.videos {
        if !video.is_file() {
            bail!("No se encontró el video: {}", video.display());
        }
    }
    let durations = Durations::with_max(job.max_clip_secs);
    let layout = if job.montage {
        job.layout.for_montage()
    } else {
        job.layout
    };

    let ollama = Ollama::new();
    let ready = preflight::check(job, profile, &ollama, &out, cancel)?;
    out.log(profile.summary());
    out.log(format!(
        "Videos: {} | Formato: {} | Clips de hasta {:.0} s | Codificador: {}{}",
        job.videos.len(),
        layout.label(),
        durations.max,
        encoder.encoder.ffmpeg_name(),
        if job.montage { " | Montaje: sí" } else { "" }
    ));
    let output_dir = job
        .output_dir
        .clone()
        .unwrap_or_else(|| default_output_dir(&job.videos));
    std::fs::create_dir_all(&output_dir)?;
    let temp = fsx::TempDir::new(&home::temp_dir(), job.keep_temp)?;

    // Phase 1. Whisper is dropped as soon as it is done.
    let transcripts = transcription::run(
        job,
        profile,
        &ready.whisper,
        &ready.whisper_name,
        &temp,
        &out,
        cancel,
    )?;
    drop(ready.whisper);
    if transcripts.iter().all(Vec::is_empty) {
        bail!("No se detectó voz en los videos.");
    }

    // Phase 2. The local LLM is unloaded afterwards, whatever happened.
    let backend = match &job.remote_ai {
        Some(provider) => Backend::Remote(provider),
        None => Backend::Ollama(&ollama),
    };
    let guide = skills::guide(&job.skills, &job.niche, backend.guide_chars(profile));
    if !job.skills.is_empty() {
        let names: Vec<&str> = job.skills.iter().map(|s| s.name.as_str()).collect();
        out.log(format!(
            "Skills en uso: {}. La IA no busca en internet: las referencias de nicho no están verificadas en vivo.",
            names.join(", ")
        ));
    }
    let found = analysis::run(
        &analysis::Analysis {
            backend: &backend,
            llm: &ready.llm,
            profile,
            durations,
            guide: guide.as_deref(),
        },
        &transcripts,
        &out,
        cancel,
    );
    if job.remote_ai.is_none() {
        ollama.unload(&ready.llm);
    }
    let moments = found?;
    if moments.iter().all(Vec::is_empty) {
        bail!("La IA no devolvió momentos válidos.");
    }

    // Phase 3.
    let edited = editing::run(
        job,
        &editing::Editing {
            layout,
            transcripts: &transcripts,
            moments: &moments,
            temp: &temp,
            output_dir: &output_dir,
            encoder,
        },
        &out,
        cancel,
    )?;

    report::write(
        &output_dir,
        &report::ReportData {
            profile,
            encoder: edited.encoder.encoder.ffmpeg_name(),
            whisper_model: &ready.whisper_name,
            llm: &ready.llm,
            videos: &job.videos,
            transcripts: &transcripts,
            moments: &moments,
        },
    )?;
    out.progress(2, 1, 1, format!("Listo: {} clip(s)", edited.clips.len()));
    out.log(format!(
        "Proceso terminado. Clips generados: {} en {}",
        edited.clips.len(),
        output_dir.display()
    ));
    Ok(Summary {
        output_dir,
        clips: edited.clips,
        montage: edited.montage,
    })
}
