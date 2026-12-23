//! Phase 1: every video, block by block. Only Whisper is in memory, and only while a block
//! is processed; the full WAV is never written.

use std::sync::atomic::AtomicBool;

use anyhow::Result;

use nexora_ui::clock;

use super::{Emitter, Event, Job, cache, voices};
use crate::ai::whisper::{Segment, Whisper};
use crate::infra::fsx::TempDir;
use crate::infra::home;
use crate::infra::process::{check, is_cancelled};
use crate::system::profile::Profile;
use crate::video::audio::loudness::{self, Track};
use crate::video::audio::microphone;
use crate::video::media;

/// What there is in the audio of each video.
pub struct Heard {
    pub transcripts: Vec<Vec<Segment>>,
    /// `None` if the loudness tells nothing.
    pub tracks: Vec<Option<Track>>,
}

pub fn run(
    job: &Job,
    profile: &Profile,
    whisper: &Whisper,
    whisper_name: &str,
    temp: &TempDir,
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Heard> {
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
    out.step(format!("Escuchar el video · Whisper {whisper_name}"));
    // What was transcribed with the silences is made again, once: it reads much better.
    let heard_by = if whisper.skips_silence() {
        format!("{whisper_name}+silencios")
    } else {
        whisper_name.to_string()
    };
    let mut transcripts = Vec::new();
    let mut tracks = Vec::new();
    let mut done = 0;
    let mut transcribed = false;
    let dir = home::transcripts_dir();
    for (index, (video, duration, blocks)) in plans.iter().enumerate() {
        let name = video
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let voice = microphone::choose(video, *duration, job.microphone, &temp.path, cancel)?;
        let track = voice.track;
        if track > 0 {
            out.log(format!(
                "{name}: se escucha solo tu micrófono (pista {})",
                track + 1
            ));
        }
        if voice.missing_in_mix {
            out.log(format!(
                "Aviso: en la pista 1 de {name} no se oye tu voz, y los clips usan esa pista. En OBS, marca también la pista 1 en tu micrófono."
            ));
        }
        // Each track says something else.
        let heard_by = match track {
            0 => heard_by.clone(),
            _ => format!("{heard_by}+pista{}", track + 1),
        };
        let file = cache::Key {
            video,
            model: &heard_by,
            language: &job.language,
            block_secs: block,
        }
        .file(&dir);
        let mut transcript = file.as_deref().map(cache::load).unwrap_or_default();
        transcript.blocks.truncate(*blocks);
        transcript.loudness.truncate(*blocks);
        transcript.languages.truncate(*blocks);
        // With the processor it would take as long as transcribing again.
        // The microphone only has the streamer.
        let mut tell_voices = whisper.uses_gpu() && track == 0;
        let ready = transcript.blocks.len();
        let sound = |levels: &[Vec<f32>]| {
            (out.emit)(Event::Sound {
                video: index,
                name: name.clone(),
                secs: *duration,
                levels: levels.concat(),
            });
        };
        sound(&transcript.loudness);
        if ready > 0 {
            done += ready;
            let until = (ready as f64 * block).min(*duration);
            (out.emit)(Event::Heard {
                start: until,
                end: until,
                text: String::new(),
            });
            out.log(if ready == *blocks {
                format!("{name}: ya estaba transcrito, se reutiliza")
            } else {
                format!("{name}: se retoma en la parte {} de {blocks}", ready + 1)
            });
        }
        let measured = ready.min(transcript.loudness.len());
        let first = if tell_voices {
            measured.min(transcript.languages.len())
        } else {
            measured
        };
        for b in first..*blocks {
            check(cancel)?;
            let offset = b as f64 * block;
            let length = block.min(duration - offset);
            if length < 0.5 {
                if b >= ready {
                    transcript.blocks.push(Vec::new());
                    done += 1;
                }
                if b >= transcript.loudness.len() {
                    transcript.loudness.push(Vec::new());
                }
                if b >= transcript.languages.len() {
                    transcript.languages.push(Vec::new());
                }
                continue;
            }
            let wav = temp.path.join(format!("v{index}_b{b}.wav"));
            let tell = |transcript: &mut cache::Transcript, on: &mut bool| -> Result<()> {
                if !*on || !whisper.uses_gpu() || b != transcript.languages.len() {
                    return Ok(());
                }
                match voices::languages(whisper, &wav, &transcript.blocks[b], offset, temp, cancel)
                {
                    Ok(list) => transcript.languages.push(list),
                    Err(e) if is_cancelled(&e) => return Err(e),
                    // Only the clips lose this hint.
                    Err(e) => {
                        *on = false;
                        crate::infra::diagnostics::write(&format!(
                            "no se pudo separar la voz del juego: {e:#}"
                        ));
                    }
                }
                Ok(())
            };
            if b < ready {
                // Transcribed before Nexora listened to the loudness or to who talks.
                media::extract_audio_block(video, track, offset, length, &wav, cancel)?;
                if b >= transcript.loudness.len() {
                    transcript.loudness.push(loudness_of(&wav, length));
                    sound(&transcript.loudness);
                }
                tell(&mut transcript, &mut tell_voices)?;
                let _ = std::fs::remove_file(&wav);
                if let Some(file) = &file {
                    cache::save(file, &transcript);
                }
                continue;
            }
            let which = if plans.len() > 1 {
                format!(" {} de {}", index + 1, plans.len())
            } else {
                String::new()
            };
            let listening = |at: f64| {
                let part = ((at - offset) / length).clamp(0.0, 1.0) as f32;
                out.progress_to(
                    0,
                    (done as f32 + part) / total_blocks as f32,
                    format!(
                        "Escuchando el video{which}: {} de {}",
                        clock(at),
                        clock(*duration)
                    ),
                );
            };
            listening(offset);
            out.log(format!(
                "{name}: parte {} de {blocks}, de {} a {}",
                b + 1,
                clock(offset),
                clock(offset + length)
            ));
            media::extract_audio_block(video, track, offset, length, &wav, cancel)?;
            if b >= transcript.loudness.len() {
                transcript.loudness.push(loudness_of(&wav, length));
                sound(&transcript.loudness);
            }
            if whisper.needs_trial() {
                let at = (track, offset + length / 2.0);
                try_card(whisper, video, at, temp, out, cancel)?;
            }
            let result = whisper.transcribe(&wav, offset, cancel, &|start, end, text| {
                let end = end.min(offset + length);
                (out.emit)(Event::Heard {
                    start,
                    end,
                    text: text.to_string(),
                });
                listening(end);
            });
            transcript.blocks.push(result?);
            tell(&mut transcript, &mut tell_voices)?;
            if !job.keep_temp {
                let _ = std::fs::remove_file(&wav);
            }
            if let Some(file) = &file {
                cache::save(file, &transcript);
            }
            // The end may be silent.
            (out.emit)(Event::Heard {
                start: offset + length,
                end: offset + length,
                text: String::new(),
            });
            transcribed = true;
            done += 1;
        }
        let mut segments = transcript.blocks.concat();
        let game = voices::mark(&mut segments, &transcript.languages, block, &job.language);
        if transcribed && !whisper.uses_gpu() && profile.whisper_gpu {
            out.log(
                "Aviso: whisper.cpp está usando la CPU (la GPU falló o el binario es solo CPU).",
            );
        }
        out.log(format!("{name}: {} frases", segments.len()));
        if game > 0 {
            out.log(format!(
                "{name}: {game} son diálogos del juego en otro idioma, no se usan para elegir"
            ));
        }
        transcripts.push(segments);
        tracks.push(Track::new(transcript.loudness.concat()));
    }
    cache::prune(&dir);
    Ok(Heard {
        transcripts,
        tracks,
    })
}

/// Only once on each computer: which one transcribes better, the card or the processor.
fn try_card(
    whisper: &Whisper,
    video: &std::path::Path,
    (track, at): (usize, f64),
    temp: &TempDir,
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    const SECS: f64 = 28.0;
    out.log("Probando tu gráfica para transcribir (solo la primera vez)…");
    let wav = temp.path.join("prueba.wav");
    media::extract_audio_block(video, track, at, SECS, &wav, cancel)?;
    let gain = whisper.try_card(&wav, cancel);
    let _ = std::fs::remove_file(&wav);
    out.log(match gain? {
        Some(times) => format!("Tu gráfica transcribe {times:.1} veces más rápido: se usa"),
        None => "Esta vez se transcribe con el procesador".into(),
    });
    Ok(())
}

/// One number per second, so that the blocks one after another match the video's time. A
/// failure only leaves the clips without this hint.
fn loudness_of(wav: &std::path::Path, length: f64) -> Vec<f32> {
    let mut seconds = loudness::measure(wav).unwrap_or_else(|e| {
        crate::infra::diagnostics::write(&format!("no se pudo medir el volumen: {e:#}"));
        Vec::new()
    });
    seconds.resize(length.round() as usize, loudness::SILENCE);
    seconds
}
