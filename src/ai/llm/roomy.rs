//! Room for long conversations. Through its OpenAI-like address, the one Strands uses,
//! Ollama always opens a model with 4096 tokens and silently drops the oldest text beyond
//! them. The only way to ask for more is a model of its own with the size written in it: a
//! note of a few bytes that shares the files of the original.

use serde_json::json;

use super::Ollama;

const MARK: &str = "nexora-";
/// What Ollama gives without asking.
const USUAL: u32 = 4096;

fn name(model: &str) -> String {
    format!("{MARK}{}", model.replace([':', '/'], "-"))
}

/// One of these, which the user must not see among the installed ones.
pub fn is_ours(model: &str) -> bool {
    model.starts_with(MARK)
}

impl Ollama {
    /// The one at an address like `http://localhost:11434/v1`.
    pub fn at(url: Option<&str>) -> Self {
        let mut ollama = Self::new();
        if let Some(url) = url {
            let url = url.trim_end_matches('/');
            ollama.base = url.strip_suffix("/v1").unwrap_or(url).to_string();
        }
        ollama
    }

    /// Name of the same model with room for `context` tokens; the model itself if that
    /// is what it already has or Ollama refuses.
    pub fn roomy(&self, model: &str, context: u32) -> String {
        // Without the model at home, Ollama would download it here.
        if context <= USUAL
            || crate::ai::providers::usage::runs_away(model)
            || !self.has_model(model)
        {
            return model.into();
        }
        let name = name(model);
        let made = self
            .quick
            .post(format!("{}/api/create", self.base))
            .send_json(json!({
                "model": name,
                "from": model,
                "parameters": { "num_ctx": context },
                "stream": false,
            }));
        match made {
            Ok(_) => name,
            Err(e) => {
                crate::infra::diagnostics::write(&format!(
                    "Ollama no amplió el contexto de {model}: {e}"
                ));
                model.into()
            }
        }
    }

    /// Frees the model of a conversation from memory, with either name.
    pub fn unload_chat(&self, model: &str) {
        self.unload(&name(model));
        self.unload(model);
    }
}

#[test]
fn the_name_is_valid_and_recognised() {
    let name = name("hf.co/someone/qwen:7b");
    assert_eq!(name, "nexora-hf.co-someone-qwen-7b");
    assert!(is_ours(&name) && !is_ours("qwen2.5:7b"));
    let ollama = Ollama::at(Some("http://otro:11434/v1/"));
    assert_eq!(ollama.base, "http://otro:11434");
}
