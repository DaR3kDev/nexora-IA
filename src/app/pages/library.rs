//! The catalog of Ollama inside the IA page: models, versions and download.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::{Result, bail};
use nexora_ui::{Action, Bindings, Download, FamilyItem, LibraryState, Toast, Ui};

use crate::ai::Ollama;
use crate::ai::llm::{library, pull};
use crate::ai::providers::ProviderKind;
use crate::app::notice;
use crate::app::pages::assistant;
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings;
use crate::infra::process::is_cancelled;
use crate::infra::{awake, disk, notify};

fn load(ui: &Ui) {
    let ui = ui.clone();
    ui.update(|st| {
        st.library = LibraryState {
            loading: true,
            pull: st.library.pull.take(),
            ..Default::default()
        }
    });
    thread::spawn(move || {
        let mut list: Vec<FamilyItem> = Vec::new();
        let result = match library::saved() {
            Some(saved) => {
                ui.update(move |st| st.library.families = saved);
                Ok(())
            }
            None => library::all(|mut families| {
                families.retain(|f| list.iter().all(|known| known.name != f.name));
                list.extend(families.iter().cloned());
                ui.update(move |st| st.library.families.extend(families));
                true
            })
            .inspect(|()| library::save(&list)),
        };
        ui.update(move |st| {
            st.library.loading = false;
            match result {
                Ok(()) => st.library.complete = true,
                Err(e) => {
                    st.library.error = format!("No se pudo leer todo el catálogo de Ollama: {e:#}")
                }
            }
        });
    });
}

/// The memory of the computer, waiting a little if it is still being analysed.
fn room(session: &Shared) -> Option<library::Room> {
    for _ in 0..100 {
        if let Some(hardware) = &session.guard().hardware {
            return Some(library::Room::of(hardware));
        }
        thread::sleep(Duration::from_millis(100));
    }
    None
}

fn open(session: &Shared, ui: &Ui, name: String) {
    let (session, ui) = (session.clone(), ui.clone());
    ui.update({
        let name = name.clone();
        move |st| {
            st.library.open = Some(name);
            st.library.versions.clear();
            st.library.error.clear();
        }
    });
    thread::spawn(move || {
        let found = library::versions(&name, room(&session));
        ui.update(move |st| {
            let l = &mut st.library;
            if l.open.as_ref() != Some(&name) {
                return;
            }
            match found {
                Ok(list) => l.versions = list,
                Err(e) => {
                    l.open = None;
                    l.error = format!("{e:#}");
                }
            }
        });
    });
}

fn download(ui: &Ui, id: &str, gigabytes: f64, cancel: &AtomicBool) -> Result<()> {
    let ollama = Ollama::new();
    if !ollama.is_running() {
        bail!("Ollama no está en marcha. Ábrelo, o instálalo en «Equipo y modelos»");
    }
    if ollama.is_local()
        && let Some(dir) = pull::blobs_dir()
    {
        disk::ensure_free(&dir, (gigabytes * 1e9) as u64)?;
    }
    let _awake = awake::keep();
    let last = std::cell::Cell::new(u64::MAX);
    ollama.pull(
        id,
        &|mb, total| {
            // Several times a second at most: the page is drawn again each time.
            if last.replace(mb / 4) != mb / 4 || mb == total {
                ui.update(move |st| {
                    if let Some(pull) = &mut st.library.pull {
                        pull.measure(mb, total);
                    }
                });
            }
        },
        Some(cancel),
    )
}

pub fn bind(bindings: &mut Bindings, session: Shared) {
    let busy = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    bindings.on(move |action, state, ui| {
        match action {
            Action::LibraryLoad => {
                if !state.library.loading && !state.library.complete {
                    load(ui);
                }
            }
            Action::LibraryOpen(name) => {
                if state.library.open.as_ref() == Some(name) {
                    ui.update(|st| st.library.open = None);
                } else {
                    open(&session, ui, name.clone());
                }
            }
            Action::LibraryPull(id, gigabytes) => {
                if busy.swap(true, Ordering::Relaxed) {
                    return true;
                }
                cancel.store(false, Ordering::Relaxed);
                let pull = Download::working(id.clone(), "Preparando la descarga…");
                ui.update(move |st| {
                    st.library.error.clear();
                    st.library.pull = Some(pull);
                });
                let (busy, cancel) = (busy.clone(), cancel.clone());
                let (session, ui) = (session.clone(), ui.clone());
                let (id, gigabytes) = (id.clone(), *gigabytes);
                thread::spawn(move || {
                    let result = download(&ui, &id, gigabytes, &cancel);
                    let toast = match &result {
                        Ok(()) => {
                            {
                                let mut s = session.guard();
                                let entry = s
                                    .settings
                                    .providers
                                    .entry(ProviderKind::Ollama)
                                    .or_default();
                                entry.model = id.clone();
                                if let Err(e) = settings::save(&s.settings) {
                                    crate::infra::diagnostics::write(&format!(
                                        "no se pudieron guardar los ajustes: {e:#}"
                                    ));
                                }
                            }
                            assistant::reset(&session);
                            super::providers::refresh_models(&session, &ui);
                            notify::send("Modelo listo", &format!("{id} ya está en tu equipo."));
                            Toast::done(format!("{id} listo"))
                                .text("Descargado y elegido para usarlo")
                        }
                        Err(e) if is_cancelled(e) => {
                            Toast::info("Descarga cancelada").text("Si la repites, sigue donde iba")
                        }
                        Err(e) => notice::failed("No se pudo descargar el modelo", e),
                    };
                    busy.store(false, Ordering::Relaxed);
                    ui.update(move |st| {
                        st.library.pull = None;
                        st.toast(toast);
                    });
                });
            }
            Action::LibraryCancel => cancel.store(true, Ordering::Relaxed),
            _ => return false,
        }
        true
    });
}
