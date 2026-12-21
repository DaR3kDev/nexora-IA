//! Everything AI: transcription (Whisper), the LLM that picks moments, the skills that guide it, the providers the
//! user can choose, and the assistant.

pub mod assistant;
pub mod llm;
pub mod models;
pub mod moments;
pub mod providers;
pub mod skills;
pub mod whisper;

pub use llm::{Backend, FindRequest, Ollama, find_moments};
