//! Phase 3: one FFmpeg at a time cuts each clip (and joins the montage). No model is resident.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nexora_ui::clock;

use super::{ClipInfo, Emitter, Event, Job};
use crate::ai::moments::Moment;
use crate::ai::whisper::Segment;
use crate::infra::fsx::{self, TempDir};
use crate::infra::process::check;
use crate::infra::{disk, home};
use crate::video::clip::editor::{self, CutRequest, Layout};
use crate::video::clip::history::{self, Past};
use crate::video::clip::recipe::{self, Recipe};
use crate::video::media::{self, encoder::EncoderConfig};
use crate::video::subtitles::look::{self, Look};
use crate::video::subtitles::{self, Style};

/// Of a clip in 1080p, rather high. Larger ones grow with their pixels.
const BYTES_PER_SEC: f64 = 2.5e6;

pub struct Edited {
    pub clips: Vec<PathBuf>,
    pub montage: Option<PathBuf>,
    /// The encoder that worked (it falls back to software if the hardware one fails).
    pub encoder: EncoderConfig,
}

/// What to cut and where to put it.
pub struct Editing<'a> {
    pub layout: Layout,
    pub transcripts: &'a [Vec<Segment>],
    pub moments: &'a [Vec<Moment>],
    pub temp: &'a TempDir,
    pub output_dir: &'a Path,
    pub encoder: &'a EncoderConfig,
}

pub fn run(
    job: &Job,
    editing: &Editing,
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Edited> {
    let Editing {
        layout,
        transcripts,
        moments,
        temp,
        output_dir,
        encoder,
    } = *editing;
    let total_clips: usize = moments.iter().map(Vec::len).sum();
    out.step(format!("Cortar los clips · {total_clips}"));
    let frames = job
        .videos
        .iter()
        .map(|video| media::frame_size(video))
        .collect::<Result<Vec<_>>>()?;
    let mut sizes: Vec<_> = frames
        .iter()
        .map(|frame| job.quality.size(layout, *frame))
        .collect();
    if job.montage {
        // Clips can only be joined if all have the same size.
        let largest = sizes.iter().copied().max().unwrap_or_default();
        sizes.fill(largest);
    }
    let bytes: f64 = moments
        .iter()
        .zip(&sizes)
        .map(|(moments, (w, h))| {
            let secs: f64 = moments.iter().map(|m| m.end - m.start).sum();
            secs * BYTES_PER_SEC * (*w as f64 * *h as f64) / (1920.0 * 1080.0)
        })
        .sum();
    // The montage is another copy of every clip.
    let copies = if job.montage { 2.0 } else { 1.0 };
    disk::ensure_clips_fit(output_dir, (bytes * copies) as u64)?;
    let mut encoder = encoder.clone();
    let mut clips = Vec::new();
    let mut made = 0;
    let mut total_secs = 0.0;
    let multiple = job.videos.len() > 1;
    let subtitles = job.subtitles
        && {
            let supported = media::can_draw_subtitles();
            if !supported {
                out.log("Aviso: este FFmpeg no puede dibujar subtítulos (le falta libass); los clips salen sin ellos.");
            }
            supported
        };
    if subtitles {
        look::place(&home::fonts_dir(), &job.look.font, &temp.path)?;
    }
    for (index, video) in job.videos.iter().enumerate() {
        (out.emit)(Event::Video(index));
        let folder = if multiple {
            output_dir.join(stem(video))
        } else {
            output_dir.to_path_buf()
        };
        let has_audio = !job.montage || media::has_audio(video);
        let style = subtitles.then(|| Style::new(layout, frames[index]));
        for (n, moment) in moments[index].iter().enumerate() {
            check(cancel)?;
            let file = fsx::free_path(&folder.join(format!(
                "{:02}_{}.mp4",
                n + 1,
                fsx::sanitize_file_name(&moment.title)
            )));
            out.progress(
                2,
                made,
                total_clips,
                format!("Cortando el clip {} de {total_clips}", made + 1),
            );
            out.log(format!(
                "Clip {} de {total_clips}: {} ({} a {})",
                made + 1,
                moment.title,
                clock(moment.start),
                clock(moment.end)
            ));
            let text = style.and_then(|style| {
                subtitles::ass(
                    &transcripts[index],
                    (moment.start, moment.end),
                    editor::clip_start(moment.start),
                    style,
                    &job.look,
                )
            });
            let ass = match text {
                Some(text) => {
                    let path = temp.path.join(format!("clip_{index}_{n}.ass"));
                    std::fs::write(&path, text)?;
                    Some(path)
                }
                None => None,
            };
            let request = CutRequest {
                source: video,
                start: moment.start,
                end: moment.end,
                out: &file,
                layout,
                size: sizes[index],
                normalize: job.montage,
                source_has_audio: has_audio,
                subtitles: ass.as_deref(),
            };
            // The name was free: what is there after a failure is half a clip.
            encoder = editor::cut(&request, &encoder, cancel).inspect_err(|_| {
                let _ = std::fs::remove_file(&file);
            })?;
            // Only a convenience for the editor: the clip is already made.
            let (layout_index, camera) = layout.to_index();
            let start = editor::clip_start(moment.start);
            let end = moment.end + editor::MARGIN;
            let segments = recipe::nearby(&transcripts[index], start, end);
            let words = recipe::spoken_in(&segments, start, end);
            let saved = std::path::absolute(video)
                .map_err(anyhow::Error::from)
                .and_then(|source| {
                    recipe::save(
                        &home::edits_dir(),
                        &file,
                        Recipe {
                            title: moment.title.clone(),
                            source,
                            start,
                            end,
                            layout: layout_index,
                            camera,
                            camera_box: layout.camera(),
                            quality: job.quality.to_index(),
                            subtitles: job.subtitles,
                            look: Look::from(&job.look),
                            segments,
                        },
                    )
                });
            if let Err(e) = saved {
                crate::infra::diagnostics::write(&format!(
                    "no se guardó la receta del clip: {e:#}"
                ));
            }
            made_one(
                out,
                words,
                ClipInfo {
                    path: file.clone(),
                    title: moment.title.clone(),
                    source: video
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    secs: moment.end - moment.start,
                    score: moment.score,
                    note: moment.notes.summary(),
                },
            );
            total_secs += moment.end - moment.start;
            clips.push(file);
            made += 1;
        }
    }

    let montage = if job.montage && clips.len() > 1 {
        let file = fsx::free_path(&output_dir.join("montaje_final.mp4"));
        out.progress(2, made, total_clips, "Uniendo clips en el montaje…");
        out.log(format!(
            "Uniendo {} clips en {}",
            clips.len(),
            file.display()
        ));
        editor::montage(&clips, &file, cancel).inspect_err(|_| {
            let _ = std::fs::remove_file(&file);
        })?;
        made_one(
            out,
            String::new(),
            ClipInfo {
                path: file.clone(),
                title: "Montaje final".into(),
                source: "Todos los videos".into(),
                secs: total_secs,
                score: None,
                note: String::new(),
            },
        );
        Some(file)
    } else {
        None
    };
    Ok(Edited {
        clips,
        montage,
        encoder,
    })
}

/// Tells that a clip is ready and keeps it in the history.
fn made_one(out: &Emitter, words: String, clip: ClipInfo) {
    history::add(
        &home::history_file(),
        Past {
            path: clip.path.clone(),
            title: clip.title.clone(),
            source: clip.source.clone(),
            secs: clip.secs,
            score: clip.score,
            note: clip.note.clone(),
            words,
            made: history::now(),
        },
    );
    (out.emit)(Event::Clip(clip));
}

fn stem(path: &Path) -> String {
    fsx::sanitize_file_name(
        &path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "video".into()),
    )
}
