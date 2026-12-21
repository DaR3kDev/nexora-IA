//! The AIs the user can choose: local ones (no token) and cloud services (token only).

use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[default]
    Ollama,
    OllamaCloud,
    LlamaCpp,
    OpenAi,
    Anthropic,
    Gemini,
    Groq,
    OpenRouter,
    DeepSeek,
    Mistral,
    Custom,
}

/// Fixed facts about a provider.
pub struct Preset {
    pub kind: ProviderKind,
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub local: bool,
    pub needs_key: bool,
    /// `None` = the provider's own default (OpenAI, Anthropic).
    pub base_url: Option<&'static str>,
    /// Empty = the hardware profile's Ollama model.
    pub default_model: &'static str,
    pub key_url: &'static str,
    /// Environment variable read when no token is saved.
    pub env_var: Option<&'static str>,
}

pub const PRESETS: [Preset; 11] = [
    Preset {
        kind: ProviderKind::Ollama,
        id: "ollama",
        name: "Llama local (Ollama)",
        description: "Llama, Qwen, Mistral o Gemma en tu propio equipo. Gratis, privado y sin token: solo instala Ollama. \
                      Es la opción por defecto y la que menos RAM usa con el perfil automático.",
        local: true,
        needs_key: false,
        base_url: Some("http://127.0.0.1:11434/v1"),
        default_model: "",
        key_url: "https://ollama.com/download",
        env_var: None,
    },
    Preset {
        kind: ProviderKind::OllamaCloud,
        id: "ollama_cloud",
        name: "Ollama Cloud",
        description: "Modelos grandes de Ollama (gpt-oss, Qwen, DeepSeek, GLM, Kimi…) que corren en los servidores de Ollama, \
                      no en tu equipo: no gastan tu RAM. Solo pega tu API key de ollama.com. El nombre del modelo es el \
                      de ollama.com/search?c=cloud, p. ej. gpt-oss:120b.",
        local: false,
        needs_key: true,
        base_url: Some("https://ollama.com/v1"),
        default_model: "gpt-oss:120b",
        key_url: "https://ollama.com/settings/keys",
        env_var: Some("OLLAMA_API_KEY"),
    },
    Preset {
        kind: ProviderKind::LlamaCpp,
        id: "llamacpp",
        name: "llama.cpp / LM Studio",
        description: "Cualquier modelo GGUF servido en tu equipo con llama-server o LM Studio (API compatible con OpenAI). \
                      LM Studio usa el puerto 1234; llama-server, el 8080.",
        local: true,
        needs_key: false,
        base_url: Some("http://127.0.0.1:8080/v1"),
        default_model: "default",
        key_url: "",
        env_var: None,
    },
    Preset {
        kind: ProviderKind::OpenAi,
        id: "openai",
        name: "OpenAI (ChatGPT)",
        description: "Modelos GPT de OpenAI. Necesita un token de pago de platform.openai.com.",
        local: false,
        needs_key: true,
        base_url: None,
        default_model: "gpt-5.4-mini",
        key_url: "https://platform.openai.com/api-keys",
        env_var: Some("OPENAI_API_KEY"),
    },
    Preset {
        kind: ProviderKind::Anthropic,
        id: "anthropic",
        name: "Anthropic (Claude)",
        description: "Modelos Claude de Anthropic. Necesita un token de console.anthropic.com.",
        local: false,
        needs_key: true,
        base_url: None,
        default_model: "claude-sonnet-5-5",
        key_url: "https://console.anthropic.com/settings/keys",
        env_var: Some("ANTHROPIC_API_KEY"),
    },
    Preset {
        kind: ProviderKind::Gemini,
        id: "gemini",
        name: "Google Gemini",
        description: "Modelos Gemini de Google. Tiene un nivel gratuito; el token se crea en Google AI Studio.",
        local: false,
        needs_key: true,
        base_url: Some("https://generativelanguage.googleapis.com/v1beta/openai/"),
        default_model: "gemini-2.5-flash",
        key_url: "https://aistudio.google.com/apikey",
        env_var: Some("GEMINI_API_KEY"),
    },
    Preset {
        kind: ProviderKind::Groq,
        id: "groq",
        name: "Groq (Llama en la nube)",
        description: "Llama y otros modelos abiertos, muy rápidos, con nivel gratuito.",
        local: false,
        needs_key: true,
        base_url: Some("https://api.groq.com/openai/v1"),
        default_model: "llama-3.3-70b-versatile",
        key_url: "https://console.groq.com/keys",
        env_var: Some("GROQ_API_KEY"),
    },
    Preset {
        kind: ProviderKind::OpenRouter,
        id: "openrouter",
        name: "OpenRouter",
        description: "Un solo token para cientos de modelos (Llama, Claude, GPT, Gemini, DeepSeek…).",
        local: false,
        needs_key: true,
        base_url: Some("https://openrouter.ai/api/v1"),
        default_model: "meta-llama/llama-3.3-70b-instruct",
        key_url: "https://openrouter.ai/keys",
        env_var: Some("OPENROUTER_API_KEY"),
    },
    Preset {
        kind: ProviderKind::DeepSeek,
        id: "deepseek",
        name: "DeepSeek",
        description: "Modelos DeepSeek, económicos.",
        local: false,
        needs_key: true,
        base_url: Some("https://api.deepseek.com/v1"),
        default_model: "deepseek-chat",
        key_url: "https://platform.deepseek.com/api_keys",
        env_var: Some("DEEPSEEK_API_KEY"),
    },
    Preset {
        kind: ProviderKind::Mistral,
        id: "mistral",
        name: "Mistral AI",
        description: "Modelos de Mistral AI (Europa).",
        local: false,
        needs_key: true,
        base_url: Some("https://api.mistral.ai/v1"),
        default_model: "mistral-small-latest",
        key_url: "https://console.mistral.ai/api-keys",
        env_var: Some("MISTRAL_API_KEY"),
    },
    Preset {
        kind: ProviderKind::Custom,
        id: "custom",
        name: "Otro (compatible con OpenAI)",
        description: "Cualquier servicio con API compatible con OpenAI (vLLM, Together, Fireworks, Azure…). \
                      Escribe la dirección y el modelo; el token es opcional.",
        local: false,
        needs_key: true,
        base_url: Some("http://127.0.0.1:8000/v1"),
        default_model: "",
        key_url: "",
        env_var: None,
    },
];

pub fn preset(kind: ProviderKind) -> &'static Preset {
    PRESETS
        .iter()
        .find(|p| p.kind == kind)
        .unwrap_or(&PRESETS[0])
}
