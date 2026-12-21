//! AI providers: local Llama/Qwen through Ollama or llama.cpp (free, private, no token)
//! and cloud services where the user only pastes a token.
//!
//! Every provider becomes a Strands Agents model: `AnthropicModel` for Claude and
//! `OpenAIModel` for the rest (OpenAI itself, and every OpenAI-compatible API through its
//! base URL: Ollama, llama.cpp, LM Studio, Gemini, Groq, OpenRouter, DeepSeek, Mistral).

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use nexora_ui::{Action, Bindings, ProviderItem, Ui};
use serde::{Deserialize, Serialize};
use strands::Agent;
use strands::Model;
use strands::models::anthropic::AnthropicModel;
use strands::models::openai::{OpenAIApi, OpenAIClientConfig, OpenAIModel};

use crate::ai::Ollama;
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::home::{self, Settings};
use crate::infra::secrets;
use crate::system::profile::Profile;

mod catalog;

pub use catalog::{PRESETS, ProviderKind, preset};

/// What the user changed for a provider (saved in settings.json).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProviderSettings {
    pub model: String,
    pub base_url: String,
}

/// Everything needed to talk to one provider.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub kind: ProviderKind,
    pub model: String,
    pub base_url: Option<String>,
    pub key: Option<String>,
}

impl Resolved {
    pub fn label(&self) -> String {
        let p = preset(self.kind);
        format!("{} · {}", p.name, self.model)
    }
}

pub fn token(kind: ProviderKind) -> Option<String> {
    let p = preset(kind);
    secrets::get(p.id).or_else(|| {
        p.env_var
            .and_then(|v| std::env::var(v).ok())
            .filter(|k| !k.trim().is_empty())
    })
}

pub fn resolve(kind: ProviderKind, settings: &Settings, profile: Option<&Profile>) -> Resolved {
    let p = preset(kind);
    let saved = settings.providers.get(&kind).cloned().unwrap_or_default();
    let model = if !saved.model.trim().is_empty() {
        saved.model.trim().to_string()
    } else if kind == ProviderKind::Ollama {
        settings
            .ollama_model
            .clone()
            .or_else(|| profile.map(|p| p.ollama_model.clone()))
            .unwrap_or_else(|| crate::system::profile::FALLBACK_OLLAMA_MODEL.into())
    } else {
        p.default_model.to_string()
    };
    let base_url = if !saved.base_url.trim().is_empty() {
        Some(saved.base_url.trim().to_string())
    } else {
        p.base_url.map(str::to_string)
    };
    Resolved {
        kind,
        model,
        base_url,
        key: token(kind),
    }
}

pub fn active(settings: &Settings, profile: Option<&Profile>) -> Resolved {
    resolve(settings.active_provider, settings, profile)
}

/// Builds the Strands model for a provider.
pub fn build_model(r: &Resolved) -> Result<Arc<dyn Model>> {
    let p = preset(r.kind);
    if r.model.is_empty() {
        bail!("Falta el nombre del modelo para {}", p.name);
    }
    if p.needs_key && r.key.is_none() && r.kind != ProviderKind::Custom {
        bail!(
            "Falta el token de {}. Pégalo en la pestaña IA y pulsa Guardar.",
            p.name
        );
    }
    if r.kind == ProviderKind::Anthropic {
        let model = AnthropicModel::builder()
            .model_id(r.model.clone())
            .max_tokens(4096)
            .api_key(r.key.clone().unwrap_or_default())
            .build()
            .context("No se pudo preparar Claude")?;
        return Ok(Arc::new(model));
    }
    // Local servers ignore the key, but the client requires one.
    let key = r.key.clone().unwrap_or_else(|| "nexora-local".into());
    let client_config = r
        .base_url
        .clone()
        .map(|url| OpenAIClientConfig::builder().base_url(url).build());
    let model = OpenAIModel::builder()
        .api(if r.kind == ProviderKind::OpenAi {
            OpenAIApi::Responses
        } else {
            OpenAIApi::Chat
        })
        .model_id(r.model.clone())
        .api_key(key)
        .maybe_client_config(client_config)
        .build()
        .with_context(|| format!("No se pudo preparar {}", p.name))?;
    Ok(Arc::new(model))
}

/// A small single-threaded tokio runtime for Strands calls, created only when needed.
pub fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("No se pudo iniciar el motor asíncrono")
}

/// One prompt, one answer, no tools and no memory (used by the clip finder).
pub fn complete(r: &Resolved, prompt: &str) -> Result<String> {
    let model = build_model(r)?;
    let rt = runtime()?;
    let prompt = prompt.to_string();
    rt.block_on(async move {
        let mut agent = Agent::builder().model(model).printer(false).build()?;
        let reply =
            tokio::time::timeout(Duration::from_secs(300), agent.invoke(prompt.as_str())).await;
        let _ = agent.shutdown().await;
        match reply {
            Ok(result) => Ok(result?.to_string()),
            Err(_) => bail!("La IA no respondió en 5 minutos"),
        }
    })
}

/// The AI the clip job should use when it is not the local Ollama.
pub fn remote_for_job(settings: &Settings, profile: Option<&Profile>) -> Option<Resolved> {
    let r = active(settings, profile);
    (r.kind != ProviderKind::Ollama).then_some(r)
}

/// Sends a tiny prompt and returns the reply.
pub fn test(r: &Resolved) -> Result<String> {
    let model = build_model(r)?;
    let rt = runtime()?;
    rt.block_on(async move {
        let mut agent = Agent::builder().model(model).printer(false).build()?;
        let reply = tokio::time::timeout(
            Duration::from_secs(90),
            agent.invoke("Responde solo con la palabra: OK"),
        )
        .await;
        let _ = agent.shutdown().await;
        match reply {
            Ok(result) => Ok(result?.to_string()),
            Err(_) => bail!("La IA no respondió en 90 segundos"),
        }
    })
}

// ------------------------------------------------------------------ UI binding

fn items(settings: &Settings, profile: Option<&Profile>) -> Vec<ProviderItem> {
    PRESETS
        .iter()
        .map(|p| {
            let saved = settings.providers.get(&p.kind).cloned().unwrap_or_default();
            let fallback = resolve(
                p.kind,
                &Settings {
                    providers: Default::default(),
                    ..settings.clone()
                },
                profile,
            );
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
                url_editable: p.local || p.kind == ProviderKind::Custom,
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
    let label = active(&settings, profile.as_ref()).label();
    let auto_help = settings.auto_help;
    ui.update(move |st| {
        st.providers.items = list;
        st.providers.active = active_index;
        st.providers.auto_help = auto_help;
        st.assistant.provider_label = label;
    });
}

fn refresh_ollama_models(ui: &Ui) {
    let ui = ui.clone();
    thread::spawn(move || {
        let models = Ollama::new().installed_models().unwrap_or_default();
        ui.update(move |st| st.providers.ollama_models = models);
    });
}

fn save(session: &Shared) {
    if let Err(e) = home::save_settings(&session.guard().settings) {
        crate::infra::diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
    }
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    refresh(&session, ui);
    refresh_ollama_models(ui);
    bindings.on(move |action, _state, ui| {
        let status = |text: String| ui.update(move |st| st.providers.status = text);
        match action {
            Action::UseProvider(index) => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                session.guard().settings.active_provider = p.kind;
                save(&session);
                status(format!("Ahora se usa: {}", p.name));
                crate::ai::assistant::reset(&session);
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
                    status(format!("Error: {e:#}"));
                    return true;
                }
                {
                    let mut s = session.guard();
                    let entry = s.settings.providers.entry(p.kind).or_default();
                    entry.model = model.trim().to_string();
                    entry.base_url = base_url.trim().to_string();
                }
                save(&session);
                status(format!("{} guardado.", p.name));
                crate::ai::assistant::reset(&session);
                refresh(&session, ui);
            }
            Action::DeleteKey(index) => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                match secrets::delete(p.id) {
                    Ok(()) => status(format!("Token de {} borrado.", p.name)),
                    Err(e) => status(format!("Error: {e:#}")),
                }
                crate::ai::assistant::reset(&session);
                refresh(&session, ui);
            }
            Action::TestProvider(index) => {
                let Some(p) = PRESETS.get(*index) else {
                    return true;
                };
                let resolved = {
                    let s = session.guard();
                    resolve(p.kind, &s.settings, s.profile.as_ref())
                };
                let ui = ui.clone();
                let label = resolved.label();
                ui.update(move |st| {
                    st.providers.busy = true;
                    st.providers.status = format!("Probando {label}…");
                });
                thread::spawn(move || {
                    let message = match test(&resolved) {
                        Ok(reply) => format!(
                            "✔ Conexión correcta con {}. Respuesta: {}",
                            resolved.label(),
                            reply.trim()
                        ),
                        Err(e) => format!("✖ No funcionó: {e:#}"),
                    };
                    ui.update(move |st| {
                        st.providers.busy = false;
                        st.providers.status = message;
                    });
                });
            }
            Action::RefreshOllamaModels => refresh_ollama_models(ui),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_preset() {
        for p in &PRESETS {
            assert_eq!(preset(p.kind).id, p.id);
        }
    }

    #[test]
    fn ollama_uses_profile_model_and_local_url() {
        let settings = Settings::default();
        let r = resolve(ProviderKind::Ollama, &settings, None);
        assert_eq!(r.model, crate::system::profile::FALLBACK_OLLAMA_MODEL);
        assert_eq!(r.base_url.as_deref(), Some("http://127.0.0.1:11434/v1"));
        assert!(preset(r.kind).local);
    }

    #[test]
    fn saved_values_override_presets() {
        let mut settings = Settings::default();
        settings.providers.insert(
            ProviderKind::LlamaCpp,
            ProviderSettings {
                model: "qwen3-4b".into(),
                base_url: "http://127.0.0.1:1234/v1".into(),
            },
        );
        let r = resolve(ProviderKind::LlamaCpp, &settings, None);
        assert_eq!(r.model, "qwen3-4b");
        assert_eq!(r.base_url.as_deref(), Some("http://127.0.0.1:1234/v1"));
    }

    #[test]
    fn settings_round_trip() {
        let mut settings = Settings {
            active_provider: ProviderKind::Groq,
            ..Default::default()
        };
        settings.providers.insert(
            ProviderKind::Groq,
            ProviderSettings {
                model: "x".into(),
                base_url: String::new(),
            },
        );
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("\"activeProvider\":\"groq\""));
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.active_provider, ProviderKind::Groq);
        assert_eq!(back.providers[&ProviderKind::Groq].model, "x");
    }
}
