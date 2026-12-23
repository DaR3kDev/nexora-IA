//! "Skills": the guides for the AI. Lists, edits, turns on and downloads them.

use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, ensure};
use nexora_ui::{Action, Bindings, RepositoryItem, SkillItem, SkillsState, Toast, Ui};

use crate::ai::moments::taste::{self, Example, Verdict};
use crate::ai::providers::{self, ProviderKind};
use crate::ai::skills::{self, Skill, github};
use crate::app::notice;
use crate::app::pages::assistant;
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings::{self, Settings};
use crate::infra::diagnostics;
use crate::infra::home;
use crate::video::clip::recipe;

const NEW_BODY: &str = "## 1. Qué momentos buscar\n\n- \n\n## 2. Dónde empezar\n\n- \n\n\
     ## 3. Dónde terminar\n\n- \n\n## 4. Cómo titularlo\n\n- \n\n## 5. Qué dejar fuera\n\n- ";

/// The skills in use, for a clip job or the assistant.
pub fn active(settings: &Settings) -> Vec<Skill> {
    let mut all = skills::list(&home::skills_dir());
    all.retain(|s| settings.skills.contains(&s.id));
    all
}

fn save_settings(settings: &Settings) {
    if let Err(e) = settings::save(settings) {
        diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
    }
}

/// Reads the skills again; `select` opens one of them.
fn refresh(session: &Shared, ui: &Ui, select: Option<String>) {
    let in_use = session.guard().settings.skills.clone();
    let items: Vec<SkillItem> = skills::list(&home::skills_dir())
        .into_iter()
        .map(|s| SkillItem {
            active: in_use.contains(&s.id),
            id: s.id,
            name: s.name,
            description: s.description,
            body: s.body,
            source: s.source,
        })
        .collect();
    ui.update(move |st| {
        let state = &mut st.skills;
        if select.is_some() {
            state.selected = select;
        }
        let exists = |id: &String| items.iter().any(|s| &s.id == id);
        if !state.selected.as_ref().is_some_and(exists) {
            state.selected = items.first().map(|s| s.id.clone());
        }
        state.items = items;
    });
}

fn trouble(title: &str, e: &anyhow::Error) -> Toast {
    diagnostics::write(&format!("skills: {e:#}"));
    notice::failed(title, e)
}

fn tell(ui: &Ui, toast: Toast) {
    ui.update(move |st| st.toast(toast));
}

/// Runs a request away from the window's thread. What it returns is the next step, shown
/// on the page; `title` is for the notice if it fails.
fn online(
    ui: &Ui,
    status: &'static str,
    title: &'static str,
    work: impl FnOnce(&Ui) -> Result<String> + Send + 'static,
) {
    ui.update(move |st| {
        st.skills.busy = true;
        st.skills.status = status.into();
    });
    let ui = ui.clone();
    thread::spawn(move || {
        let result = work(&ui);
        ui.update(move |st| {
            st.skills.busy = false;
            st.skills.status.clear();
            match result {
                Ok(next) => st.skills.status = next,
                Err(e) => st.toast(trouble(title, &e)),
            }
        });
    });
}

pub fn show_learned(ui: &Ui, all: &[Example]) {
    let learned = taste::count(all);
    ui.update(move |st| st.skills.learned = learned);
}

/// The AI rewrites a skill with what the user thought of the clips. It is only shown:
/// saving it is up to the user.
fn improve(session: &Shared, item: SkillItem, ui: &Ui) {
    let (ai, niche, running) = {
        let s = session.guard();
        (
            s.settings.active_ai(s.profile.as_ref()),
            s.settings.niche.clone(),
            s.running,
        )
    };
    let session = session.clone();
    online(
        ui,
        "La IA está mejorando la skill…",
        "No se pudo mejorar la skill",
        move |ui| {
            let local = ai.kind == ProviderKind::Ollama;
            ensure!(
                !(local && running),
                "La IA local está ocupada creando clips. Espera a que termine"
            );
            let learned = taste::guide(&taste::load(&home::taste_file()), &niche, 4000);
            let answer = providers::complete(
                &ai,
                &skills::improve_prompt(&item.name, &item.body, &niche, learned.as_deref()),
                crate::ai::providers::usage::Area::Texts,
            );
            if local {
                assistant::release_local_model(&session);
            }
            let body = skills::improved(
                &answer
                    .context("La IA no respondió. Revisa la página «IA» con «Probar conexión»")?,
            )?;
            ui.update(move |st| st.skills.proposal = Some((item.id, body)));
            tell(
                ui,
                Toast::done("Propuesta lista").text("Léela y pulsa «Guardar» si te gusta"),
            );
            Ok(String::new())
        },
    );
}

type Found = Arc<Mutex<Vec<github::Remote>>>;

fn open_repository(name: String, found: &Found, ui: &Ui) {
    let found = found.clone();
    online(
        ui,
        "Leyendo el repositorio…",
        "No se pudo leer el repositorio",
        move |ui| {
            let list = github::list(&name)?;
            let names: Vec<String> = list.iter().map(|r| r.name.clone()).collect();
            let count = names.len();
            *found.guard() = list;
            ui.update(move |st: &mut nexora_ui::AppState| {
                let state: &mut SkillsState = &mut st.skills;
                state.repository = Some(name);
                state.remote = names;
            });
            Ok(match count {
                0 => "Ese repositorio no tiene skills (archivos SKILL.md).".into(),
                1 => "1 skill disponible.".into(),
                n => format!("{n} skills disponibles."),
            })
        },
    );
}

/// Turns a skill on or off and tells the assistant.
fn set_active(session: &Shared, id: &str, on: bool) {
    let mut s = session.guard();
    s.settings.skills.retain(|other| other != id);
    if on {
        s.settings.skills.push(id.to_string());
    }
    save_settings(&s.settings);
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    {
        let mut s = session.guard();
        for (id, done) in [
            (skills::BASE_ID, s.settings.base_skill),
            (skills::STREAMS_ID, s.settings.streams_skill),
        ] {
            if done {
                continue;
            }
            match skills::install(&home::skills_dir(), id) {
                Ok(()) => {
                    s.settings.skills.retain(|other| other != id);
                    s.settings.skills.push(id.into());
                    match id {
                        skills::BASE_ID => s.settings.base_skill = true,
                        _ => s.settings.streams_skill = true,
                    }
                    save_settings(&s.settings);
                }
                Err(e) => diagnostics::write(&format!("no se instaló la skill {id}: {e:#}")),
            }
        }
    }
    refresh(&session, ui, None);
    show_learned(ui, &taste::load(&home::taste_file()));

    let found = Found::default();
    bindings.on(move |action, state, ui| {
        let dir = home::skills_dir();
        match action {
            Action::NewSkill => {
                let skill = Skill {
                    name: "Mi skill".into(),
                    description: "Explica en una frase para qué sirve.".into(),
                    body: NEW_BODY.into(),
                    ..Default::default()
                };
                match skills::save(&dir, &skill) {
                    // It opens at the right, ready to be written.
                    Ok(id) => refresh(&session, ui, Some(id)),
                    Err(e) => tell(ui, trouble("No se pudo crear la skill", &e)),
                }
            }
            Action::SaveSkill(item) => {
                // Lines of the file that the page does not show are kept.
                let old = skills::list(&dir).into_iter().find(|s| s.id == item.id);
                let skill = Skill {
                    id: item.id.clone(),
                    name: item.name.trim().to_string(),
                    description: item.description.trim().to_string(),
                    body: item.body.clone(),
                    ..old.unwrap_or_default()
                };
                let result = skills::save(&dir, &skill);
                refresh(&session, ui, None);
                assistant::reset(&session);
                tell(
                    ui,
                    match result {
                        Ok(_) => Toast::done(format!("«{}» guardada", skill.name)),
                        Err(e) => trouble("No se pudo guardar la skill", &e),
                    },
                );
            }
            Action::ImproveSkill(item) => {
                if !state.skills.busy {
                    improve(&session, item.clone(), ui);
                }
            }
            Action::RateClip { clip, answer } => {
                let result = state.studio.results.iter().find(|r| &r.path == clip);
                let example = result.zip(*answer).map(|(r, (liked, reason))| Example {
                    clip: clip.clone(),
                    title: r.title.clone(),
                    text: recipe::spoken(&home::edits_dir(), clip),
                    niche: session.guard().settings.niche.clone(),
                    verdict: Verdict::new(liked, reason),
                });
                match taste::answer(&home::taste_file(), clip, example) {
                    Ok(all) => show_learned(ui, &all),
                    Err(e) => diagnostics::write(&format!("no se guardó la respuesta: {e:#}")),
                }
                let (clip, answer) = (clip.clone(), *answer);
                ui.update(move |st| {
                    if let Some(r) = st.studio.results.iter_mut().find(|r| r.path == clip) {
                        r.answer = answer;
                    }
                });
            }
            Action::ForgetTaste => {
                let _ = std::fs::remove_file(home::taste_file());
                show_learned(ui, &[]);
                ui.update(|st| {
                    st.studio.results.iter_mut().for_each(|r| r.answer = None);
                });
                tell(
                    ui,
                    Toast::done("Olvidado").text("La IA vuelve a guiarse solo por tus skills"),
                );
            }
            Action::DeleteSkill(id) => {
                let result = skills::delete(&dir, id);
                if result.is_ok() {
                    set_active(&session, id, false);
                    assistant::reset(&session);
                }
                refresh(&session, ui, None);
                tell(
                    ui,
                    match result {
                        Ok(()) => Toast::done("Skill eliminada"),
                        Err(e) => trouble("No se pudo eliminar la skill", &e),
                    },
                );
            }
            Action::SetSkillActive(id, on) => {
                set_active(&session, id, *on);
                assistant::reset(&session);
                refresh(&session, ui, None);
            }
            Action::SetNiche(text) => {
                // Saved to disk with the next job or option change.
                session.guard().settings.niche = text.clone();
            }
            Action::SearchSkills(text) => {
                if let Some(name) = github::repository(text) {
                    open_repository(name, &found, ui);
                } else {
                    let text = text.clone();
                    online(ui, "Buscando en GitHub…", "No se pudo buscar en GitHub", move |ui| {
                        let list = github::search(&text)?;
                        let count = list.len();
                        let list: Vec<RepositoryItem> = list
                            .into_iter()
                            .map(|r| RepositoryItem {
                                name: r.name,
                                description: r.description,
                                stars: r.stars,
                            })
                            .collect();
                        ui.update(move |st| {
                            st.skills.repository = None;
                            st.skills.repositories = list;
                        });
                        Ok(match count {
                            0 => "No hay repositorios de skills con esas palabras. Prueba una sola, mejor en inglés.".into(),
                            _ => "Elige un repositorio para ver sus skills.".into(),
                        })
                    });
                }
            }
            Action::OpenSkillRepository(name) => open_repository(name.clone(), &found, ui),
            Action::DownloadSkill(index) => {
                let Some(remote) = found.guard().get(*index).cloned() else {
                    return true;
                };
                let session = session.clone();
                online(ui, "Descargando…", "No se pudo descargar la skill", move |ui| {
                    let skill = github::fetch(&remote)?;
                    let id = skills::save(&home::skills_dir(), &skill)?;
                    refresh(&session, ui, Some(id));
                    tell(
                        ui,
                        Toast::done(format!("«{}» descargada", skill.name))
                            .text("Está apagada: léela antes de activarla"),
                    );
                    Ok(String::new())
                });
            }
            _ => return false,
        }
        true
    });
}
