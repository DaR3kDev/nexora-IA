//! "Kick": finds a recorded stream, downloads the stretch the user wants and, if asked,
//! starts the clips. The streamers the user follows are watched by [`watch`].

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, ensure};
use nexora_ui::{Action, Bindings, Download, KickItem, Place, Toast, Ui};

use crate::app::notice;
use crate::app::pages::providers::usage::short;
use crate::app::pages::studio;
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::process::is_cancelled;
use crate::infra::{awake, diagnostics, fsx, notify};
use crate::video::kick::{self, Link, Quality, Recording};

mod profile;
mod watch;

#[derive(Default)]
struct Found {
    recordings: Vec<Recording>,
    qualities: Vec<Quality>,
}

/// Runs a request away from the window. What it returns is the next step, shown on the
/// page; `trouble` is the title if it fails.
fn work(
    ui: &Ui,
    status: &'static str,
    trouble: &'static str,
    job: impl FnOnce(&Ui) -> Result<String> + Send + 'static,
) {
    ui.update(move |st| {
        st.kick.busy = true;
        st.kick.status = status.into();
    });
    let ui = ui.clone();
    thread::spawn(move || {
        let result = job(&ui);
        ui.update(move |st| {
            let k = &mut st.kick;
            k.busy = false;
            k.download = None;
            k.status.clear();
            match result {
                Ok(text) => k.status = text,
                Err(e) if is_cancelled(&e) => st.toast(Toast::info("Descarga cancelada")),
                Err(e) => {
                    diagnostics::write(&format!("kick: {e:#}"));
                    st.toast(notice::failed(trouble, &e));
                }
            }
        });
    });
}

fn select(found: &Mutex<Found>, index: usize, ui: &Ui) -> Result<()> {
    let id = found
        .guard()
        .recordings
        .get(index)
        .map(|r| r.id.clone())
        .context("Ese directo ya no está en la lista")?;
    let qualities = kick::qualities(&id)?;
    let view: Vec<(String, u64)> = qualities
        .iter()
        .map(|q| (q.name.clone(), q.bytes_per_sec))
        .collect();
    // Full HD would weigh about 4 GB an hour; 720p is plenty for vertical clips.
    let quality = view
        .iter()
        .position(|(name, _)| name.starts_with("720"))
        .unwrap_or(0);
    found.guard().qualities = qualities;
    ui.update(move |st| {
        st.kick.selected = Some(index);
        st.kick.qualities = view;
        st.kick.quality = quality;
        st.kick.version += 1;
    });
    Ok(())
}

fn search(text: &str, found: &Arc<Mutex<Found>>, ui: &Ui) {
    let link = kick::link(text);
    let found = found.clone();
    let slug = link.as_ref().map(|l| match l {
        Link::Channel(channel) | Link::Recording { channel, .. } => channel.clone(),
    });
    let open = slug.clone();
    ui.update(move |st| {
        st.kick.items.clear();
        st.kick.selected = None;
        st.kick.open = open;
    });
    if let Some(slug) = slug {
        profile::load_all(vec![slug], ui);
    }
    work(
        ui,
        "Buscando en Kick…",
        "No se encontró el directo",
        move |ui| {
            let link = link.context(
            "Pega el enlace de un directo grabado (kick.com/canal/videos/…) o el nombre del canal",
        )?;
            let (channel, wanted) = match link {
                Link::Channel(channel) => (channel, None),
                Link::Recording { channel, id } => (channel, Some(id)),
            };
            let mut list = kick::recordings(&channel)?;
            if let Some(id) = &wanted {
                // An old one is not on the channel's list, but its link still works.
                list.retain(|r| &r.id == id);
                if list.is_empty() {
                    list.push(Recording {
                        id: id.clone(),
                        title: format!("Directo de {channel}"),
                        channel,
                        ..Default::default()
                    });
                }
            }
            let status = match list.len() {
                0 => "Este canal no tiene directos grabados".into(),
                1 => "1 directo grabado".into(),
                n => format!("{n} directos grabados"),
            };
            let items: Vec<KickItem> = list
                .iter()
                .map(|r| KickItem {
                    title: r.title.clone(),
                    date: r.local_day().map(short).unwrap_or_default(),
                    secs: r.secs,
                    category: r.category.clone(),
                    views: r.views,
                })
                .collect();
            found.guard().recordings = list;
            ui.update(move |st| st.kick.items = items);
            if wanted.is_some() {
                select(&found, 0, ui)?;
            }
            Ok(status)
        },
    );
}

/// About how much a stretch of a stream weighs; 0 if its length is not known.
fn megabytes(quality: &Quality, recording: &Recording, from: f64, to: f64) -> f64 {
    let secs = (to.min(recording.secs) - from).max(0.0);
    quality.bytes_per_sec as f64 * secs / 1e6
}

/// `<output or Videos>/Directos de Kick`.
pub fn folder(session: &Shared) -> PathBuf {
    session
        .guard()
        .settings
        .output_dir
        .clone()
        .or_else(|| {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
            Some(PathBuf::from(home).join(if cfg!(target_os = "macos") {
                "Movies"
            } else {
                "Videos"
            }))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join("Directos de Kick")
}

/// `<channel>_<title>_<day>`.
fn name(recording: &Recording) -> String {
    // Titles are full of emoji, which make a poor file name.
    let title: String = recording
        .title
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let name = fsx::sanitize_file_name(&format!("{}_{title}", recording.channel));
    format!("{name}_{}", recording.date())
}

/// A new file for the stretch that starts at `from`.
fn target(session: &Shared, recording: &Recording, from: f64) -> PathBuf {
    let folder = folder(session);
    let name = format!("{}_min{}", name(recording), (from / 60.0) as u32);
    (1..)
        .map(|n| match n {
            1 => folder.join(format!("{name}.mp4")),
            n => folder.join(format!("{name}_{n}.mp4")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| folder.join("directo.mp4"))
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    watch::bind(bindings, session.clone(), ui);
    let found = Arc::new(Mutex::new(Found::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    bindings.on(move |action, state, ui| {
        let k = &state.kick;
        match action {
            Action::KickShown => {
                let mut slugs: Vec<_> = k.streamers.iter().map(|s| s.channel.clone()).collect();
                slugs.extend(k.open.clone());
                profile::load_all(slugs, ui);
            }
            Action::KickSearch(text) => {
                if !k.busy {
                    search(text, &found, ui);
                }
            }
            Action::KickSelect(index) => {
                if !k.busy {
                    let (found, index) = (found.clone(), *index);
                    let before = k.status.clone();
                    work(
                        ui,
                        "Leyendo el directo…",
                        "No se pudo leer el directo",
                        move |ui| {
                            select(&found, index, ui)?;
                            Ok(before)
                        },
                    );
                }
            }
            Action::KickCancel => cancel.store(true, Ordering::Relaxed),
            Action::KickDownload { from, to, clips } => {
                let chosen = {
                    let f = found.guard();
                    k.selected
                        .and_then(|i| f.recordings.get(i).cloned())
                        .zip(f.qualities.get(k.quality).cloned())
                };
                let Some((recording, quality)) = chosen.filter(|_| !k.busy) else {
                    return true;
                };
                cancel.store(false, Ordering::Relaxed);
                let (session, cancel) = (session.clone(), cancel.clone());
                let (from, to, clips) = (from.clone(), to.clone(), *clips);
                let download =
                    Download::working(recording.title.clone(), "Preparando la descarga…");
                ui.update(move |st| st.kick.download = Some(download));
                work(ui, "", "No se pudo descargar el directo", move |ui| {
                    let time = |text: &str, empty: f64| {
                        if text.trim().is_empty() {
                            return Ok(empty);
                        }
                        kick::seconds(text).context("Escribe el tiempo así: 1:30:00")
                    };
                    let (from, to) = (time(&from, 0.0)?, time(&to, f64::MAX)?);
                    ensure!(to > from, "El final tiene que ir después del comienzo");
                    let target = target(&session, &recording, from);
                    let size = megabytes(&quality, &recording, from, to);
                    let last = std::cell::Cell::new(-1);
                    let progress = |share: f32| {
                        if last.replace((share * 1000.0) as i32) != (share * 1000.0) as i32 {
                            ui.update(move |st| {
                                if let Some(d) = &mut st.kick.download {
                                    d.measure_share(share, size);
                                }
                            });
                        }
                    };
                    let _awake = awake::keep();
                    kick::save(&quality, from, to, &target, &progress, &cancel)?;
                    studio::add_videos(&session, ui, std::slice::from_ref(&target));
                    if clips {
                        let toast = match studio::start(&session, ui) {
                            Ok(()) => Toast::done("Directo descargado")
                                .text("Ya se están sacando los clips")
                                .go("Ver cómo va", Place::Clips),
                            Err(why) => notice::blocked(&why)
                                .text("El directo ya está descargado y en la lista de videos"),
                        };
                        ui.update(move |st| st.toast(toast));
                        return Ok(String::new());
                    }
                    notify::send("Directo descargado", "Ya está en la lista de videos.");
                    let toast = Toast::done("Directo descargado")
                        .text(target.display().to_string())
                        .go("Ir a Crear clips", Place::Clips);
                    ui.update(move |st| st.toast(toast));
                    Ok(String::new())
                });
            }
            _ => return false,
        }
        true
    });
}
