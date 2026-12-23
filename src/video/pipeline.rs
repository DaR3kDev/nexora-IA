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
use nexora_ui::{LineKind, Spotted, TextLook};
use serde::Serialize;

use crate::ai::moments::rating::Keep;
use crate::ai::moments::taste::{self, Example};
use crate::ai::moments::{Durations, Moment};
use crate::ai::skills::{self, Skill};
use crate::ai::whisper::Segment;
use crate::ai::{Backend, Ollama};
use crate::infra::{disk, fsx, home};
use crate::system::profile::Profile;
use crate::video::clip::editor::Layout;
use crate::video::clip::quality::Quality;
use crate::video::media::encoder::EncoderConfig;

mod analysis;
mod cache;
mod editing;
mod preflight;
mod report;
mod transcription;
mod voices;

pub const MIN_CLIPS_PER_BLOCK: usize = 1;
pub const MAX_CLIPS_PER_BLOCK: usize = 2;

/// Bytes for a few clips, or for the audio of a block.
const LEAST_SPACE: u64 = 300_000_000;

#[derive(Debug, Clone)]
pub struct Job {
    pub videos: Vec<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub layout: Layout,
    pub quality: Quality,
    pub montage: bool,
    /// Draw what is said on the clips.
    pub subtitles: bool,
    pub look: TextLook,
    /// Guides for the AI, and the niche or topic of the videos.
    pub skills: Vec<Skill>,
    pub niche: String,
    /// What the user thought of other clips.
    pub taste: Vec<Example>,
    pub max_clip_secs: f64,
    /// Which moments become clips.
    pub keep: Keep,
    pub language: String,
    /// Audio track with the streamer's voice, from 1; 0 finds it.
    pub microphone: usize,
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
    /// From 0 to 100, if the AI rated it.
    pub score: Option<u8>,
    /// Why it was chosen, if a skill asked for it.
    pub note: String,
}

pub enum Event {
    Log(LineKind, String),
    Progress {
        /// 0 = listening, 1 = choosing, 2 = cutting.
        step: usize,
        fraction: f32,
        label: String,
    },
    /// How a video sounds so far: one number (dB) per second.
    Sound {
        video: usize,
        name: String,
        secs: f64,
        levels: Vec<f32>,
    },
    /// A phrase of the video of the last `Sound`; without text, only how far it is known.
    Heard {
        start: f64,
        end: f64,
        text: String,
    },
    /// The moments of a video, each time they change.
    Spotted {
        video: usize,
        moments: Vec<Spotted>,
    },
    /// The video it is working on.
    Video(usize),
    Clip(ClipInfo),
}

/// What the AI found, for the user to choose.
pub struct Proposal<'a> {
    /// Position of the video, moment and whether the AI would cut it; in order of time.
    pub moments: Vec<(usize, Moment, bool)>,
    pub transcripts: &'a [Vec<Segment>],
    pub layout: Layout,
}

/// Gives back the moments to cut, with the position of their video.
pub type Review<'a> = &'a dyn Fn(Proposal) -> Result<Vec<(usize, Moment)>>;

/// Everything that was found, in order of time.
fn proposed(found: Vec<analysis::Found>) -> Vec<(usize, Moment, bool)> {
    let mut all = Vec::new();
    for (video, found) in found.into_iter().enumerate() {
        let from = all.len();
        all.extend(found.kept.into_iter().map(|m| (video, m, true)));
        all.extend(found.rest.into_iter().map(|m| (video, m, false)));
        all[from..].sort_by(|a, b| a.1.start.total_cmp(&b.1.start));
    }
    all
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
        let text = text.trim();
        match text.strip_prefix("Aviso: ") {
            Some(warning) => self.line(LineKind::Warning, warning),
            None => self.line(LineKind::Info, text),
        }
    }

    /// The title of a part of the job.
    fn step(&self, text: impl AsRef<str>) {
        self.line(LineKind::Step, text.as_ref());
    }

    fn line(&self, kind: LineKind, text: &str) {
        crate::infra::diagnostics::write(text);
        (self.emit)(Event::Log(kind, text.to_string()));
    }

    fn progress(&self, step: usize, done: usize, total: usize, label: impl Into<String>) {
        let part = if total == 0 {
            1.0
        } else {
            done as f32 / total as f32
        };
        self.progress_to(step, part, label);
    }

    /// Weight of each step: transcription 60 %, AI 25 %, editing 15 %.
    fn progress_to(&self, step: usize, part: f32, label: impl Into<String>) {
        let (base, weight) = [(0.0, 0.60), (0.60, 0.25), (0.85, 0.15)][step.min(2)];
        (self.emit)(Event::Progress {
            step,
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
    review: Option<Review>,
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
    out.step("Preparación");
    out.log(profile.summary().replace(" | ", " · "));
    out.log(format!(
        "Videos: {} · Formato: {} · Clips de hasta {:.0} s · Codificador: {}{}",
        job.videos.len(),
        layout.label(),
        durations.max,
        encoder.encoder.ffmpeg_name(),
        if job.montage { " · Montaje: sí" } else { "" }
    ));
    let output_dir = job
        .output_dir
        .clone()
        .unwrap_or_else(|| default_output_dir(&job.videos));
    std::fs::create_dir_all(&output_dir)?;
    // Better to know before the long work than after it.
    disk::ensure_clips_fit(&output_dir, LEAST_SPACE)?;
    disk::ensure_clips_fit(&home::temp_dir(), LEAST_SPACE)?;
    let temp = fsx::TempDir::new(&home::temp_dir(), job.keep_temp)?;

    // Phase 1. Whisper is dropped as soon as it is done.
    let transcription::Heard {
        transcripts,
        tracks,
    } = transcription::run(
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
    let written = skills::guide(&job.skills, &job.niche, backend.guide_chars(profile));
    let learned = taste::guide(&job.taste, &job.niche, backend.taste_chars(profile));
    if learned.is_some() {
        let (good, bad) = taste::count(&job.taste);
        out.log(format!(
            "La IA tiene en cuenta tus respuestas: {good} clip(s) que te sirvieron y {bad} que no."
        ));
    }
    let guide = match (&written, learned) {
        (Some(written), Some(learned)) => Some(format!("{written}{learned}")),
        (written, learned) => learned.or_else(|| written.clone()),
    };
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
            asked: written.as_deref(),
            taste: taste::groups(&job.taste, &job.niche),
            niche: &job.niche,
            keep: job.keep,
            tracks: &tracks,
        },
        &transcripts,
        &out,
        cancel,
    );
    if job.remote_ai.is_none() {
        ollama.unload(&ready.llm);
    }
    let found = found?;
    if found.iter().all(|f| f.kept.is_empty()) {
        bail!("La IA no devolvió momentos válidos.");
    }
    let moments: Vec<Vec<Moment>> = match review {
        None => found.into_iter().map(|f| f.kept).collect(),
        Some(review) => {
            out.progress(1, 1, 1, "Esperando a que elijas los momentos");
            out.log("Esperando a que elijas los momentos…");
            let chosen = review(Proposal {
                moments: proposed(found),
                transcripts: &transcripts,
                layout,
            })?;
            let mut moments = vec![Vec::new(); job.videos.len()];
            for (video, moment) in chosen {
                moments[video].push(moment);
            }
            for (video, chosen) in moments.iter().enumerate() {
                (out.emit)(Event::Spotted {
                    video,
                    moments: analysis::spotted(chosen, &[]),
                });
            }
            out.log(format!(
                "Elegiste {} momento(s)",
                moments.iter().map(Vec::len).sum::<usize>()
            ));
            moments
        }
    };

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
