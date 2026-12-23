//! The page of how much AI is used, and the monthly limit that the user sets.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::{ToSpan, Zoned};
use nexora_ui::{
    Action, AppState, Bindings, Place, Toast, USAGE_NEAR, Ui, UsageDay, UsageModel, UsageReport,
    UsageState,
};

use crate::ai::providers::usage::{self, Entry, runs_away};
use crate::ai::providers::{ProviderKind, preset};
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings;
use crate::infra::diagnostics;

/// Days of each view of the page.
const VIEWS: [i64; 2] = [7, 30];
const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

fn today() -> Date {
    Zoned::now().date()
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
    let window = ui.clone();
    usage::on_change(move |entries| {
        let new = state(&entries, today());
        window.update(move |st| {
            let before = st.usage.spent();
            set(st, new);
            if let Some(toast) = crossed(before, st.usage.spent()) {
                st.toast(toast);
            }
        });
    });
    let limit = session.guard().settings.ai_limit;
    ui.update(move |st| st.usage.limit = limit);
    show(ui, &usage::saved());
    bindings.on(move |action, _state, ui| {
        match action {
            // The day may have changed since the last answer.
            Action::RefreshUsage => show(ui, &usage::saved()),
            Action::SetUsageLimit(limit) => {
                let limit = *limit;
                let chosen = {
                    let mut s = session.guard();
                    s.settings.ai_limit = limit;
                    s.settings.clone()
                };
                if let Err(e) = settings::save(&chosen) {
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
    use crate::ai::providers::usage::{Area, Tokens, add};

    const ONE: Tokens = Tokens {
        calls: 1,
        input: 900,
        output: 100,
    };
    const LOCAL: (ProviderKind, &str) = (ProviderKind::Ollama, "qwen2.5:7b");
    const CLOUD: (ProviderKind, &str) = (ProviderKind::Anthropic, "claude");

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
}
