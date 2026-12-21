//! "Redes": links the user's accounts, writes the text with the AI and publishes videos.
//! Nothing is published without the user pressing the button.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use anyhow::{Context, Result, ensure};
use nexora_ui::{Action, Bindings, NetworkItem, PostResult, PostState, Ui};

use crate::ai::providers::{self, ProviderKind};
use crate::ai::{assistant, skills as guides};
use crate::app::session::{Shared, UiMutexExt};
use crate::app::skills;
use crate::app::studio::is_video;
use crate::infra::process::is_cancelled;
use crate::infra::{awake, diagnostics, home, notify, secrets};
use crate::social::account::{self, Keys};
use crate::social::caption;
use crate::social::network::{Info, NETWORKS};
use crate::social::post::{self, Post, Progress};
use crate::video::recipe;

/// Room for the skills when writing a post, small enough for a local model.
const GUIDE_CHARS: usize = 3000;

fn item(info: &Info) -> NetworkItem {
    let keys = account::keys(info.network);
    NetworkItem {
        name: info.name,
        note: info.note,
        steps: info.steps,
        id_label: info.id_label,
        secret_label: info.secret_label,
        token_label: info.token_label,
        redirect: info.redirect(),
        secret_hint: if keys.secret.is_empty() {
            String::new()
        } else {
            secrets::hint(&keys.secret)
        },
        app_id: keys.id,
        account: account::get(info.network).map(|a| a.name),
    }
}

fn refresh(ui: &Ui) {
    let items: Vec<NetworkItem> = NETWORKS.iter().map(item).collect();
    ui.update(move |st| {
        let social = &mut st.social;
        social.chosen.resize(items.len(), false);
        for (chosen, item) in social.chosen.iter_mut().zip(&items) {
            *chosen &= item.account.is_some();
        }
        social.items = items;
        social.version += 1;
    });
}

/// Runs something slow away from the window and shows how it ended.
fn work(ui: &Ui, status: String, job: impl FnOnce(&Ui) -> Result<String> + Send + 'static) {
    ui.update(move |st| {
        st.social.busy = true;
        st.social.failed = false;
        st.social.status = status;
    });
    let ui = ui.clone();
    thread::spawn(move || {
        let result = job(&ui);
        ui.update(move |st| {
            let social = &mut st.social;
            social.busy = false;
            social.linking = false;
            social.failed = false;
            social.status = match result {
                Ok(text) => text,
                Err(e) if is_cancelled(&e) => "Cancelado.".into(),
                Err(e) => {
                    diagnostics::write(&format!("redes: {e:#}"));
                    social.failed = true;
                    format!("{e:#}")
                }
            };
        });
    });
}

fn load(path: PathBuf, title: String, ui: &Ui) {
    ui.update(move |st| {
        let social = &mut st.social;
        if social.publishing {
            return;
        }
        social.title = title;
        social.text.clear();
        social.form += 1;
        social.video = Some(path);
        social.results.clear();
        social.status.clear();
    });
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// "03_Un_buen_final_editado" → "Un buen final".
fn readable(path: &Path) -> String {
    let stem = stem(path);
    let stem = stem.strip_suffix("_editado").unwrap_or(&stem);
    stem.trim_start_matches(|c: char| c.is_ascii_digit())
        .replace('_', " ")
        .trim()
        .to_string()
}

/// What is said in a clip made here, also after editing it.
fn transcript(video: &Path) -> String {
    let dir = home::edits_dir();
    let original = stem(video)
        .strip_suffix("_editado")
        .map(|name| video.with_file_name(format!("{name}.mp4")));
    recipe::load(&dir, video)
        .or_else(|| recipe::load(&dir, &original?))
        .map(|r| {
            r.segments
                .iter()
                .filter(|s| s.end > r.start && s.start < r.end)
                .map(|s| s.text.trim())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

fn write(session: &Shared, video: PathBuf, title: String, ui: &Ui) {
    let (ai, guide, running) = {
        let s = session.guard();
        let active = skills::active(&s.settings);
        (
            providers::active(&s.settings, s.profile.as_ref()),
            guides::guide(&active, &s.settings.niche, GUIDE_CHARS),
            s.running,
        )
    };
    let session = session.clone();
    work(ui, "La IA está escribiendo el texto…".into(), move |ui| {
        let local = ai.kind == ProviderKind::Ollama;
        ensure!(
            !(local && running),
            "La IA local está ocupada creando clips. Espera a que termine"
        );
        let prompt = caption::prompt(&title, &transcript(&video), guide.as_deref());
        let answer = providers::complete(&ai, &prompt);
        if local {
            assistant::release_local_model(&session);
        }
        let (title, text) = caption::parse(
            &answer.context("La IA no respondió. Revisa la página «IA» con «Probar conexión»")?,
        )?;
        ui.update(move |st| {
            if !title.is_empty() {
                st.social.title = title;
            }
            st.social.text = text;
            st.social.form += 1;
        });
        Ok("Texto listo. Revísalo antes de publicar.".into())
    });
}

fn publish(post: Post, chosen: Vec<usize>, cancel: Arc<AtomicBool>, ui: &Ui) {
    cancel.store(false, Ordering::Relaxed);
    let results: Vec<PostResult> = chosen
        .iter()
        .map(|&i| PostResult {
            name: NETWORKS[i].name,
            state: PostState::Waiting,
            progress: 0.0,
            text: "En espera".into(),
            url: None,
        })
        .collect();
    ui.update(move |st| {
        st.social.publishing = true;
        st.social.status.clear();
        st.social.results = results;
    });
    let ui = ui.clone();
    thread::spawn(move || {
        let _awake = awake::keep();
        let mut good = 0;
        // One at a time: the upload speed is shared anyway.
        for (row, &index) in chosen.iter().enumerate() {
            let last = Cell::new(-1);
            let report = |share: f32, text: &str| {
                let percent = (share * 100.0) as i32;
                if last.replace(percent) == percent {
                    return;
                }
                let text = text.to_string();
                ui.update(move |st| {
                    if let Some(r) = st.social.results.get_mut(row) {
                        r.state = PostState::Working;
                        r.progress = share;
                        r.text = text;
                    }
                });
            };
            report(0.0, "Conectando…");
            let progress = Progress {
                cancel: &cancel,
                report: &report,
            };
            let result = post::publish(NETWORKS[index].network, &post, &progress);
            good += usize::from(result.is_ok());
            if let Err(e) = &result {
                diagnostics::write(&format!("redes ({}): {e:#}", NETWORKS[index].id));
            }
            ui.update(move |st| {
                if let Some(r) = st.social.results.get_mut(row) {
                    match result {
                        Ok(done) => {
                            r.state = PostState::Done;
                            r.text = done.note;
                            r.url = done.url;
                            // Pressing again must not publish it twice.
                            if let Some(chosen) = st.social.chosen.get_mut(index) {
                                *chosen = false;
                            }
                        }
                        Err(e) => {
                            r.state = PostState::Failed;
                            r.text = if is_cancelled(&e) {
                                "Cancelado: no se publicó.".into()
                            } else {
                                format!("{e:#}")
                            };
                        }
                    }
                }
            });
        }
        let total = chosen.len();
        ui.update(|st| st.social.publishing = false);
        if !cancel.load(Ordering::Relaxed) {
            notify::send(
                "Publicación terminada",
                &format!("Tu video se envió a {good} de {total} redes."),
            );
        }
    });
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    {
        let ui = ui.clone();
        thread::spawn(move || refresh(&ui));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    bindings.on(move |action, state, ui| {
        let social = &state.social;
        match action {
            Action::LinkAccount {
                index,
                id,
                secret,
                token,
            } => {
                let Some(info) = NETWORKS.get(*index).filter(|_| !social.busy) else {
                    return true;
                };
                let saved = account::keys(info.network);
                let keys = Keys {
                    id: id.trim().into(),
                    secret: match secret.trim() {
                        "" => saved.secret,
                        new => new.into(),
                    },
                };
                let token = token.trim().to_string();
                cancel.store(false, Ordering::Relaxed);
                let cancel = cancel.clone();
                let network = info.network;
                let browser = info.token_label.is_empty();
                ui.update(move |st| st.social.linking = browser);
                let status = if browser {
                    "Acepta el permiso en tu navegador y vuelve aquí…".into()
                } else {
                    "Comprobando el token…".into()
                };
                work(ui, status, move |ui| {
                    let result = account::link(network, keys, &token, &cancel, &|url| {
                        open::that_detached(url).context("No se pudo abrir el navegador")
                    });
                    refresh(ui);
                    Ok(format!("Cuenta vinculada: {}", result?.name))
                });
            }
            Action::CancelSocial => cancel.store(true, Ordering::Relaxed),
            Action::UnlinkAccount(index) => {
                let Some(info) = NETWORKS.get(*index).filter(|_| !social.busy) else {
                    return true;
                };
                let (network, name) = (info.network, info.name);
                work(ui, format!("Desvinculando {name}…"), move |ui| {
                    account::unlink(network)?;
                    refresh(ui);
                    Ok(format!("{name} ya no está vinculada."))
                });
            }
            Action::PublishClip(index) => {
                if let Some(clip) = state.studio.results.get(*index) {
                    load(clip.path.clone(), clip.title.clone(), ui);
                }
            }
            Action::PublishVideo(path) => {
                if is_video(path) {
                    load(path.clone(), readable(path), ui);
                } else {
                    ui.update(|st| {
                        st.social.failed = true;
                        st.social.status = "Ese archivo no es un video.".into();
                    });
                }
            }
            Action::WritePost(title) => {
                if let Some(video) = social.video.clone().filter(|_| !social.busy) {
                    write(&session, video, title.clone(), ui);
                }
            }
            Action::Publish { title, text } => {
                let chosen: Vec<usize> = (0..NETWORKS.len())
                    .filter(|&i| {
                        social.chosen.get(i) == Some(&true)
                            && social.items.get(i).is_some_and(|n| n.account.is_some())
                    })
                    .collect();
                if let Some(file) = social.video.clone()
                    && !social.publishing
                    && !social.busy
                    && !chosen.is_empty()
                {
                    let post = Post {
                        file,
                        title: title.clone(),
                        text: text.clone(),
                        privacy: social.privacy,
                        kids: social.kids,
                    };
                    publish(post, chosen, cancel.clone(), ui);
                }
            }
            Action::OpenNetwork { index, console } => {
                if let Some(info) = NETWORKS.get(*index) {
                    if *console {
                        let _ = open::that_detached(info.console_url);
                    } else {
                        // By hand: the site and the folder, side by side.
                        if let Some(dir) = social.video.as_ref().and_then(|v| v.parent()) {
                            let _ = open::that_detached(dir);
                        }
                        let _ = open::that_detached(info.upload_url);
                    }
                }
            }
            Action::OpenPost(row) => {
                if let Some(url) = social.results.get(*row).and_then(|r| r.url.as_ref())
                    && url.starts_with("https://")
                {
                    let _ = open::that_detached(url);
                }
            }
            _ => return false,
        }
        true
    });
}

#[test]
fn file_names_become_titles() {
    let title = |name: &str| readable(Path::new(name));
    assert_eq!(title("03_Un_buen_final_editado.mp4"), "Un buen final");
    assert_eq!(title("directo.mp4"), "directo");
}
