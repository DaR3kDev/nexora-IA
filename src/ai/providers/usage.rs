//! How much AI is used: the tokens each answer says it took and what they cost. It is
//! counted on this computer, per day; the services do not tell a token how much of a plan
//! is left, so the monthly limit is one the user sets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use jiff::civil::Date;
use jiff::{ToSpan, Zoned};
use nexora_ui::{
    Action, AppState, Bindings, Place, Toast, USAGE_NEAR, Ui, UsageDay, UsageModel, UsageReport,
    UsageState,
};
use serde::{Deserialize, Serialize};

use super::{ProviderKind, preset};
use crate::ai::providers;
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::{diagnostics, fsx, home};

/// Days kept; the page shows 30 and the month in course.
const KEEP_DAYS: i64 = 92;
/// Days of each view of the page.
const VIEWS: [i64; 2] = [7, 30];
const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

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
struct Entry {
    /// "2026-12-22", in local time.
    day: String,
    provider: ProviderKind,
    model: String,
    area: Area,
    calls: u64,
    input: u64,
    output: u64,
    /// USD, with the price of that day.
    cost: f64,
    /// Questions whose price is not known: they are not in `cost`.
    unpriced: u64,
}

impl Entry {
    fn tokens(&self) -> u64 {
        self.input + self.output
    }

    fn date(&self) -> Option<Date> {
        self.day.parse().ok()
    }
}

static WINDOW: OnceLock<Ui> = OnceLock::new();
/// One writer at a time: a clip job and the assistant can finish together.
static WRITING: Mutex<()> = Mutex::new(());

fn file() -> PathBuf {
    home::dir().join("uso.json")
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

fn add(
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
    if let Some(ui) = WINDOW.get() {
        let new = state(&entries, today());
        ui.update(move |st| {
            let before = st.usage.spent();
            set(st, new);
            if let Some(toast) = crossed(before, st.usage.spent()) {
                st.toast(toast);
            }
        });
    }
}

/// "19 dic".
pub fn short(date: Date) -> String {
    format!("{} {}", date.day(), MONTHS[date.month() as usize - 1])
}

fn report(entries: &[Entry], today: Date, days: i64) -> UsageReport {
    let first = today - (days - 1).days();
    let mut out = UsageReport {
        days: (0..days)
            .map(|n| {
                let date = first + n.days();
                UsageDay {
                    label: short(date),
                    tokens: 0,
                    cost: 0.0,
                }
            })
            .collect(),
        ..Default::default()
    };
    let mut models: BTreeMap<(ProviderKind, &str), UsageModel> = BTreeMap::new();
    for e in entries {
        let Some(date) = e.date().filter(|d| *d >= first && *d <= today) else {
            continue;
        };
        out.calls += e.calls;
        out.input += e.input;
        out.output += e.output;
        out.cost += e.cost;
        out.unpriced += e.unpriced;
        out.areas[e.area as usize] += e.tokens();
        let nth = (date - first).get_days() as usize;
        if let Some(day) = out.days.get_mut(nth) {
            day.tokens += e.tokens();
            day.cost += e.cost;
        }
        let p = preset(e.provider);
        let model = models
            .entry((e.provider, e.model.as_str()))
            .or_insert_with(|| UsageModel {
                name: e.model.clone(),
                provider: p.name.into(),
                local: p.local && !runs_away(&e.model),
                ..Default::default()
            });
        model.tokens += e.tokens();
        model.calls += e.calls;
        model.cost += e.cost;
        model.unpriced += e.unpriced;
    }
    out.models = models.into_values().collect();
    out.models.sort_by_key(|m| std::cmp::Reverse(m.tokens));
    out
}

/// Ollama's cloud models are listed as installed, but run on its servers.
pub fn runs_away(model: &str) -> bool {
    model.ends_with("cloud")
}

fn state(entries: &[Entry], today: Date) -> UsageState {
    let month = today.first_of_month();
    let next = today.last_of_month() + 1.day();
    let in_month = entries
        .iter()
        .filter(|e| e.date().is_some_and(|d| d >= month && d <= today));
    UsageState {
        // Not `sum`: with nothing to add it gives -0.
        month_cost: in_month.fold(0.0, |all, e| all + e.cost),
        month_day: today.day() as u32,
        month_days: today.days_in_month() as u32,
        resets: short(next),
        reports: VIEWS.map(|days| report(entries, today, days)),
        ..Default::default()
    }
}

fn show(ui: &Ui, entries: &[Entry]) {
    let new = state(entries, today());
    ui.update(move |st| set(st, new));
}

fn set(st: &mut AppState, new: UsageState) {
    st.usage = UsageState {
        limit: st.usage.limit,
        ..new
    };
}

/// A notice when an answer takes the month past 80 % of the limit, and past all of it.
fn crossed(before: Option<f32>, now: Option<f32>) -> Option<Toast> {
    let (before, now) = (before?, now?);
    let title = if before < 1.0 && now >= 1.0 {
        "Llegaste a tu límite de gasto en IA"
    } else if before < USAGE_NEAR && now >= USAGE_NEAR {
        "Estás cerca de tu límite de gasto en IA"
    } else {
        return None;
    };
    Some(
        Toast::need(title)
            .text("Nexora no la corta: puedes seguir, subirlo o cambiar a una local")
            .go("Ver uso", Place::Usage),
    )
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    let _ = WINDOW.set(ui.clone());
    let limit = session.guard().settings.ai_limit;
    ui.update(move |st| st.usage.limit = limit);
    show(ui, &load(&file()));
    bindings.on(move |action, _state, ui| {
        match action {
            // The day may have changed since the last answer.
            Action::RefreshUsage => show(ui, &load(&file())),
            Action::SetUsageLimit(limit) => {
                let limit = *limit;
                let settings = {
                    let mut s = session.guard();
                    s.settings.ai_limit = limit;
                    s.settings.clone()
                };
                if let Err(e) = home::save_settings(&settings) {
                    diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
                }
                ui.update(move |st| st.usage.limit = limit);
            }
            _ => return false,
        }
        true
    });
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
    fn a_report_counts_only_its_days() {
        let mut entries = Vec::new();
        for (day, model, cost) in [
            (date(2026, 11, 30), CLOUD, Some(9.0)),
            (date(2026, 12, 15), CLOUD, Some(1.0)),
            (date(2026, 12, 16), CLOUD, Some(2.0)),
            (date(2026, 12, 22), LOCAL, Some(0.0)),
            (date(2026, 12, 22), CLOUD, None),
        ] {
            add(&mut entries, day, model, Area::Clips, ONE, cost);
        }
        let shown = state(&entries, date(2026, 12, 22));
        let week = &shown.reports[0];
        assert_eq!((week.days.len(), week.calls, week.unpriced), (7, 3, 1));
        assert_eq!(week.cost, 2.0);
        assert_eq!((week.days[0].tokens, week.days[6].tokens), (1000, 2000));
        assert_eq!(week.days[6].label, "22 dic");
        assert_eq!(week.areas, [3000, 0, 0]);
        assert_eq!(week.models.len(), 2);
        assert!(!week.models[0].local && week.models[1].local);
        assert_eq!(shown.reports[1].calls, 5);
        // November does not count for the limit of December.
        assert_eq!(shown.month_cost, 3.0);
        assert_eq!((shown.month_day, shown.month_days), (22, 31));
        assert_eq!(shown.resets, "1 ene");
    }

    #[test]
    fn without_use_the_month_is_a_plain_zero() {
        assert!(state(&[], date(2026, 12, 22)).month_cost.is_sign_positive());
    }

    #[test]
    fn the_limit_is_told_once() {
        assert!(crossed(Some(0.7), Some(0.75)).is_none());
        assert!(crossed(Some(0.7), Some(0.85)).is_some());
        assert!(crossed(Some(0.85), Some(0.9)).is_none());
        assert!(crossed(Some(0.9), Some(1.1)).is_some());
        assert!(crossed(Some(1.1), Some(1.2)).is_none());
        assert!(crossed(None, None).is_none());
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
