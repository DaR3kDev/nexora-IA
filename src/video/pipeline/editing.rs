//! Phase 3: one FFmpeg at a time cuts each clip (and joins the montage). No model is resident.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::Result;

use super::{ClipInfo, Emitter, Event, Job};
use crate::ai::moments::Moment;
use crate::ai::whisper::Segment;
use crate::infra::fsx::{self, TempDir};
use crate::infra::home;
use crate::infra::process::check;
use crate::video::editor::{self, CutRequest, Layout};
use crate::video::media::{self, encoder::EncoderConfig};
use crate::video::recipe::{self, Recipe};
use crate::video::subtitles::{self, Style};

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
    out.log(format!(
        "=== FASE 3/3: Editando {total_clips} clip(s) con FFmpeg ==="
    ));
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
    for (index, video) in job.videos.iter().enumerate() {
        let folder = if multiple {
            output_dir.join(stem(video))
        } else {
            output_dir.to_path_buf()
        };
        let has_audio = !job.montage || media::has_audio(video);
        let style = subtitles
            .then(|| media::frame_size(video).map(|size| Style::new(layout, size)))
            .transpose()?;
        for (n, moment) in moments[index].iter().enumerate() {
            check(cancel)?;
            let file = folder.join(format!(
                "{:02}_{}.mp4",
                n + 1,
                fsx::sanitize_file_name(&moment.title)
            ));
            out.progress(
                2,
                made,
                total_clips,
                format!("Editando clip {}/{}", made + 1, total_clips),
            );
            out.log(format!(
                "[{}/{}] {} ({:.1}s - {:.1}s)",
                made + 1,
                total_clips,
                moment.title,
                moment.start,
                moment.end
            ));
            let text = style.and_then(|style| {
                subtitles::ass(
                    &transcripts[index],
                    (moment.start, moment.end),
                    editor::clip_start(moment.start),
                    style,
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
                normalize: job.montage,
                source_has_audio: has_audio,
                subtitles: ass.as_deref(),
            };
            encoder = editor::cut(&request, &encoder, cancel)?;
            // Only a convenience for the editor: the clip is already made.
            let (layout_index, camera) = layout.to_index();
            let start = editor::clip_start(moment.start);
            let end = moment.end + editor::MARGIN;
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
                            subtitles: job.subtitles,
                            segments: recipe::nearby(&transcripts[index], start, end),
                        },
                    )
                });
            if let Err(e) = saved {
                crate::infra::diagnostics::write(&format!(
                    "no se guardó la receta del clip: {e:#}"
                ));
            }
            (out.emit)(Event::Clip(ClipInfo {
                path: file.clone(),
                title: moment.title.clone(),
                source: video
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                secs: moment.end - moment.start,
                note: moment.notes.summary(),
            }));
            total_secs += moment.end - moment.start;
            clips.push(file);
            made += 1;
        }
    }

    let montage = if job.montage && clips.len() > 1 {
        let file = output_dir.join("montaje_final.mp4");
        out.progress(2, made, total_clips, "Uniendo clips en el montaje…");
        out.log(format!(
            "Uniendo {} clips en {}",
            clips.len(),
            file.display()
        ));
        editor::montage(&clips, &file, cancel)?;
        (out.emit)(Event::Clip(ClipInfo {
            path: file.clone(),
            title: "Montaje final".into(),
            source: "Todos los videos".into(),
            secs: total_secs,
            note: String::new(),
        }));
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

fn stem(path: &Path) -> String {
    fsx::sanitize_file_name(
        &path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "video".into()),
    )
}
