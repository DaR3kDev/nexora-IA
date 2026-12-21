//! Phase 1: every video, block by block. Only Whisper is in memory, and only while a block
//! is processed; the full WAV is never written.

use std::sync::atomic::AtomicBool;

use anyhow::Result;

use super::{Emitter, Job, cache};
use crate::ai::whisper::{Segment, Whisper};
use crate::infra::fsx::TempDir;
use crate::infra::home;
use crate::infra::process::check;
use crate::system::profile::Profile;
use crate::video::media;

pub fn run(
    job: &Job,
    profile: &Profile,
    whisper: &Whisper,
    whisper_name: &str,
    temp: &TempDir,
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Vec<Segment>>> {
    let block = profile.block_secs;
    let mut plans = Vec::new();
    for video in &job.videos {
        let duration = media::duration_secs(video)?;
        plans.push((
            video.clone(),
            duration,
            (duration / block).ceil().max(1.0) as usize,
        ));
    }
    let total_blocks: usize = plans.iter().map(|p| p.2).sum();
    out.log("=== FASE 1/3: Transcribiendo audio con Whisper ===");
    let mut transcripts = Vec::new();
    let mut done = 0;
    let mut transcribed = false;
    let dir = home::transcripts_dir();
    for (index, (video, duration, blocks)) in plans.iter().enumerate() {
        let name = video
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file = cache::Key {
            video,
            model: whisper_name,
            language: &job.language,
            block_secs: block,
        }
        .file(&dir);
        let mut transcript = file.as_deref().map(cache::load).unwrap_or_default();
        transcript.blocks.truncate(*blocks);
        let ready = transcript.blocks.len();
        if ready > 0 {
            done += ready;
            out.log(if ready == *blocks {
                format!("-> {name}: ya estaba transcrito, se reutiliza")
            } else {
                format!("-> {name}: se retoma en el bloque {}/{blocks}", ready + 1)
            });
        }
        for b in ready..*blocks {
            check(cancel)?;
            let offset = b as f64 * block;
            let length = block.min(duration - offset);
            if length < 0.5 {
                transcript.blocks.push(Vec::new());
                done += 1;
                continue;
            }
            let label = format!(
                "Video {}/{} · bloque {}/{} ({:.0}s - {:.0}s)",
                index + 1,
                plans.len(),
                b + 1,
                blocks,
                offset,
                offset + length
            );
            out.progress(0, done, total_blocks, format!("Transcribiendo: {label}"));
            out.log(format!("-> {name}: {label}"));
            let wav = temp.path.join(format!("v{index}_b{b}.wav"));
            media::extract_audio_block(video, offset, length, &wav, cancel)?;
            let result = whisper.transcribe(&wav, offset, cancel);
            if !job.keep_temp {
                let _ = std::fs::remove_file(&wav);
            }
            transcript.blocks.push(result?);
            if let Some(file) = &file {
                cache::save(file, &transcript);
            }
            transcribed = true;
            done += 1;
        }
        let segments = transcript.blocks.concat();
        if transcribed && !whisper.uses_gpu() && profile.whisper_gpu {
            out.log(
                "Aviso: whisper.cpp está usando la CPU (la GPU falló o el binario es solo CPU).",
            );
        }
        out.log(format!("   {} segmentos de voz en {name}", segments.len()));
        transcripts.push(segments);
    }
    cache::prune(&dir);
    Ok(transcripts)
}
