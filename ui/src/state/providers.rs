//! The page "IA": models, prices and use.

use super::*;

#[derive(Debug, Clone)]
pub struct ProviderItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub local: bool,
    pub needs_key: bool,
    /// e.g. "••••3f9a", empty when no token is saved.
    pub key_hint: String,
    pub model: String,
    pub model_placeholder: String,
    pub base_url: String,
    pub url_editable: bool,
    pub key_url: String,
    /// "Gratis", "De pago"…
    pub cost: String,
    /// Free up to a limit; then it charges.
    pub free_quota: bool,
    /// Shared, because some lists are long.
    pub models: Arc<Vec<ModelItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Price {
    Free,
    Paid,
}

/// A model to choose, with what it costs.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelItem {
    pub id: String,
    pub price: Price,
    pub detail: String,
    pub cheapest: bool,
    /// The assistant needs a model that can use tools.
    pub tools: bool,
}

/// Whether a model runs well on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Whole on the graphics card.
    Gpu,
    /// With the RAM and the processor.
    Slow,
    No,
}

/// A model of Ollama's catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyItem {
    pub name: String,
    pub about: String,
    /// The assistant needs a model that can use tools.
    pub tools: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VersionItem {
    pub id: String,
    pub gigabytes: f64,
    /// "128K", "1M".
    pub context: String,
    /// Made for Apple computers.
    pub mlx: bool,
    /// `None` while the computer is being analysed.
    pub fit: Option<Fit>,
}

/// Ollama's catalog, on the IA page.
#[derive(Debug, Clone, Default)]
pub struct LibraryState {
    pub families: Vec<FamilyItem>,
    pub loading: bool,
    /// Every page was read.
    pub complete: bool,
    /// Family whose versions are shown.
    pub open: Option<String>,
    pub versions: Vec<VersionItem>,
    pub error: String,
    pub pull: Option<Download>,
}

/// From this share of the limit on, the app warns.
pub const USAGE_NEAR: f32 = 0.8;

/// What the AI was used for, as named on the page.
pub const USAGE_AREAS: [&str; 3] = ["Buscar clips", "Asistente", "Textos y pruebas"];

/// Tokens and USD of one day.
#[derive(Debug, Clone, Default)]
pub struct UsageDay {
    /// "22 dic".
    pub label: String,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Debug, Clone, Default)]
pub struct UsageModel {
    pub name: String,
    pub provider: String,
    /// It runs on this computer: free.
    pub local: bool,
    pub calls: u64,
    pub tokens: u64,
    pub cost: f64,
    /// Questions whose price is not known.
    pub unpriced: u64,
}

/// The last days, today included.
#[derive(Debug, Clone, Default)]
pub struct UsageReport {
    pub calls: u64,
    pub input: u64,
    pub output: u64,
    pub cost: f64,
    pub unpriced: u64,
    pub days: Vec<UsageDay>,
    /// The most used first.
    pub models: Vec<UsageModel>,
    /// Tokens for each of [`USAGE_AREAS`].
    pub areas: [u64; 3],
}

#[derive(Debug, Clone, Default)]
pub struct UsageState {
    /// USD a month from which the app warns; 0 is no limit.
    pub limit: u32,
    pub month_cost: f64,
    pub month_day: u32,
    pub month_days: u32,
    /// Day the month starts again, "1 ene".
    pub resets: String,
    /// The last 7 and 30 days.
    pub reports: [UsageReport; 2],
}

impl UsageState {
    /// Share of the limit already spent; `None` without a limit.
    pub fn spent(&self) -> Option<f32> {
        (self.limit > 0).then(|| (self.month_cost / f64::from(self.limit)) as f32)
    }

    /// The same as text, "27 %".
    pub fn percent(&self) -> String {
        format!("{:.0} %", (self.spent().unwrap_or(0.) * 100.).round())
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProvidersState {
    pub items: Vec<ProviderItem>,
    pub active: usize,
    /// Provider shown in the editor.
    pub selected: usize,
    pub status: String,
    pub busy: bool,
    /// The list of prices could not be read.
    pub prices_failed: bool,
    /// The assistant explains failed jobs on its own.
    pub auto_help: bool,
}
