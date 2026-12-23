//! "Crear clips": the video list, edit options and the clip job. The functions are public so
//! the assistant can do the same things the buttons do.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use nexora_ui::{
    Action, AppState, Bindings, CAMERA_DRAWN, ClipResult, DURATION_SECS, LineKind, LookOf, Place,
    TextLook, Toast, Ui, VideoItem, WindowSize,
};

use crate::ai::moments::rating::Keep;
use crate::ai::moments::taste;
use crate::ai::providers::ProviderKind;
use crate::ai::whisper;
use crate::app::pages::assistant;
use crate::app::pages::history;
use crate::app::pages::skills;
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings::{self, Settings};
use crate::app::{fonts, notice};
use crate::infra::home;
use crate::infra::process::is_cancelled;
use crate::infra::{awake, diagnostics, notify, process};
use crate::video::clip::camera;
use crate::video::clip::editor::{Camera, Layout};
use crate::video::clip::quality::Quality;
use crate::video::pipeline::{self, Event, Job, Proposal};

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "mov", "avi", "webm", "flv", "m4v", "ts", "wmv",
];

mod review;
mod samples;

/// Initial view state from saved settings.
pub fn initial_state(settings: &Settings) -> AppState {
    let mut state = AppState {
        // `NEXORA_ONBOARDING=1` shows the guide again (screenshots, support).
        onboarding: !settings.onboarded
            || std::env::var_os("NEXORA_ONBOARDING").is_some_and(|v| v == "1"),
        ..Default::default()
    };
    state.window = settings
        .window
        .map(|(width, height, maximized)| WindowSize {
            width,
            height,
            maximized,
        });
    state.studio.layout_index = settings.layout.min(3);
    state.studio.camera_index = settings.camera_preset.min(4);
    state.studio.camera_box = settings.camera_box.into();
    state.studio.quality_index = settings.quality.min(3);
    state.studio.duration_index = DURATION_SECS
        .iter()
        .position(|d| *d == settings.max_clip_secs)
        .unwrap_or(3);
    state.studio.count_index = settings.clip_count.min(3);
    state.studio.microphone = settings.microphone.min(4);
    state.studio.montage = settings.montage;
    state.studio.ask_first = settings.ask_first;
    state.studio.subtitles = settings.subtitles;
    state.studio.look = (&settings.look).into();
    state.studio.niche = settings.niche.clone();
    state.studio.output_dir = settings.output_dir.clone();
    state
}

fn videos_view(videos: &[PathBuf]) -> Vec<VideoItem> {
    videos.iter().cloned().map(VideoItem::new).collect()
}

fn save(settings: &Settings) {
    if let Err(e) = settings::save(settings) {
        diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
    }
}

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .map(|e| VIDEO_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        .unwrap_or(false)
}

/// Video files of `paths`; a folder adds the videos directly inside it (sorted by name).
fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_video(p))
                .collect();
            inside.sort();
            out.extend(inside);
        } else {
            out.push(path.clone());
        }
    }
    out
}

/// Adds video files and the videos inside folders (others are ignored); returns how
/// many were new.
pub fn add_videos(session: &Shared, ui: &Ui, paths: &[PathBuf]) -> usize {
    let paths = expand(paths);
    let mut s = session.guard();
    let before = s.videos.len();
    for path in &paths {
        if is_video(path) && !s.videos.contains(path) {
            s.videos.push(path.clone());
        }
    }
    let added = s.videos.len() - before;
    let list = videos_view(&s.videos);
    ui.update(move |st| st.studio.videos = list);
    drop(s);
    samples::refresh(session, ui);
    added
}

/// Removes every video unless a job is running.
pub fn clear_videos(session: &Shared, ui: &Ui) -> bool {
    let mut s = session.guard();
    if s.running {
        return false;
    }
    s.videos.clear();
    ui.update(|st| st.studio.videos.clear());
    drop(s);
    samples::refresh(session, ui);
    true
}

/// Edit options changed by the assistant; `None` keeps the current value.
#[derive(Debug, Default)]
pub struct Options {
    pub layout: Option<usize>,
    pub camera: Option<usize>,
    pub quality: Option<usize>,
    pub max_clip_secs: Option<u32>,
    pub clip_count: Option<usize>,
    pub montage: Option<bool>,
    pub subtitles: Option<bool>,
    pub look: Option<TextLook>,
    pub output_dir: Option<PathBuf>,
}

/// Applies options, saves them and refreshes the editor. Returns the applied duration.
pub fn apply_options(session: &Shared, ui: &Ui, o: Options) -> u32 {
    let mut s = session.guard();
    if let Some(v) = o.layout {
        s.settings.layout = v.min(3);
    }
    if let Some(v) = o.camera {
        s.settings.camera_preset = v.min(3);
    }
    if let Some(v) = o.quality {
        s.settings.quality = v.min(3);
    }
    if let Some(v) = o.max_clip_secs {
        // Snap to the durations the editor offers.
        s.settings.max_clip_secs = *DURATION_SECS
            .iter()
            .min_by_key(|d| d.abs_diff(v))
            .unwrap_or(&60);
    }
    if let Some(v) = o.clip_count {
        s.settings.clip_count = v.min(3);
    }
    if let Some(v) = o.montage {
        s.settings.montage = v;
    }
    if let Some(v) = o.subtitles {
        s.settings.subtitles = v;
    }
    if let Some(look) = &o.look {
        s.settings.look = look.into();
    }
    if let Some(dir) = o.output_dir {
        s.settings.output_dir = Some(dir);
    }
    save(&s.settings);
    let view = initial_state(&s.settings).studio;
    ui.update(move |st| {
        st.studio.layout_index = view.layout_index;
        st.studio.camera_index = view.camera_index;
        st.studio.quality_index = view.quality_index;
        st.studio.duration_index = view.duration_index;
        st.studio.count_index = view.count_index;
        st.studio.montage = view.montage;
        st.studio.subtitles = view.subtitles;
        st.studio.look = view.look;
        st.studio.output_dir = view.output_dir;
    });
    let secs = s.settings.max_clip_secs;
    drop(s);
    samples::refresh(session, ui);
    secs
}

/// Looks for the camera in the first video and leaves it marked, to be corrected by hand.
fn find_camera(session: &Shared, ui: &Ui) {
    let Some(video) = session.guard().videos.first().cloned() else {
        return;
    };
    ui.update(|st| st.studio.finding_camera = true);
    let (session, ui) = (session.clone(), ui.clone());
    thread::spawn(move || {
        let found = camera::find(&video);
        if let Ok(Some(place)) = &found {
            let mut s = session.guard();
            s.settings.camera_preset = CAMERA_DRAWN;
            s.settings.camera_box = *place;
            save(&s.settings);
        }
        ui.update(move |st| {
            st.studio.finding_camera = false;
            let toast = match found {
                Ok(Some(place)) => {
                    st.studio.camera_index = CAMERA_DRAWN;
                    st.studio.camera_box = place.into();
                    Toast::done("Cámara encontrada")
                        .text("Si no quedó bien, arrastra sobre la imagen para corregirla")
                }
                Ok(None) => Toast::need("No se encontró la cámara")
                    .text("Elige una esquina o márcala tú con «Marcarla…»"),
                Err(e) => notice::failed("No se pudo buscar la cámara", &e),
            };
            st.toast(toast);
        });
        samples::refresh(&session, &ui);
    });
}

pub fn cancel(session: &Shared, ui: &Ui) {
    session.guard().cancel.store(true, Ordering::Relaxed);
    ui.update(|st| st.studio.status = "Cancelando…".into());
}

pub fn bind(bindings: &mut Bindings, session: Shared) {
    bindings.on(move |action, state, ui| {
        match action {
            Action::AddVideos(paths) => {
                let added = add_videos(&session, ui, paths);
                if !state.studio.running {
                    ui.update(move |st| match added {
                        0 => st.toast(
                            Toast::info("No hay videos nuevos ahí")
                                .text("Valen mp4, mov, mkv o webm que no estén ya en la lista"),
                        ),
                        1 => st.studio.status = "Se agregó 1 video".into(),
                        n => st.studio.status = format!("Se agregaron {n} videos"),
                    });
                }
            }
            Action::RemoveVideo(index) => {
                let mut s = session.guard();
                if !s.running && *index < s.videos.len() {
                    s.videos.remove(*index);
                }
                let list = videos_view(&s.videos);
                ui.update(move |st| st.studio.videos = list);
                drop(s);
                samples::refresh(&session, ui);
            }
            Action::ClearVideos => {
                clear_videos(&session, ui);
            }
            Action::SetOutput(dir) => {
                let mut s = session.guard();
                s.settings.output_dir = dir.clone();
                save(&s.settings);
                let dir = dir.clone();
                ui.update(move |st| st.studio.output_dir = dir);
            }
            Action::OptionsChanged => {
                let mut s = session.guard();
                s.settings.layout = state.studio.layout_index;
                s.settings.camera_preset = state.studio.camera_index;
                s.settings.camera_box = state.studio.camera_box.into();
                s.settings.quality = state.studio.quality_index;
                s.settings.max_clip_secs = DURATION_SECS[state.studio.duration_index.min(3)];
                s.settings.clip_count = state.studio.count_index;
                s.settings.microphone = state.studio.microphone;
                s.settings.montage = state.studio.montage;
                s.settings.ask_first = state.studio.ask_first;
                s.settings.subtitles = state.studio.subtitles;
                s.settings.look = (&state.studio.look).into();
                save(&s.settings);
                drop(s);
                samples::refresh(&session, ui);
            }
            Action::FindCamera => {
                if !state.studio.finding_camera {
                    find_camera(&session, ui);
                }
            }
            Action::AddFont(path, LookOf::Clips) => {
                let session = session.clone();
                let look = state.studio.look.clone();
                fonts::add(path.clone(), ui, move |font, ui| {
                    let look = Some(TextLook { font, ..look });
                    let options = Options {
                        look,
                        ..Default::default()
                    };
                    apply_options(&session, ui, options);
                });
            }
            Action::Start => {
                if let Err(reason) = start(&session, ui) {
                    let toast = notice::blocked(&reason);
                    ui.update(move |st| st.toast(toast));
                }
            }
            Action::ReviewChanged => review::refresh(&state.studio.review),
            Action::ReviewDone => review::finish(&state.studio.review),
            Action::Cancel => cancel(&session, ui),
            Action::OpenOutput => {
                if let Some(dir) = &state.studio.last_output {
                    let _ = open::that_detached(dir);
                }
            }
            Action::OpenClip(clip) => {
                let _ = open::that_detached(clip);
            }
            Action::RevealClip(clip) => {
                if let Some(dir) = clip.parent() {
                    let _ = open::that_detached(dir);
                }
            }
            _ => return false,
        }
        true
    });
}

/// How a background job ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Done,
    Failed,
    Cancelled,
}

/// A job for a video that is not on the user's list.
pub struct Background {
    pub video: PathBuf,
    pub output_dir: PathBuf,
    /// Instead of the one in the options.
    pub camera: Option<Camera>,
    pub done: std::sync::mpsc::Sender<Finish>,
}

/// Starts the clip job, or says why it cannot start.
pub fn start(session: &Shared, ui: &Ui) -> Result<(), String> {
    launch(session, ui, None)
}

pub fn launch(session: &Shared, ui: &Ui, background: Option<Background>) -> Result<(), String> {
    let (job, profile, encoder, cancel, ask_first) = {
        let mut s = session.guard();
        if s.running {
            return Err("Ya hay un trabajo en marcha.".into());
        }
        if s.videos.is_empty() && background.is_none() {
            return Err("No hay videos en la lista. Añade al menos uno.".into());
        }
        let (Some(profile), Some(encoder)) = (s.profile.clone(), s.encoder.clone()) else {
            return Err("Todavía se está analizando el equipo; espera unos segundos.".into());
        };
        // Before the clips of the last time leave the page.
        let ffmpeg = process::find("ffmpeg").is_some() && process::find("ffprobe").is_some();
        let missing: Vec<&str> = [
            ("FFmpeg", ffmpeg),
            ("whisper.cpp", whisper::locate().is_some()),
        ]
        .into_iter()
        .filter_map(|(name, ok)| (!ok).then_some(name))
        .collect();
        if !missing.is_empty() {
            return Err(format!("Falta instalar {}", missing.join(" y ")));
        }
        let ollama_model = s
            .settings
            .providers
            .get(&ProviderKind::Ollama)
            .map(|p| p.model.trim().to_string())
            .filter(|m| !m.is_empty())
            .or_else(|| s.settings.ollama_model.clone());
        let job = Job {
            videos: match &background {
                Some(b) => vec![b.video.clone()],
                None => s.videos.clone(),
            },
            output_dir: match &background {
                Some(b) => Some(b.output_dir.clone()),
                None => s.settings.output_dir.clone(),
            },
            layout: Layout::from_index(
                s.settings.layout,
                background
                    .as_ref()
                    .and_then(|b| b.camera)
                    .unwrap_or_else(|| {
                        Camera::new(s.settings.camera_preset, s.settings.camera_box)
                    }),
            ),
            quality: Quality::from_index(s.settings.quality),
            montage: s.settings.montage,
            subtitles: s.settings.subtitles,
            look: (&s.settings.look).into(),
            skills: skills::active(&s.settings),
            niche: s.settings.niche.clone(),
            taste: taste::load(&home::taste_file()),
            max_clip_secs: s.settings.max_clip_secs as f64,
            keep: Keep::from_index(s.settings.clip_count),
            language: s.settings.language.clone(),
            microphone: s.settings.microphone,
            ollama_model,
            remote_ai: s.settings.remote_ai(Some(&profile)),
            whisper_model: s.settings.whisper_model.clone(),
            keep_temp: false,
        };
        save(&s.settings);
        s.running = true;
        s.job_status = "Iniciando…".into();
        s.job_progress = 0.0;
        s.last_error = None;
        s.cancel.store(false, Ordering::Relaxed);
        // Nobody may be there for a job that began on its own.
        let ask_first = s.settings.ask_first && background.is_none();
        (job, profile, encoder, s.cancel.clone(), ask_first)
    };

    ui.update(|st| {
        st.studio.running = true;
        st.studio.progress = 0.0;
        st.studio.status = "Iniciando…".into();
        st.studio.work.begin();
        st.studio.eta.clear();
        st.studio.results.clear();
        st.studio.pictures.clear();
    });

    let session = session.clone();
    let ui = ui.clone();
    thread::spawn(move || {
        let awake = RefCell::new(Some(awake::keep()));
        let started = Instant::now();
        // What the user takes to choose says nothing about the work left.
        let waited = Cell::new(Duration::ZERO);
        let emit = |event: Event| match event {
            Event::Log(kind, line) => ui.update(move |st| st.studio.work.log(kind, line)),
            Event::Sound {
                video,
                name,
                secs,
                levels,
            } => ui.update(move |st| st.studio.work.sound(video, name, secs, &levels)),
            Event::Heard { start, end, text } => {
                ui.update(move |st| st.studio.work.heard(start, end, text))
            }
            Event::Spotted { video, moments } => {
                ui.update(move |st| st.studio.work.spotted(video, moments))
            }
            Event::Video(video) => ui.update(move |st| st.studio.work.video = video),
            Event::Progress {
                step,
                fraction,
                label,
            } => {
                {
                    let mut s = session.guard();
                    s.job_progress = fraction;
                    s.job_status = label.clone();
                }
                let eta = remaining(started.elapsed().saturating_sub(waited.get()), fraction);
                ui.update(move |st| {
                    st.studio.work.step = step;
                    st.studio.progress = fraction;
                    st.studio.status = label;
                    st.studio.eta = eta;
                })
            }
            Event::Clip(clip) => {
                history::show_picture(clip.path.clone(), history::SCREEN, &ui, |st, path, p| {
                    st.studio.pictures.insert(path, p);
                });
                ui.update(move |st| {
                    st.studio.last_output = clip.path.parent().map(PathBuf::from);
                    let result = ClipResult {
                        title: clip.title,
                        source: clip.source,
                        secs: clip.secs.round().max(0.0) as u32,
                        score: clip.score,
                        note: clip.note,
                        path: clip.path,
                        answer: None,
                    };
                    // The montage goes first: it is the video most people want.
                    if result.title == "Montaje final" {
                        st.studio.results.insert(0, result);
                    } else {
                        // The best ones first; those without a score, as they come.
                        let at = st
                            .studio
                            .results
                            .iter()
                            .position(|r| r.score < result.score)
                            .unwrap_or(st.studio.results.len());
                        st.studio.results.insert(at, result);
                    }
                })
            }
        };
        // Whisper needs the RAM: free the assistant's local model first.
        assistant::release_local_model(&session);
        let choose = |proposal: Proposal| {
            // The computer may sleep while nobody answers.
            awake.take();
            let since = Instant::now();
            notify::send(
                "Elige tus momentos",
                "La IA ya terminó. Abre Nexora, mira los momentos y corta los que quieras.",
            );
            ui.update(|st| {
                st.studio.eta.clear();
                st.toast(Toast::info("Elige qué momentos se cortan").go("Elegir", Place::Clips));
            });
            let chosen = review::ask(&job, proposal, &ui, &cancel);
            waited.set(since.elapsed());
            awake.replace(Some(awake::keep()));
            chosen
        };
        let review: Option<pipeline::Review> = if ask_first { Some(&choose) } else { None };
        let result =
            process::guarded(|| pipeline::run(&job, &profile, &encoder, &emit, review, &cancel));

        let (status, error) = match &result {
            Ok(summary) => (
                format!(
                    "Terminado: {} clip(s) en {}",
                    summary.clips.len(),
                    summary.output_dir.display()
                ),
                None,
            ),
            Err(e) if is_cancelled(e) => ("Cancelado por el usuario".to_string(), None),
            Err(e) => ("Falló".to_string(), Some(format!("{e:#}"))),
        };
        let auto_help = {
            let mut s = session.guard();
            s.running = false;
            s.job_status = status;
            s.last_error = error.clone();
            if let Ok(summary) = &result {
                s.job_progress = 1.0;
                s.last_output = Some(summary.output_dir.clone());
            }
            s.settings.auto_help
        };
        match &result {
            Ok(summary) => notify::send(
                "Tus clips están listos",
                &format!(
                    "{} clip(s) en {}",
                    summary.clips.len(),
                    summary.output_dir.display()
                ),
            ),
            Err(e) if !is_cancelled(e) => notify::send(
                "No se pudieron generar los clips",
                "Abre Nexora para ver qué pasó.",
            ),
            Err(_) => {}
        }
        if let (Some(error), true) = (error, auto_help) {
            assistant::explain_failure(&error);
        }

        if let Some(b) = background {
            let _ = b.done.send(match &result {
                Ok(_) => Finish::Done,
                Err(e) if is_cancelled(e) => Finish::Cancelled,
                Err(_) => Finish::Failed,
            });
        }
        let toast = match &result {
            Ok(summary) => Some(match summary.clips.len() {
                0 => Toast::info("No salió ningún clip")
                    .text("La IA no encontró momentos buenos. Prueba con «Todos» o cambia el tema"),
                1 => Toast::done("1 clip listo").go("Ver clip", Place::Clips),
                n => Toast::done(format!("{n} clips listos")).go("Ver clips", Place::Clips),
            }),
            Err(e) if is_cancelled(e) => Some(Toast::info("Clips cancelados")),
            Err(e) => {
                let toast = notice::failed("No se pudieron sacar los clips", e);
                Some(if auto_help && toast.button.is_none() {
                    toast.go("Ver cómo arreglarlo", Place::Assistant)
                } else {
                    toast
                })
            }
        };
        history::refresh(&session, &ui);
        ui.update(move |st| {
            if let Some(toast) = toast {
                st.toast(toast);
            }
            st.studio.running = false;
            st.studio.eta.clear();
            match result {
                Ok(summary) => {
                    st.studio.work.step = 3;
                    st.studio.progress = 1.0;
                    st.studio.status = match &summary.montage {
                        Some(_) => format!("{} clips y el montaje, listos", summary.clips.len()),
                        None if summary.clips.len() == 1 => "1 clip listo".into(),
                        None => format!("{} clips listos", summary.clips.len()),
                    };
                    st.studio.last_output = Some(summary.output_dir);
                }
                Err(e) if is_cancelled(&e) => {
                    st.studio.status = "Cancelado".into();
                    st.studio.work.log(LineKind::Warning, "Cancelado");
                }
                Err(e) => {
                    diagnostics::write(&format!("error: {e:#}"));
                    st.studio.status = "No se pudieron sacar los clips".into();
                    st.studio.work.failed = true;
                    st.studio.work.log(LineKind::Error, format!("{e:#}"));
                }
            }
        });
    });
    Ok(())
}

/// "Quedan unos 5 min" from the time spent so far; empty until the estimate is useful
/// (the first seconds and percent say nothing about the rest).
fn remaining(elapsed: Duration, fraction: f32) -> String {
    if !(0.05..0.999).contains(&fraction) || elapsed < Duration::from_secs(15) {
        return String::new();
    }
    let left = elapsed.as_secs_f64() * (1.0 - fraction as f64) / fraction as f64;
    let minutes = (left / 60.0).round() as u64;
    match minutes {
        0 => "Queda menos de un minuto".into(),
        1 => "Queda alrededor de 1 min".into(),
        m if m < 90 => format!("Quedan unos {m} min"),
        m => format!("Quedan unas {} h {} min", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_time_is_estimated_from_progress() {
        assert_eq!(remaining(Duration::from_secs(5), 0.5), "");
        assert_eq!(remaining(Duration::from_secs(600), 0.01), "");
        assert_eq!(
            remaining(Duration::from_secs(120), 0.5),
            "Quedan unos 2 min"
        );
        assert_eq!(
            remaining(Duration::from_secs(20), 0.9),
            "Queda menos de un minuto"
        );
        assert_eq!(
            remaining(Duration::from_secs(3600), 0.25),
            "Quedan unas 3 h 0 min"
        );
    }

    #[test]
    fn folders_add_the_videos_inside() {
        let dir = std::env::temp_dir().join(format!("nexora-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b.mp4", "a.MOV", "notas.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let found = expand(std::slice::from_ref(&dir));
        assert_eq!(found, vec![dir.join("a.MOV"), dir.join("b.mp4")]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
