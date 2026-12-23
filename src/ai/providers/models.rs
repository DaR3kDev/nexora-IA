//! The models of each provider and what they cost. Prices come from the public list at
//! models.dev, asked for once a day and kept on this computer; local models, from the
//! server that runs them.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use nexora_ui::{ModelItem, Price};
use serde::{Deserialize, Serialize};

use super::ProviderKind;
use crate::ai::Ollama;
use crate::infra::{diagnostics, download, fsx, home};

const URL: &str = "https://models.dev/api.json";
const A_DAY: u64 = 24 * 3600;
/// The transcripts and the skills need room for this many tokens.
const MIN_CONTEXT: f64 = 32_000.0;
/// What a two-hour stream takes, measured on a real one: the transcript with its times,
/// the questions, and the answers. Models that think write much more.
const TOKENS_IN: f64 = 100_000.0;
const TOKENS_OUT: f64 = 5_000.0;
const TOKENS_THINKING: f64 = 25_000.0;
/// Models for something else that also answer text.
const OTHER_USES: [&str; 5] = ["guard", "healthcare", "embed", "ocr", "robotics"];

/// Where llama-server and LM Studio listen.
const LOCAL_SERVERS: [&str; 2] = ["http://127.0.0.1:8080/v1", "http://127.0.0.1:1234/v1"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Model {
    id: String,
    /// USD per million tokens.
    input: f64,
    output: f64,
    thinks: bool,
    tools: bool,
}

impl Model {
    fn stream_cost(&self) -> f64 {
        let out = if self.thinks {
            TOKENS_THINKING
        } else {
            TOKENS_OUT
        };
        (self.input * TOKENS_IN + self.output * out) / 1e6
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Prices {
    saved: u64,
    providers: BTreeMap<String, Vec<Model>>,
}

#[derive(Default)]
struct Known {
    prices: Prices,
    /// Models installed on this computer, by provider.
    local: BTreeMap<ProviderKind, Vec<ModelItem>>,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn with_known<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    f(known.get_or_insert_with(|| Known {
        prices: std::fs::read(file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default(),
        local: BTreeMap::new(),
    }))
}

fn file() -> PathBuf {
    home::dir().join("precios.json")
}

/// Name of the provider at models.dev.
fn listed_as(kind: ProviderKind) -> Option<&'static str> {
    Some(match kind {
        ProviderKind::OllamaCloud => "ollama-cloud",
        ProviderKind::OpenAi => "openai",
        ProviderKind::Anthropic => "anthropic",
        ProviderKind::Gemini => "google",
        ProviderKind::Groq => "groq",
        ProviderKind::OpenRouter => "openrouter",
        ProviderKind::DeepSeek => "deepseek",
        ProviderKind::Mistral => "mistral",
        ProviderKind::Ollama | ProviderKind::LlamaCpp | ProviderKind::Custom => return None,
    })
}

/// "0,15", "2", "0,0125".
fn number(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.replace('.', ",")
}

fn detail(model: &Model) -> String {
    let cost = model.stream_cost();
    let cost = if cost < 0.01 {
        "menos de 0,01".to_string()
    } else {
        format!("unos {}", format!("{cost:.2}").replace('.', ","))
    };
    format!(
        "{cost} USD por un directo de 2 h · por millón de tokens: {} entrada, {} salida",
        number(model.input),
        number(model.output)
    )
}

/// USD for these tokens; `None` when the price is not known.
pub fn cost_of(kind: ProviderKind, model: &str, input: u64, output: u64) -> Option<f64> {
    let Some(name) = listed_as(kind) else {
        let free = kind != ProviderKind::Custom && !crate::ai::providers::usage::runs_away(model);
        return free.then_some(0.0);
    };
    with_known(|known| {
        let models = known.prices.providers.get(name)?;
        let m = models.iter().find(|m| m.id == model)?;
        Some((m.input * input as f64 + m.output * output as f64) / 1e6)
    })
}

/// The models to choose from, the free ones first and then by what a stream costs.
pub fn list(kind: ProviderKind) -> Vec<ModelItem> {
    with_known(|known| match listed_as(kind) {
        None => known.local.get(&kind).cloned().unwrap_or_default(),
        Some(name) => {
            let models = known.prices.providers.get(name);
            let mut models: Vec<&Model> = models.into_iter().flatten().collect();
            models.sort_by(|a, b| {
                let key = |m: &Model| m.stream_cost();
                key(a).total_cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
            });
            let cheapest = models.iter().position(|m| m.stream_cost() > 0.0);
            models
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let free = m.stream_cost() == 0.0;
                    ModelItem {
                        id: m.id.clone(),
                        price: if free { Price::Free } else { Price::Paid },
                        detail: if free {
                            "Sin costo, con límite de uso".into()
                        } else {
                            detail(m)
                        },
                        cheapest: cheapest == Some(i),
                        tools: m.tools,
                    }
                })
                .collect()
        }
    })
}

#[derive(Deserialize)]
struct RawProvider {
    #[serde(default)]
    models: BTreeMap<String, RawModel>,
}

#[derive(Deserialize)]
struct RawModel {
    id: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    tool_call: bool,
    #[serde(default)]
    reasoning: bool,
    #[serde(default)]
    modalities: RawModalities,
    #[serde(default)]
    limit: RawLimit,
    cost: Option<RawCost>,
}

#[derive(Default, Deserialize)]
struct RawModalities {
    #[serde(default)]
    output: Vec<String>,
}

#[derive(Default, Deserialize)]
struct RawLimit {
    #[serde(default)]
    context: f64,
}

#[derive(Deserialize)]
struct RawCost {
    input: f64,
    output: f64,
}

/// Only the providers of the app are read; the rest is skipped without keeping it.
#[derive(Deserialize)]
struct RawList {
    #[serde(rename = "ollama-cloud")]
    ollama_cloud: Option<RawProvider>,
    openai: Option<RawProvider>,
    anthropic: Option<RawProvider>,
    google: Option<RawProvider>,
    groq: Option<RawProvider>,
    openrouter: Option<RawProvider>,
    deepseek: Option<RawProvider>,
    mistral: Option<RawProvider>,
}

fn useful(m: &RawModel) -> bool {
    m.status != "deprecated"
        && m.limit.context >= MIN_CONTEXT
        && m.modalities.output.iter().all(|o| o == "text")
        && !m.id.starts_with('~')
        && OTHER_USES.iter().all(|word| !m.id.contains(word))
}

fn read(reader: impl std::io::Read) -> Result<BTreeMap<String, Vec<Model>>> {
    let raw: RawList = serde_json::from_reader(BufReader::new(reader))?;
    let providers = [
        ("ollama-cloud", raw.ollama_cloud),
        ("openai", raw.openai),
        ("anthropic", raw.anthropic),
        ("google", raw.google),
        ("groq", raw.groq),
        ("openrouter", raw.openrouter),
        ("deepseek", raw.deepseek),
        ("mistral", raw.mistral),
    ];
    Ok(providers
        .into_iter()
        .filter_map(|(name, provider)| {
            let models = provider?
                .models
                .into_values()
                .filter(useful)
                .filter_map(|m| {
                    let cost = m.cost?;
                    // Some routers use -1 for "it depends".
                    (cost.input >= 0.0 && cost.output >= 0.0).then_some(Model {
                        id: m.id,
                        input: cost.input,
                        output: cost.output,
                        thinks: m.reasoning,
                        tools: m.tool_call,
                    })
                })
                .collect();
            Some((name.to_string(), models))
        })
        .collect())
}

/// Asks for the prices if those saved are from another day.
pub fn update_prices() -> Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if with_known(|k| now.saturating_sub(k.prices.saved) < A_DAY) {
        return Ok(());
    }
    let mut answer = download::agent().get(URL).call()?;
    let prices = Prices {
        saved: now,
        providers: read(answer.body_mut().as_reader())?,
    };
    if let Err(e) = fsx::write_json(&file(), &prices) {
        diagnostics::write(&format!("no se guardaron los precios: {e:#}"));
    }
    with_known(|k| k.prices = prices);
    Ok(())
}

/// Looks at what is installed. Returns the address of the llama.cpp server, if one answers.
pub fn update_local() -> Option<&'static str> {
    let ollama = Ollama::new()
        .installed_sizes()
        .unwrap_or_default()
        .into_iter()
        .map(|(id, size)| {
            // They only look installed: they run on Ollama's servers.
            let cloud = crate::ai::providers::usage::runs_away(&id);
            ModelItem {
                price: if cloud { Price::Paid } else { Price::Free },
                detail: if cloud {
                    "Corre en los servidores de Ollama".into()
                } else {
                    let size = format!("{:.1}", size as f64 / 1e9).replace('.', ",");
                    format!("Instalado en tu equipo · {size} GB")
                },
                id,
                cheapest: false,
                tools: true,
            }
        })
        .collect();
    let server = LOCAL_SERVERS
        .iter()
        .find_map(|url| Some((*url, served(url)?)));
    with_known(|k| {
        k.local.insert(ProviderKind::Ollama, ollama);
        let models = server.as_ref().map(|s| s.1.clone()).unwrap_or_default();
        k.local.insert(ProviderKind::LlamaCpp, models);
    });
    server.map(|s| s.0)
}

fn served(url: &str) -> Option<Vec<ModelItem>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    let answer: serde_json::Value = agent
        .get(format!("{url}/models"))
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    Some(
        answer["data"]
            .as_array()?
            .iter()
            .filter_map(|m| m["id"].as_str())
            .map(|id| ModelItem {
                id: id.into(),
                price: Price::Free,
                detail: "Servido en tu equipo".into(),
                cheapest: false,
                tools: true,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_models_that_work_here() {
        let model = |id: &str, extra: &str| {
            format!(
                r#""{id}":{{"id":"{id}","name":"x","tool_call":true,"modalities":{{"input":["text"],"output":["text"]}},"limit":{{"context":131072}},"cost":{{"input":0.15,"output":0.6}}{extra}}}"#
            )
        };
        let text = format!(
            r#"{{"another":{{"id":"another","models":{{"x":5}}}},"groq":{{"name":"Groq","models":{{{},{},{},{}}}}}}}"#,
            model("good", ""),
            model("old", r#","status":"deprecated""#),
            model("prompt-guard", ""),
            r#""voice":{"id":"voice","modalities":{"output":["audio"]}}"#,
        );
        let list = read(text.as_bytes()).unwrap();
        assert_eq!(list.len(), 1);
        let ids: Vec<&str> = list["groq"].iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["good"]);
    }

    #[test]
    fn says_what_a_stream_costs() {
        let mut model = Model {
            id: "x".into(),
            input: 2.0,
            output: 10.0,
            thinks: true,
            tools: true,
        };
        assert_eq!(
            detail(&model),
            "unos 0,45 USD por un directo de 2 h · por millón de tokens: 2 entrada, 10 salida"
        );
        (model.input, model.output, model.thinks) = (0.02, 0.0125, false);
        assert!(detail(&model).starts_with("menos de 0,01 USD"));
        assert!(detail(&model).ends_with("0,02 entrada, 0,0125 salida"));
    }

    /// Uses the network: the default models must exist and have a price.
    #[test]
    #[ignore]
    fn the_default_models_are_listed() {
        let mut answer = download::agent().get(URL).call().unwrap();
        let list = read(answer.body_mut().as_reader()).unwrap();
        for preset in &super::super::PRESETS {
            let Some(name) = listed_as(preset.kind) else {
                continue;
            };
            println!("{name}: {} modelos", list[name].len());
            assert!(
                list[name].iter().any(|m| m.id == preset.default_model),
                "{name}: {}",
                preset.default_model
            );
        }
    }
}
