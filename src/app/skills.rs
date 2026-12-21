//! "Skills": the guides for the AI. Lists, edits, turns on and downloads them.

use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Result;
use nexora_ui::{Action, Bindings, RepositoryItem, SkillItem, SkillsState, Ui};

use crate::ai::assistant;
use crate::ai::skills::{self, Skill, github};
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::diagnostics;
use crate::infra::home::{self, Settings};

const NEW_BODY: &str =
    "## Qué momentos buscar\n\n- \n\n## Cómo titularlos\n\n- \n\n## Qué evitar\n\n- ";

/// The skills in use, for a clip job or the assistant.
pub fn active(settings: &Settings) -> Vec<Skill> {
    let mut all = skills::list(&home::skills_dir());
    all.retain(|s| settings.skills.contains(&s.id));
    all
}

fn save_settings(settings: &Settings) {
    if let Err(e) = home::save_settings(settings) {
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

fn report(ui: &Ui, result: Result<String>) {
    let (failed, status) = match result {
        Ok(text) => (false, text),
        Err(e) => {
            diagnostics::write(&format!("skills: {e:#}"));
            (true, format!("{e:#}"))
        }
    };
    ui.update(move |st| {
        st.skills.busy = false;
        st.skills.failed = failed;
        st.skills.status = status;
    });
}

/// Runs a GitHub request away from the window's thread.
fn online(
    ui: &Ui,
    status: &'static str,
    work: impl FnOnce(&Ui) -> Result<String> + Send + 'static,
) {
    ui.update(move |st| {
        st.skills.busy = true;
        st.skills.failed = false;
        st.skills.status = status.into();
    });
    let ui = ui.clone();
    thread::spawn(move || {
        let result = work(&ui);
        report(&ui, result);
    });
}

type Found = Arc<Mutex<Vec<github::Remote>>>;

fn open_repository(name: String, found: &Found, ui: &Ui) {
    let found = found.clone();
    online(ui, "Leyendo el repositorio…", move |ui| {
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
    });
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
        if !s.settings.base_skill {
            match skills::install_base(&home::skills_dir()) {
                Ok(()) => {
                    s.settings.base_skill = true;
                    s.settings.skills.push(skills::BASE_ID.into());
                    save_settings(&s.settings);
                }
                Err(e) => diagnostics::write(&format!("no se instaló la skill base: {e:#}")),
            }
        }
    }
    refresh(&session, ui, None);

    let found = Found::default();
    bindings.on(move |action, _, ui| {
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
                    Ok(id) => {
                        refresh(&session, ui, Some(id));
                        report(ui, Ok("Skill creada. Escríbela a la derecha.".into()));
                    }
                    Err(e) => report(ui, Err(e)),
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
                report(ui, result.map(|_| format!("«{}» guardada.", skill.name)));
            }
            Action::DeleteSkill(id) => {
                let result = skills::delete(&dir, id);
                if result.is_ok() {
                    set_active(&session, id, false);
                    assistant::reset(&session);
                }
                refresh(&session, ui, None);
                report(ui, result.map(|()| "Skill eliminada.".into()));
            }
            Action::SetSkillActive(id, on) => {
                set_active(&session, id, *on);
                assistant::reset(&session);
                refresh(&session, ui, None);
                report(
                    ui,
                    Ok(if *on {
                        "Activada: la IA la seguirá en los próximos clips.".into()
                    } else {
                        "Desactivada.".into()
                    }),
                );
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
                    online(ui, "Buscando en GitHub…", move |ui| {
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
                online(ui, "Descargando…", move |ui| {
                    let skill = github::fetch(&remote)?;
                    let id = skills::save(&home::skills_dir(), &skill)?;
                    refresh(&session, ui, Some(id));
                    Ok(format!(
                        "«{}» descargada y apagada. Léela a la derecha antes de activarla.",
                        skill.name
                    ))
                });
            }
            _ => return false,
        }
        true
    });
}
