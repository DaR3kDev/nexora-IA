//! The page "Asistente".

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    /// "Using tool X" notes.
    Tool,
    Error,
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: Role,
    pub text: String,
}

/// Suggestions shown under the chat so a new user knows what to ask.
pub const QUICK_PROMPTS: [&str; 4] = [
    "¿Qué me falta para empezar?",
    "Busca los videos de mi carpeta Videos y hazme clips verticales de 30 segundos",
    "Explícame cómo funciona Nexora paso a paso",
    "¿Cómo va el trabajo?",
];

#[derive(Debug, Clone, Default)]
pub struct AssistantState {
    pub messages: Vec<ChatMessage>,
    pub thinking: bool,
    /// Active AI provider, e.g. "Ollama (local) · qwen2.5:3b".
    pub provider_label: String,
}

impl AssistantState {
    pub fn push(&mut self, role: Role, text: impl Into<String>) {
        self.messages.push(ChatMessage {
            role,
            text: text.into(),
        });
        // A long chat must not grow without limit.
        if self.messages.len() > 200 {
            self.messages.drain(..self.messages.len() - 200);
        }
    }

    /// Appends streamed text to the last assistant message (or starts one).
    pub fn append(&mut self, delta: &str) {
        match self.messages.last_mut() {
            Some(m) if m.role == Role::Assistant => m.text.push_str(delta),
            _ => self.push(Role::Assistant, delta),
        }
    }
}
