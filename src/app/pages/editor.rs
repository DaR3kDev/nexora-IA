//! "Editar video": opens a clip (from its original video when possible), keeps the preview
//! in step with the options and writes the finished file.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Result, ensure};
use nexora_ui::{
    Action, Bindings, ClipResult, CueItem, EditorState, LookOf, PreviewFrame, Sample, Toast, Ui,
};

use crate::ai::whisper::Segment;
use crate::app::pages::studio::{self, is_video};
use crate::app::session::{Shared, UiMutexExt};
use crate::app::{fonts, notice};
use crate::infra::fsx::TempDir;
use crate::infra::process::is_cancelled;
use crate::infra::{awake, diagnostics, home};
use crate::video::clip::compose::{Composition, Picture};
use crate::video::clip::editor::{Camera, Layout};
use crate::video::clip::history::{self, Past};
use crate::video::clip::player::{self, Player};
use crate::video::clip::quality::Quality;
use crate::video::clip::recipe::{self, Recipe};
use crate::video::media::{self, encoder::EncoderConfig};
use crate::video::subtitles::look::Look;
use crate::video::subtitles::{self, Cue, Style};

const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "m4a", "aac", "ogg", "opus", "flac", "wma", "aiff",
];

/// What the view does not know about the open video.
#[derive(Clone)]
struct Opened {
    /// File the user opened; the result is saved next to it.
    file: PathBuf,
    source: PathBuf,
    frame: (u32, u32),
    has_audio: bool,
    segments: Vec<Segment>,
    /// The one the lines were made for.
    style: Style,
}

fn layout(e: &EditorState) -> Layout {
    Layout::from_index(e.layout_index, Camera::new(e.camera_index, e.camera_box))
}

fn style(e: &EditorState, frame: (u32, u32)) -> Style {
    Style::new(layout(e), frame).following(e.look.follow)
}

#[derive(Clone)]
struct Editor {
    opened: Arc<Mutex<Option<Opened>>>,
    player: Arc<Player>,
    /// Pixels the preview fills in the window.
    screen: Arc<Mutex<(u32, u32)>>,
    cancel: Arc<AtomicBool>,
    session: Shared,
}

fn lines(segments: &[Segment], style: Style) -> Vec<CueItem> {
    subtitles::cues(segments, style)
        .into_iter()
        .map(|c| CueItem {
            start: c.start,
            end: c.end,
            text: c.text,
            words: c.words,
        })
        .collect()
}

fn composition(opened: &Opened, e: &EditorState, screen: (u32, u32)) -> Composition {
    let cues = if e.subtitles { e.cues.as_slice() } else { &[] };
    Composition {
        source: opened.source.clone(),
        frame: opened.frame,
        has_audio: opened.has_audio,
        start: e.start,
        end: e.end,
        layout: layout(e),
        quality: Quality::from_index(e.quality_index),
        screen,
        cues: cues
            .iter()
            .map(|c| Cue {
                start: c.start,
                end: c.end,
                text: c.text.clone(),
                words: c.words.clone(),
            })
            .collect(),
        text_size: e.text_size,
        text_position: e.text_position,
        look: e.look.clone(),
        voice: e.voice,
        music: e.music.clone().map(|path| (path, e.music_volume)),
        picture: e.picture.clone().map(|path| Picture {
            path,
            place: e.picture_place,
            width: e.picture_width as f64,
        }),
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The whole video, to draw where the camera is. Without it the corners remain.
fn whole(source: &Path, duration: f64, frame: (u32, u32)) -> Option<Sample> {
    let picture = Composition {
        source: source.to_path_buf(),
        frame,
        has_audio: false,
        start: 0.0,
        end: duration,
        layout: Layout::Original,
        quality: Quality::Auto,
        screen: (800, 520),
        cues: Vec::new(),
        text_size: 1,
        text_position: 0,
        look: Default::default(),
        voice: 1.0,
        music: None,
        picture: None,
    };
    let f = player::still(&picture, duration * 0.35)
        .inspect_err(|e| diagnostics::write(&format!("imagen del video entero: {e:#}")))
        .ok()?;
    let (width, height) = (f.width, f.height);
    let picture = nexora_ui::Picture::new(PreviewFrame {
        width,
        height,
        bgra: f.bgra,
    })?;
    Some(Sample {
        picture,
        width,
        height,
    })
}

/// Reads the video (and how the clip was made, if it was made here).
fn read(path: &Path, look: &Look) -> Result<(Opened, EditorState)> {
    let file = std::path::absolute(path)?;
    let made_here = recipe::load(&home::edits_dir(), &file);
    let source = made_here
        .as_ref()
        .map_or_else(|| file.clone(), |r| r.source.clone());
    let duration = media::duration_secs(&source)?;
    let frame = media::frame_size(&source)?;
    let recipe = made_here.unwrap_or_else(|| Recipe {
        title: name(&file),
        source: source.clone(),
        start: 0.0,
        end: duration,
        layout: 0,
        camera: 1,
        camera_box: Default::default(),
        quality: 0,
        subtitles: true,
        look: look.clone(),
        segments: Vec::new(),
    });
    let mut state = EditorState {
        open: true,
        title: recipe.title,
        duration,
        start: recipe.start.clamp(0.0, duration),
        end: recipe.end.clamp(0.0, duration),
        layout_index: recipe.layout,
        camera_index: recipe.camera,
        camera_box: recipe.camera_box.into(),
        whole: whole(&source, duration, frame),
        quality_index: recipe.quality,
        subtitles: recipe.subtitles,
        look: (&recipe.look).into(),
        ..Default::default()
    };
    let style = style(&state, frame);
    state.cues = lines(&recipe.segments, style);
    let opened = Opened {
        has_audio: media::has_audio(&source),
        file,
        source,
        frame,
        segments: recipe.segments,
        style,
    };
    Ok((opened, state))
}

/// Stops what it was doing and says why.
fn fail(ui: &Ui, title: &str, error: &anyhow::Error) {
    let toast = notice::failed(title, error);
    ui.update(move |st| {
        st.editor.loading = false;
        st.editor.exporting = false;
        st.editor.status.clear();
        st.toast(toast);
    });
}

impl Editor {
    fn open(&self, path: PathBuf, ui: &Ui) {
        let look = self.session.guard().settings.look.clone();
        ui.update(|st| {
            st.editor.loading = true;
            st.editor.playing = false;
            st.editor.status = "Abriendo el video…".into();
        });
        let (editor, ui) = (self.clone(), ui.clone());
        thread::spawn(move || match read(&path, &look) {
            Ok((opened, mut state)) => {
                let first = composition(&opened, &state, *editor.screen.guard());
                *editor.opened.guard() = Some(opened);
                ui.update(move |st| {
                    state.cues_version = st.editor.cues_version + 1;
                    st.editor = state;
                });
                editor.player.show(first, 0.0);
            }
            Err(e) => {
                diagnostics::write(&format!("abrir en el editor: {e:#}"));
                fail(&ui, "No se pudo abrir ese video", &e);
            }
        });
    }

    /// Refreshes the preview after a change in the view.
    fn refresh(&self, state: &EditorState, ui: &Ui) {
        let mut guard = self.opened.guard();
        let Some(opened) = guard.as_mut() else { return };
        let style = style(state, opened.frame);
        let mut composition = composition(opened, state, *self.screen.guard());
        if style != opened.style {
            opened.style = style;
            // Lines are shorter in a vertical video and when they follow the voice. Corrected ones are left as they are.
            if !state.cues_edited && !opened.segments.is_empty() {
                let cues = lines(&opened.segments, style);
                if state.subtitles {
                    composition.cues = subtitles::cues(&opened.segments, style);
                }
                ui.update(move |st| {
                    st.editor.cues = cues;
                    st.editor.cues_version += 1;
                });
            }
        }
        if state.playing {
            self.player.play(composition, state.position);
        } else {
            self.player.show(composition, state.position);
        }
    }

    /// Checks an imported file away from the window's thread and then adds it.
    fn import(&self, path: PathBuf, music: bool, ui: &Ui) {
        let (editor, ui) = (self.clone(), ui.clone());
        thread::spawn(move || {
            let valid = if music {
                media::has_audio(&path)
            } else {
                media::frame_size(&path).is_ok()
            };
            ui.clone().update(move |st| {
                if !valid {
                    let title = if music {
                        "Ese archivo no tiene sonido"
                    } else {
                        "Ese archivo no es una imagen"
                    };
                    st.toast(Toast::failed(title).text("Prueba con otro archivo"));
                    return;
                }
                let e = &mut st.editor;
                if music {
                    e.music = Some(path);
                } else {
                    e.picture = Some(path);
                }
                editor.refresh(e, &ui);
            });
        });
    }

    /// Files dropped on the page: a video opens, music and pictures are added to it.
    fn drop_files(&self, paths: &[PathBuf], state: &EditorState, ui: &Ui) {
        for path in paths {
            let extension = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if is_video(path) {
                if !state.exporting {
                    self.open(path.clone(), ui);
                }
            } else if state.open {
                let music = AUDIO_EXTENSIONS.contains(&extension.as_str());
                self.import(path.clone(), music, ui);
            } else {
                ui.update(|st| {
                    st.toast(
                        Toast::need("Primero abre un video")
                            .text("Después agrega la música o la imagen"),
                    )
                });
            }
        }
    }

    fn export(&self, state: &EditorState, ui: &Ui) {
        let Some(opened) = self.opened.guard().clone() else {
            return;
        };
        let Some(encoder) = self.session.guard().encoder.clone() else {
            let toast =
                notice::blocked("Todavía se está analizando el equipo; espera unos segundos");
            ui.update(move |st| st.toast(toast));
            return;
        };
        let composition = composition(&opened, state, *self.screen.guard());
        let title = format!("{} (editado)", state.title);
        let (cancel, ui) = (self.cancel.clone(), ui.clone());
        cancel.store(false, Ordering::Relaxed);
        ui.update(|st| {
            st.editor.exporting = true;
            st.editor.exported = None;
            st.editor.status = "Guardando el video…".into();
        });
        thread::spawn(move || {
            let out = free_name(&opened.file);
            match write_video(&composition, &encoder, &out, &cancel) {
                Ok(()) => {
                    history::add(
                        &home::history_file(),
                        Past {
                            path: out.clone(),
                            title: title.clone(),
                            source: name(&opened.source),
                            secs: composition.length(),
                            score: None,
                            note: String::new(),
                            words: recipe::spoken(&home::edits_dir(), &out),
                            made: history::now(),
                        },
                    );
                    ui.update(move |st| {
                        st.studio.results.push(ClipResult {
                            title,
                            source: name(&opened.source),
                            secs: composition.length().round() as u32,
                            score: None,
                            note: String::new(),
                            path: out.clone(),
                            answer: None,
                        });
                        st.editor.exporting = false;
                        st.editor.status.clear();
                        st.toast(
                            Toast::done("Video guardado")
                                .text(name(&out))
                                .act("Ver", Action::EditorPlayExport),
                        );
                        st.editor.exported = Some(out);
                    })
                }
                Err(e) if is_cancelled(&e) => ui.update(|st| {
                    st.editor.exporting = false;
                    st.editor.status.clear();
                    st.toast(Toast::info("Cancelado: no se guardó nada"));
                }),
                Err(e) => {
                    diagnostics::write(&format!("guardar la edición: {e:#}"));
                    fail(&ui, "No se pudo guardar el video", &e);
                }
            }
        });
    }
}

/// "clip_editado.mp4", "clip_editado_2.mp4"… next to the opened file.
fn free_name(file: &Path) -> PathBuf {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".into());
    let stem = stem.split("_editado").next().unwrap_or_default();
    let mut path = file.with_file_name(format!("{stem}_editado.mp4"));
    let mut n = 2;
    while path.exists() {
        path = file.with_file_name(format!("{stem}_editado_{n}.mp4"));
        n += 1;
    }
    path
}

fn write_video(
    composition: &Composition,
    encoder: &EncoderConfig,
    out: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    ensure!(
        composition.cues.is_empty() || media::can_draw_subtitles(),
        "este FFmpeg no puede dibujar textos (le falta libass). Quita los subtítulos o instala otro FFmpeg"
    );
    let _awake = awake::keep();
    let temp = TempDir::new(&home::temp_dir(), false)?;
    composition
        .export(encoder, out, &temp.path, Some(cancel))
        .inspect_err(|_| {
            // Half a video is of no use.
            let _ = std::fs::remove_file(out);
        })
}

fn new_player(ui: &Ui) -> Player {
    let ui = ui.clone();
    // A busy window gets fewer frames instead of a queue of them in memory.
    let waiting = Arc::new(AtomicBool::new(false));
    let to_view = |f: player::Frame| PreviewFrame {
        width: f.width,
        height: f.height,
        bgra: f.bgra,
    };
    Player::new(move |event| match event {
        player::Event::Still(frame) => {
            let frame = to_view(frame);
            ui.update(move |st| st.editor.frame = Some(frame));
        }
        player::Event::Playing(frame, time) => {
            if waiting.swap(true, Ordering::Relaxed) {
                return;
            }
            let (frame, waiting) = (to_view(frame), waiting.clone());
            ui.update(move |st| {
                waiting.store(false, Ordering::Relaxed);
                // Frames sent just before a pause must not move the position.
                if st.editor.playing {
                    st.editor.position = time.min(st.editor.length());
                    st.editor.frame = Some(frame);
                }
            });
        }
        player::Event::Ended => ui.update(|st| {
            if st.editor.playing {
                st.editor.playing = false;
                st.editor.position = st.editor.length();
            }
        }),
        player::Event::Failed(message) => ui.update(move |st| {
            st.editor.playing = false;
            st.toast(Toast::failed("No se pudo reproducir").text(message));
        }),
    })
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    let editor = Editor {
        opened: Arc::default(),
        player: Arc::new(new_player(ui)),
        // Until the window is drawn and tells its own.
        screen: Arc::new(Mutex::new((1280, 960))),
        cancel: Arc::default(),
        session,
    };
    fonts::load(ui);

    // `NEXORA_EDIT=video.mp4` opens it at start-up (screenshots, support).
    if let Some(path) = std::env::var_os("NEXORA_EDIT") {
        editor.open(path.into(), ui);
    }
    // `NEXORA_CLIPS=video.mp4` puts it in the list of "Crear clips", for the same reasons.
    if let Some(path) = std::env::var_os("NEXORA_CLIPS") {
        studio::add_videos(&editor.session, ui, &[path.into()]);
    }

    bindings.on(move |action, state, ui| {
        match action {
            Action::EditClip(clip) => {
                if !state.editor.exporting {
                    editor.open(clip.clone(), ui);
                }
            }
            Action::EditVideo(path) => editor.open(path.clone(), ui),
            Action::AddFont(path, LookOf::Editor) => {
                let editor = editor.clone();
                fonts::add(path.clone(), ui, move |font, ui| {
                    let ui2 = ui.clone();
                    ui.update(move |st| {
                        st.editor.look.font = font;
                        editor.refresh(&st.editor, &ui2);
                    });
                });
            }
            Action::EditorChanged => editor.refresh(&state.editor, ui),
            Action::EditorScreen(width, height) => {
                *editor.screen.guard() = (*width, *height);
                editor.refresh(&state.editor, ui);
            }
            Action::EditorMusic(path) => editor.import(path.clone(), true, ui),
            Action::EditorPicture(path) => editor.import(path.clone(), false, ui),
            Action::EditorImport(paths) => editor.drop_files(paths, &state.editor, ui),
            Action::EditorExport => editor.export(&state.editor, ui),
            Action::EditorCancelExport => editor.cancel.store(true, Ordering::Relaxed),
            Action::EditorPlayExport => {
                if let Some(path) = &state.editor.exported {
                    let _ = open::that_detached(path);
                }
            }
            Action::EditorRevealExport => {
                if let Some(dir) = state.editor.exported.as_ref().and_then(|p| p.parent()) {
                    let _ = open::that_detached(dir);
                }
            }
            _ => return false,
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edited_clip_never_replaces_another_file() {
        let dir = std::env::temp_dir().join(format!("nexora-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("01_Oso.mp4");
        let first = free_name(&clip);
        assert_eq!(first, dir.join("01_Oso_editado.mp4"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(free_name(&clip), dir.join("01_Oso_editado_2.mp4"));
        // Editing the edited one does not pile up "_editado_editado".
        assert_eq!(free_name(&first), dir.join("01_Oso_editado_2.mp4"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
