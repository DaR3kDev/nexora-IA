//! The page "Equipo y modelos", and the updates of Nexora.

use super::*;

#[derive(Debug, Clone)]
pub struct ToolItem {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// Label of the button that fixes it ("Instalar", "Ir a descargar"); `None` = no button.
    pub fix: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SetupState {
    pub hardware: Vec<String>,
    pub profile: String,
    pub tools: Vec<ToolItem>,
    pub busy: bool,
    /// What is being installed, in order; empty if nothing is.
    pub steps: Vec<Download>,
    pub status: String,
}

impl Default for SetupState {
    fn default() -> Self {
        Self {
            hardware: Vec::new(),
            profile: "Detectando…".into(),
            tools: Vec::new(),
            busy: true,
            steps: Vec::new(),
            status: "Detectando hardware y herramientas…".into(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UpdateState {
    /// Version running now, e.g. "0.3.0".
    pub current: String,
    /// Newer version found, e.g. "0.4.0".
    pub available: Option<String>,
    /// What changed (release notes, shortened).
    pub notes: String,
    pub status: String,
    pub busy: bool,
    pub download: Option<Download>,
}
