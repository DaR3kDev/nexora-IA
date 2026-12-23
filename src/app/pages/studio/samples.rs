//! How the first video of the list looks in each format, to choose by looking at it. Made
//! with the same filters as the clips.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use nexora_ui::{CameraBox, LAYOUTS, Picture, PreviewFrame, Sample, TextLook, Ui};

use crate::app::session::{Shared, UiMutexExt};
use crate::infra::diagnostics;
use crate::video::clip::compose::Composition;
use crate::video::clip::editor::{Camera, Layout};
use crate::video::clip::player;
use crate::video::media;
use crate::video::subtitles::Cue;

/// Twice the size of the large one, for dense screens.
const SCREEN: (u32, u32) = (800, 520);
/// Past the greetings and before the end.
const MOMENT: f64 = 0.35;

/// What the pictures on screen were made from: video, camera and subtitles, if any.
type Key = (PathBuf, (usize, CameraBox), Option<TextLook>);

/// While a colour is being dragged only the last one matters.
const CALM: Duration = Duration::from_millis(200);

static SHOWN: Mutex<Option<Key>> = Mutex::new(None);
/// Grows with each change: what an older one was doing is no longer wanted.
static TURN: AtomicU64 = AtomicU64::new(0);

fn make((video, camera, look): &Key, turn: u64, ui: &Ui) -> Result<()> {
    let length = media::duration_secs(video)?;
    let at = length * MOMENT;
    let (start, end) = (at, (at + 2.0).min(length));
    let cues = if look.is_some() && media::can_draw_subtitles() {
        vec![Cue {
            // So that the picture falls on a word in the middle.
            start: at - 0.6,
            end,
            text: "Así se verán".into(),
            words: Vec::new(),
        }]
    } else {
        Vec::new()
    };
    let mut composition = Composition {
        source: video.clone(),
        frame: media::frame_size(video)?,
        has_audio: false,
        start,
        end,
        layout: Layout::Original,
        quality: Default::default(),
        screen: SCREEN,
        cues,
        text_size: 1,
        text_position: 0,
        look: look.clone().unwrap_or_default(),
        voice: 1.0,
        music: None,
        picture: None,
    };
    let mut samples = Vec::new();
    for index in 0..LAYOUTS.len() {
        if TURN.load(Ordering::Relaxed) != turn {
            return Ok(());
        }
        composition.layout = Layout::from_index(index, Camera::new(camera.0, camera.1));
        let frame = player::still(&composition, 0.0)?;
        let (width, height) = (frame.width, frame.height);
        samples.extend(
            Picture::new(PreviewFrame {
                width,
                height,
                bgra: frame.bgra,
            })
            .map(|picture| Sample {
                picture,
                width,
                height,
            }),
        );
    }
    ui.update(move |st| {
        if TURN.load(Ordering::Relaxed) == turn {
            st.studio.samples = samples;
        }
    });
    Ok(())
}

/// Makes them again if the first video, the camera or the subtitles changed.
pub fn refresh(session: &Shared, ui: &Ui) {
    let key = {
        let s = session.guard();
        let options = &s.settings;
        s.videos.first().map(|video| {
            let look = options.subtitles.then(|| (&options.look).into());
            let camera = (options.camera_preset, options.camera_box.into());
            (video.clone(), camera, look)
        })
    };
    {
        let mut shown = SHOWN.guard();
        if *shown == key {
            return;
        }
        let same_video = matches!((&*shown, &key), (Some(a), Some(b)) if a.0 == b.0);
        shown.clone_from(&key);
        if !same_video {
            ui.update(|st| st.studio.samples.clear());
        }
    }
    let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    let Some(key) = key else { return };
    let ui = ui.clone();
    thread::spawn(move || {
        thread::sleep(CALM);
        // They only help to choose: without them the names of the formats remain.
        if let Err(e) = make(&key, turn, &ui) {
            diagnostics::write(&format!("muestra de los formatos: {e:#}"));
            let mut shown = SHOWN.guard();
            if shown.as_ref() == Some(&key) {
                *shown = None;
            }
        }
    });
}
