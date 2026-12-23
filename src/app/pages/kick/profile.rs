//! How each channel looks, for the page: asked for when it is shown, not before.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use nexora_ui::{KickChannel, Picture, PreviewFrame, Ui};

use crate::app::session::UiMutexExt;
use crate::infra::diagnostics;
use crate::video::kick::channel::{self, Channel};

/// Going in and out of the page does not ask Kick each time.
const FRESH: Duration = Duration::from_secs(60);
/// Twice the size they are drawn at, for dense screens.
const PHOTO: (u32, u32) = (128, 128);
const BANNER: (u32, u32) = (448, 112);

/// By address: the same picture is not downloaded nor kept twice.
static PICTURES: Mutex<BTreeMap<String, Picture>> = Mutex::new(BTreeMap::new());
static ASKED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

fn picture(url: Option<&String>, (width, height): (u32, u32)) -> Option<Picture> {
    let url = url?;
    if let Some(known) = PICTURES.guard().get(url) {
        return Some(known.clone());
    }
    let image = channel::picture(url, width, height)
        .inspect_err(|e| diagnostics::write(&format!("kick, imagen: {e:#}")))
        .ok()?;
    let mut bgra = image.into_raw();
    let (pixels, _) = bgra.as_chunks_mut::<4>();
    pixels.iter_mut().for_each(|p| p.swap(0, 2));
    let picture = Picture::new(PreviewFrame {
        width,
        height,
        bgra,
    })?;
    PICTURES.guard().insert(url.clone(), picture.clone());
    Some(picture)
}

fn send(ui: &Ui, slug: &str, c: &Channel, photo: Option<Picture>, banner: Option<Picture>) {
    let view = KickChannel {
        name: c.name.clone(),
        verified: c.verified,
        followers: c.followers,
        category: c.category.clone(),
        live: c.live,
        photo,
        banner,
    };
    let slug = slug.to_string();
    ui.update(move |st| {
        st.kick.channels.insert(slug, view);
    });
}

/// Shows a channel; first the texts, then the pictures. The page works without them, so a
/// failure is only logged.
pub fn load(slug: &str, ui: &Ui) {
    {
        let mut asked = ASKED.guard();
        if asked.get(slug).is_some_and(|t| t.elapsed() < FRESH) {
            return;
        }
        asked.insert(slug.to_string(), Instant::now());
    }
    let c = match channel::channel(slug) {
        Ok(c) => c,
        Err(e) => {
            ASKED.guard().remove(slug);
            diagnostics::write(&format!("kick, canal: {e:#}"));
            return;
        }
    };
    let known = |url: &Option<String>| PICTURES.guard().get(url.as_ref()?).cloned();
    send(ui, slug, &c, known(&c.photo), known(&c.banner));
    let (photo, banner) = thread::scope(|s| {
        let photo = s.spawn(|| picture(c.photo.as_ref(), PHOTO));
        let banner = picture(c.banner.as_ref(), BANNER);
        (photo.join().ok().flatten(), banner)
    });
    send(ui, slug, &c, photo, banner);
}

/// The same for several, one after another and away from the window.
pub fn load_all(slugs: Vec<String>, ui: &Ui) {
    let ui = ui.clone();
    thread::spawn(move || slugs.iter().for_each(|slug| load(slug, &ui)));
}
