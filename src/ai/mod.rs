//! Everything AI: transcription (Whisper), the LLM that picks moments, the skills that guide it, and the providers the
//! user can choose. Nothing here knows the window or the settings.

pub mod llm;
pub mod moments;
pub mod providers;
pub mod skills;
pub mod whisper;

pub use llm::{Backend, FindRequest, Ollama, RateRequest, find_moments, rate_moments, rate_taste};
