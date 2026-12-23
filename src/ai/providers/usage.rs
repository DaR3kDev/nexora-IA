//! How much AI is used: the tokens each answer says it took and what they cost. It is
//! counted on this computer, per day; the services do not tell a token how much of a plan
//! is left, so the monthly limit is one the user sets.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use jiff::civil::Date;
use jiff::{ToSpan, Zoned};
use serde::{Deserialize, Serialize};

use super::ProviderKind;
use crate::ai::providers;
use crate::infra::{diagnostics, fsx, home};

/// Days kept; the page shows 30 and the month in course.
const KEEP_DAYS: i64 = 92;

/// What the AI was asked for, in the order of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Area {
    Clips,
    Assistant,
    /// Titles for the networks, better skills, connection tests.
    Texts,
}

/// Tokens of one or more questions.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tokens {
    pub calls: u64,
    pub input: u64,
    pub output: u64,
}

/// Everything asked in one day to one model for the same thing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// "2026-12-22", in local time.
    pub day: String,
    pub provider: ProviderKind,
    pub model: String,
    pub area: Area,
    pub calls: u64,
    pub input: u64,
    pub output: u64,
    /// USD, with the price of that day.
    pub cost: f64,
    /// Questions whose price is not known: they are not in `cost`.
    pub unpriced: u64,
}

impl Entry {
    pub fn tokens(&self) -> u64 {
        self.input + self.output
    }

    pub fn date(&self) -> Option<Date> {
        self.day.parse().ok()
    }
}

type Listener = Box<dyn Fn(Vec<Entry>) + Send + Sync>;

/// Who shows the count.
static LISTENER: OnceLock<Listener> = OnceLock::new();
/// One writer at a time: a clip job and the assistant can finish together.
static WRITING: Mutex<()> = Mutex::new(());

fn file() -> PathBuf {
    home::dir().join("uso.json")
}

/// Everything counted on this computer.
pub fn saved() -> Vec<Entry> {
    load(&file())
}

fn load(file: &Path) -> Vec<Entry> {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn today() -> Date {
    Zoned::now().date()
}

pub(crate) fn add(
    entries: &mut Vec<Entry>,
    today: Date,
    (provider, model): (ProviderKind, &str),
    area: Area,
    used: Tokens,
    cost: Option<f64>,
) {
    let oldest = today - KEEP_DAYS.days();
    entries.retain(|e| e.date().is_some_and(|d| d > oldest));
    let day = today.to_string();
    let same =
        |e: &Entry| e.day == day && e.provider == provider && e.model == model && e.area == area;
    let at = entries.iter().position(same).unwrap_or_else(|| {
        entries.push(Entry {
            day: day.clone(),
            provider,
            model: model.into(),
            area,
            calls: 0,
            input: 0,
            output: 0,
            cost: 0.0,
            unpriced: 0,
        });
        entries.len() - 1
    });
    let entry = &mut entries[at];
    entry.calls += used.calls;
    entry.input += used.input;
    entry.output += used.output;
    match cost {
        Some(cost) => entry.cost += cost,
        None => entry.unpriced += used.calls,
    }
}

/// Counts what an answer took. Failing to save it never stops the work.
pub fn record(provider: ProviderKind, model: &str, area: Area, used: Tokens) {
    if used.input + used.output == 0 {
        return;
    }
    let cost = providers::cost_of(provider, model, used.input, used.output);
    let entries = {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = load(&file());
        add(&mut entries, today(), (provider, model), area, used, cost);
        if let Err(e) = fsx::write_json(&file(), &entries) {
            diagnostics::write(&format!("no se guardó el uso de la IA: {e:#}"));
        }
        entries
    };
    if let Some(tell) = LISTENER.get() {
        tell(entries);
    }
}

/// Called with everything counted after each answer.
pub fn on_change(listener: impl Fn(Vec<Entry>) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// Ollama's cloud models are listed as installed, but run on its servers.
pub fn runs_away(model: &str) -> bool {
    model.ends_with("cloud")
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const ONE: Tokens = Tokens {
        calls: 1,
        input: 900,
        output: 100,
    };
    const LOCAL: (ProviderKind, &str) = (ProviderKind::Ollama, "qwen2.5:7b");
    const CLOUD: (ProviderKind, &str) = (ProviderKind::Anthropic, "claude");

    #[test]
    fn the_same_day_and_model_are_one_entry() {
        let mut entries = Vec::new();
        let day = date(2026, 12, 22);
        add(&mut entries, day, LOCAL, Area::Clips, ONE, Some(0.0));
        add(&mut entries, day, LOCAL, Area::Clips, ONE, Some(0.0));
        add(&mut entries, day, LOCAL, Area::Assistant, ONE, Some(0.0));
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[0].calls, entries[0].tokens()), (2, 2000));
    }

    #[test]
    fn old_days_are_forgotten() {
        let mut entries = Vec::new();
        add(
            &mut entries,
            date(2026, 1, 1),
            LOCAL,
            Area::Clips,
            ONE,
            None,
        );
        add(
            &mut entries,
            date(2026, 12, 1),
            LOCAL,
            Area::Clips,
            ONE,
            None,
        );
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn it_is_read_back_as_it_was_saved() {
        let mut entries = Vec::new();
        add(
            &mut entries,
            date(2026, 12, 1),
            CLOUD,
            Area::Texts,
            ONE,
            Some(0.5),
        );
        let text = serde_json::to_vec(&entries).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<Entry>>(&text).unwrap(),
            entries
        );
    }
}
