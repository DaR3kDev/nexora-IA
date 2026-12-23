//! AI providers: local Llama/Qwen through Ollama or llama.cpp (free, private, no token)
//! and cloud services where the user only pastes a token.
//!
//! Every provider becomes a Strands Agents model: `AnthropicModel` for Claude and
//! `OpenAIModel` for the rest (OpenAI itself, and every OpenAI-compatible API through its
//! base URL: Ollama, llama.cpp, LM Studio, Gemini, Groq, OpenRouter, DeepSeek, Mistral).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use strands::Agent;
use strands::Model;
use strands::models::anthropic::AnthropicModel;
use strands::models::openai::{OpenAIApi, OpenAIClientConfig, OpenAIModel};

use self::usage::{Area, Tokens};
use crate::infra::process::{Cancelled, check};
use crate::infra::secrets;
use crate::system::profile::Profile;

mod catalog;
pub mod models;
pub mod usage;

pub use catalog::{PRESETS, ProviderKind, preset};
pub use models::cost_of;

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
    /// Tokens the local Ollama must have room for; 0 is what it gives.
    pub context: u32,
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

/// `saved` is what the user changed; `ollama_model`, the one chosen for Ollama.
pub fn resolve(
    kind: ProviderKind,
    saved: Option<&ProviderSettings>,
    ollama_model: Option<&str>,
    profile: Option<&Profile>,
) -> Resolved {
    let p = preset(kind);
    let saved = saved.cloned().unwrap_or_default();
    let model = if !saved.model.trim().is_empty() {
        saved.model.trim().to_string()
    } else if kind == ProviderKind::Ollama {
        ollama_model
            .map(str::to_string)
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
        context: match kind {
            ProviderKind::Ollama => profile.map_or(0, |p| p.chat_ctx),
            _ => 0,
        },
    }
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
        .model_id(match r.kind {
            ProviderKind::Ollama => {
                crate::ai::Ollama::at(r.base_url.as_deref()).roomy(&r.model, r.context)
            }
            _ => r.model.clone(),
        })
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

/// Everything an agent has used since it was built.
pub fn used(agent: &Agent) -> Tokens {
    let metrics = agent.metrics();
    Tokens {
        calls: metrics.cycle_count,
        input: metrics.accumulated_usage.total_prompt_tokens(),
        output: metrics.accumulated_usage.output_tokens,
    }
}

/// A server on this computer is either open or not: waiting and calling again would only
/// delay the news. `None` keeps the usual attempts, for a network that comes and goes.
pub fn attempts(r: &Resolved) -> Option<Vec<strands::RetryStrategy>> {
    preset(r.kind).local.then(Vec::new)
}

/// Ends when the user cancels.
async fn cancelled(cancel: Option<&AtomicBool>) {
    while check(cancel).is_ok() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// One prompt, one answer, no tools and no memory.
pub fn complete(r: &Resolved, prompt: &str, area: Area) -> Result<String> {
    complete_unless(r, prompt, area, None)
}

/// The same for the clip finder, which the user can cancel meanwhile.
pub fn complete_unless(
    r: &Resolved,
    prompt: &str,
    area: Area,
    cancel: Option<&AtomicBool>,
) -> Result<String> {
    let model = build_model(r)?;
    let rt = runtime()?;
    let prompt = prompt.to_string();
    rt.block_on(async move {
        let mut agent = Agent::builder()
            .model(model)
            .printer(false)
            .maybe_retry_strategy(attempts(r))
            .build()?;
        let reply = tokio::select! {
            reply = tokio::time::timeout(
                Duration::from_secs(300),
                agent.invoke(prompt.as_str()),
            ) => Some(reply),
            () = cancelled(cancel) => None,
        };
        usage::record(r.kind, &r.model, area, used(&agent));
        let _ = agent.shutdown().await;
        match reply {
            Some(Ok(result)) => Ok(result?.to_string()),
            Some(Err(_)) => bail!("La IA no respondió en 5 minutos"),
            None => bail!(Cancelled),
        }
    })
}

/// Sends a tiny prompt and returns the reply.
pub fn test(r: &Resolved) -> Result<String> {
    let model = build_model(r)?;
    let rt = runtime()?;
    rt.block_on(async move {
        let mut agent = Agent::builder()
            .model(model)
            .printer(false)
            .retry_strategy(Vec::new())
            .build()?;
        let reply = tokio::time::timeout(
            Duration::from_secs(90),
            agent.invoke("Responde solo con la palabra: OK"),
        )
        .await;
        usage::record(r.kind, &r.model, Area::Texts, used(&agent));
        let _ = agent.shutdown().await;
        match reply {
            Ok(Ok(result)) => Ok(result.to_string()),
            Ok(Err(e)) => {
                let error = anyhow::Error::from(e);
                Err(match r.kind {
                    ProviderKind::Ollama => {
                        error.context("Ollama no responde. Ábrelo y prueba otra vez")
                    }
                    kind if preset(kind).local => {
                        error.context("El servidor no responde. Ábrelo y prueba otra vez")
                    }
                    _ => error,
                })
            }
            Err(_) => bail!("La IA no respondió en 90 segundos"),
        }
    })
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
        let r = resolve(ProviderKind::Ollama, None, None, None);
        assert_eq!(r.model, crate::system::profile::FALLBACK_OLLAMA_MODEL);
        assert_eq!(r.base_url.as_deref(), Some("http://127.0.0.1:11434/v1"));
        assert!(preset(r.kind).local);
    }

    #[test]
    fn saved_values_override_presets() {
        let saved = ProviderSettings {
            model: "qwen3-4b".into(),
            base_url: "http://127.0.0.1:1234/v1".into(),
        };
        let r = resolve(ProviderKind::LlamaCpp, Some(&saved), None, None);
        assert_eq!(r.model, "qwen3-4b");
        assert_eq!(r.base_url.as_deref(), Some("http://127.0.0.1:1234/v1"));
    }

    #[test]
    fn a_closed_local_server_is_told_soon() {
        // A port that was free a moment ago: nobody answers there.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let mut r = resolve(ProviderKind::LlamaCpp, None, None, None);
        r.base_url = Some(format!("http://127.0.0.1:{port}/v1"));
        let started = std::time::Instant::now();
        let error = test(&r).unwrap_err();
        assert!(format!("{error:#}").starts_with("El servidor no responde"));
        assert!(started.elapsed() < Duration::from_secs(20));
        println!("tardó {:?}: {error:#}", started.elapsed());
    }
}
