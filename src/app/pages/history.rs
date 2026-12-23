//! "Mis clips": the clips of every job, with a picture of each one on screen.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use anyhow::Result;
use nexora_ui::{
    Action, AppState, Bindings, ClipResult, PastClip, Picture, PreviewFrame, Toast, Ui, searchable,
};

use crate::app::pages::kick;
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::{diagnostics, home};
use crate::video::clip::compose::Composition;
use crate::video::clip::editor::Layout;
use crate::video::clip::history::{self, Past};
use crate::video::clip::player;
use crate::video::media;

/// Twice the size it is drawn at, for dense screens.
pub const SCREEN: (u32, u32) = (240, 240);
/// Where the picture is taken: at the beginning there may be a cut.
const MOMENT: f64 = 0.3;

/// Grows with each request: the pictures of an older one are no longer wanted.
static TURN: AtomicU64 = AtomicU64::new(0);

fn view(past: Past, now: u64) -> PastClip {
    PastClip {
        search: searchable(&format!("{} {} {}", past.title, past.source, past.words)),
        when: history::ago(past.made, now),
        here: past.path.is_file(),
        picture: None,
        clip: ClipResult {
            title: past.title,
            source: past.source,
            secs: past.secs.round() as u32,
            score: past.score,
            note: past.note,
            path: past.path,
            answer: None,
        },
    }
}

/// Reads the list again; the pictures already made stay.
pub fn refresh(session: &Shared, ui: &Ui) {
    let mut others = vec![kick::folder(session)];
    others.extend(session.guard().settings.output_dir.clone());
    let ui = ui.clone();
    thread::spawn(move || {
        let list = history::load(&home::history_file(), &home::edits_dir(), &others);
        let clips = match list {
            Ok(list) => list,
            Err(e) => {
                diagnostics::write(&format!("historial: {e:#}"));
                ui.update(move |st| {
                    st.history.loaded = true;
                    st.toast(Toast::failed("No se pudo leer tu historial").text(format!("{e:#}")));
                });
                return;
            }
        };
        let now = history::now();
        let clips: Vec<PastClip> = clips.into_iter().map(|c| view(c, now)).collect();
        ui.update(move |st| {
            let mut old = std::mem::take(&mut st.history.clips);
            st.history.clips = clips;
            for past in &mut st.history.clips {
                let same = old.iter_mut().find(|o| o.clip.path == past.clip.path);
                past.picture = same.and_then(|o| o.picture.take());
            }
            st.history.loaded = true;
            // The search on screen decides which pictures are missing.
            st.history.changed += 1;
        });
    });
}

fn picture(path: &Path, screen: (u32, u32)) -> Result<Option<Picture>> {
    let end = media::duration_secs(path)?;
    let composition = Composition {
        source: path.into(),
        frame: media::frame_size(path)?,
        has_audio: false,
        start: 0.0,
        end,
        layout: Layout::Original,
        quality: Default::default(),
        screen,
        cues: Vec::new(),
        text_size: 1,
        text_position: 0,
        look: Default::default(),
        voice: 1.0,
        music: None,
        picture: None,
    };
    let frame = player::still(&composition, end * MOMENT)?;
    Ok(Picture::new(PreviewFrame {
        width: frame.width,
        height: frame.height,
        bgra: frame.bgra,
    }))
}

/// The picture of one video, for `show` when it is ready. Without it the page works the same.
pub fn show_picture(
    path: PathBuf,
    screen: (u32, u32),
    ui: &Ui,
    show: impl FnOnce(&mut AppState, PathBuf, Picture) + Send + 'static,
) {
    let ui = ui.clone();
    thread::spawn(move || match picture(&path, screen) {
        Ok(Some(picture)) => ui.update(move |st| show(st, path, picture)),
        Ok(None) => {}
        Err(e) => diagnostics::write(&format!("miniatura de {}: {e:#}", path.display())),
    });
}

/// One at a time, so that a long list does not take over the computer.
fn pictures(paths: Vec<PathBuf>, ui: &Ui) {
    let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    let ui = ui.clone();
    thread::spawn(move || {
        for path in paths {
            if TURN.load(Ordering::Relaxed) != turn {
                return;
            }
            match picture(&path, SCREEN) {
                Ok(picture) => ui.update(move |st| {
                    let mut clips = st.history.clips.iter_mut();
                    if let Some(past) = clips.find(|p| p.clip.path == path) {
                        past.picture = picture;
                    }
                }),
                Err(e) => diagnostics::write(&format!("miniatura de {}: {e:#}", path.display())),
            }
        }
    });
}

pub fn bind(bindings: &mut Bindings, session: Shared) {
    bindings.on(move |action, _, ui| {
        match action {
            Action::HistoryShown => refresh(&session, ui),
            Action::HistoryPictures(paths) => pictures(paths.clone(), ui),
            Action::ForgetClip(path) => {
                let result = history::forget(&home::history_file(), path);
                let path = path.clone();
                ui.update(move |st| match result {
                    Ok(()) => st.history.clips.retain(|p| p.clip.path != path),
                    Err(e) => st.toast(
                        Toast::failed("No se pudo quitar de la lista").text(format!("{e:#}")),
                    ),
                });
            }
            _ => return false,
        }
        true
    });
}

#[test]
fn a_clip_that_was_deleted_is_told_apart() {
    let past = Past {
        path: "no/existe.mp4".into(),
        title: "Persecución".into(),
        source: "directo.mp4".into(),
        secs: 21.6,
        score: None,
        note: String::new(),
        words: "Me están dando bala".into(),
        made: 0,
    };
    let seen = view(past, 86_400 * 3);
    assert!(!seen.here && seen.picture.is_none());
    assert_eq!((seen.when.as_str(), seen.clip.secs), ("hace 3 días", 22));
    assert!(seen.matches("PERSECUCION bala") && !seen.matches("cocodrilo"));
}
