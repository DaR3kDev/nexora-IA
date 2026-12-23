//! The IA page: which provider is used, its token, model and address.

use std::sync::Arc;
use std::thread;

use nexora_ui::{Action, Bindings, Place, ProviderItem, Toast, Ui};

use super::assistant;
use crate::ai::providers::{PRESETS, ProviderKind, models, resolve, test, token};
use crate::app::notice;
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings::{self, Settings};
use crate::infra::{diagnostics, secrets};
use crate::system::profile::Profile;

pub mod usage;

/// Shown in the list of providers.
fn cost(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Ollama | ProviderKind::LlamaCpp => "Gratis · en tu equipo",
        ProviderKind::Gemini | ProviderKind::Groq => "De pago · con cuota gratis",
        ProviderKind::OpenRouter => "Gratis y de pago",
        ProviderKind::Custom => "Según el servicio",
        _ => "De pago",
    }
}

fn items(settings: &Settings, profile: Option<&Profile>) -> Vec<ProviderItem> {
    PRESETS
        .iter()
        .map(|p| {
            let saved = settings.providers.get(&p.kind).cloned().unwrap_or_default();
            let fallback = resolve(p.kind, None, settings.ollama_model.as_deref(), profile);
            ProviderItem {
                id: p.id.into(),
                name: p.name.into(),
                description: p.description.into(),
                local: p.local,
                needs_key: p.needs_key,
                key_hint: token(p.kind).map(|t| secrets::hint(&t)).unwrap_or_default(),
                model: saved.model,
                model_placeholder: fallback.model,
                base_url: saved.base_url,
                url_editable: p.kind == ProviderKind::Custom,
                cost: cost(p.kind).into(),
                free_quota: matches!(p.kind, ProviderKind::Gemini | ProviderKind::Groq),
                models: Arc::new(models::list(p.kind)),
                key_url: p.key_url.into(),
            }
        })
        .collect()
}

/// Refreshes the IA page and the assistant header from the settings.
pub fn refresh(session: &Shared, ui: &Ui) {
    let (settings, profile) = {
        let s = session.guard();
        (s.settings.clone(), s.profile.clone())
    };
    let list = items(&settings, profile.as_ref());
    let active_index = PRESETS
        .iter()
        .position(|p| p.kind == settings.active_provider)
        .unwrap_or(0);
    let label = settings.active_ai(profile.as_ref()).label();
    let auto_help = settings.auto_help;
    ui.update(move |st| {
        st.providers.items = list;
        st.providers.active = active_index;
        st.providers.auto_help = auto_help;
        st.assistant.provider_label = label;
    });
}

/// Looks for the installed models and, once a day, for the prices.
pub fn refresh_models(session: &Shared, ui: &Ui) {
    let (session, ui) = (session.clone(), ui.clone());
    thread::spawn(move || {
        if let Some(url) = models::update_local() {
            // LM Studio and llama-server use different ports: the one that is open wins.
            let mut s = session.guard();
            let entry = s
                .settings
                .providers
                .entry(ProviderKind::LlamaCpp)
                .or_default();
            if entry.base_url != url {
                entry.base_url = url.into();
                drop(s);
                save(&session);
            }
        }
        refresh(&session, &ui);
        let result = models::update_prices();
        if let Err(e) = &result {
            diagnostics::write(&format!("precios de los modelos: {e:#}"));
        }
        let offline = result.is_err();
        refresh(&session, &ui);
        ui.update(move |st| st.providers.prices_failed = offline);
    });
}

fn save(session: &Shared) {
    if let Err(e) = settings::save(&session.guard().settings) {
        diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
    }
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    refresh(&session, ui);
    refresh_models(&session, ui);
    bindings.on(move |action, state, ui| {
        let tell = |toast: Toast| ui.update(move |st| st.toast(toast));
        match action {
            Action::UseProvider(index) => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                session.guard().settings.active_provider = p.kind;
                save(&session);
                tell(if p.needs_key && token(p.kind).is_none() {
                    Toast::need(format!("Falta el token de {}", p.name))
                        .text("Pégalo en su ficha y pulsa «Guardar»")
                        .go("Abrir IA", Place::Ai)
                } else {
                    Toast::done(format!("Ahora se usa {}", p.name))
                });
                assistant::reset(&session);
                refresh(&session, ui);
            }
            Action::SaveProvider {
                index,
                key,
                model,
                base_url,
            } => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                if let Some(key) = key
                    && let Err(e) = secrets::set(p.id, key)
                {
                    tell(notice::failed("No se pudo guardar el token", &e));
                    return true;
                }
                {
                    let mut s = session.guard();
                    let entry = s.settings.providers.entry(p.kind).or_default();
                    entry.model = model.trim().to_string();
                    entry.base_url = base_url.trim().to_string();
                }
                save(&session);
                let toast = Toast::done(format!("{} guardado", p.name));
                tell(if state.providers.active == *index {
                    toast
                } else {
                    toast.act("Usar esta IA", Action::UseProvider(*index))
                });
                assistant::reset(&session);
                refresh(&session, ui);
            }
            Action::DeleteKey(index) => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                match secrets::delete(p.id) {
                    Ok(()) => tell(Toast::done(format!("Token de {} borrado", p.name))),
                    Err(e) => tell(notice::failed("No se pudo borrar el token", &e)),
                }
                assistant::reset(&session);
                refresh(&session, ui);
            }
            Action::TestProvider(index) => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                let resolved = {
                    let s = session.guard();
                    s.settings.provider(p.kind, s.profile.as_ref())
                };
                let ui = ui.clone();
                let label = resolved.label();
                ui.update(move |st| {
                    st.providers.busy = true;
                    st.providers.status = format!("Probando {label}…");
                });
                thread::spawn(move || {
                    let toast = match test(&resolved) {
                        Ok(_) => Toast::done("Conexión correcta").text(resolved.label()),
                        Err(e) => {
                            diagnostics::write(&format!("probar la IA: {e:#}"));
                            notice::failed("No hubo conexión con la IA", &e)
                        }
                    };
                    ui.update(move |st| {
                        st.providers.busy = false;
                        st.providers.status.clear();
                        st.toast(toast);
                    });
                });
            }
            Action::RefreshModels => refresh_models(&session, ui),
            Action::SetAutoHelp(value) => {
                session.guard().settings.auto_help = *value;
                save(&session);
                refresh(&session, ui);
            }
            Action::OpenUrl(url) => {
                if url.starts_with("https://") {
                    let _ = open::that_detached(url);
                }
            }
            _ => return false,
        }
        true
    });
}
