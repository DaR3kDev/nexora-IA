//! "Uso" part of the IA page: what the month has cost against the limit of the user, the
//! tokens of each day, and which models and tasks took them.

use gpui::{
    AnyElement, Context, Div, ElementId, IntoElement, ParentElement, Styled, div, prelude::*, px,
    relative, rems, rgb,
};

use crate::parts::icons::tooltip;
use crate::parts::theme;
use crate::parts::widgets::{block, caption, empty, field, heading, segmented};
use crate::shell::window::MainWindow;
use crate::state::{Action, USAGE_AREAS, USAGE_NEAR as NEAR, UsageModel, UsageReport, UsageState};

/// USD a month to choose from.
const LIMITS: [u32; 6] = [0, 2, 5, 10, 20, 50];
const LIMIT_NAMES: [&str; 6] = ["Sin límite", "2 USD", "5 USD", "10 USD", "20 USD", "50 USD"];
const VIEWS: [&str; 2] = ["7 días", "30 días"];
const CHART: (f32, f32) = (120., 300.);
/// Room above the bars for what each one is worth.
const VALUE: f32 = 24.;

/// "850", "12,4 mil", "1,2 M".
fn amount(tokens: u64) -> String {
    let with = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        let text = text.strip_suffix(".0").unwrap_or(&text);
        format!("{} {unit}", text.replace('.', ","))
    };
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..999_950 => with(tokens as f64 / 1e3, "mil"),
        _ => with(tokens as f64 / 1e6, "M"),
    }
}

fn money(usd: f64) -> String {
    if usd > 0.0 && usd < 0.01 {
        return "menos de 0,01 USD".into();
    }
    format!("{usd:.2} USD").replace('.', ",")
}

fn questions(n: u64) -> String {
    match n {
        1 => "1 consulta".into(),
        n => format!("{n} consultas"),
    }
}

/// What it cost, saying so when some prices are missing.
fn cost(usd: f64, unpriced: u64, calls: u64) -> String {
    match unpriced {
        0 if usd == 0.0 => "gratis".into(),
        0 => money(usd),
        n if n == calls => "precio desconocido".into(),
        n => format!("{} y {} sin precio conocido", money(usd), questions(n)),
    }
}

/// A thin bar: what is used, and optionally a mark (how much of the month has gone by).
fn meter(share: f32, color: u32, mark: Option<f32>) -> Div {
    div()
        .relative()
        .w_full()
        .h(px(16.))
        .flex()
        .items_center()
        .child(
            div()
                .w_full()
                .h(px(8.))
                .rounded_full()
                .bg(rgb(theme::HOVER))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(color))
                        .w(relative(share.clamp(0., 1.))),
                ),
        )
        .when_some(mark, |d, at| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(at.clamp(0., 1.)))
                    .ml(px(-1.))
                    .w(px(2.))
                    .h_full()
                    .bg(rgb(theme::TEXT)),
            )
        })
}

/// Name and figure over a bar with its share of the total.
fn share_row(name: String, detail: String, tokens: u64, most: u64) -> Div {
    let share = tokens as f32 / most.max(1) as f32;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .text_sm()
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(div().flex_shrink_0().child(amount(tokens))),
        )
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(rgb(theme::HOVER))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(theme::FAINT))
                        .w(relative(share)),
                ),
        )
        .when(!detail.is_empty(), |d| d.child(caption(detail)))
}

fn model_detail(m: &UsageModel) -> String {
    let price = if m.local {
        "gratis, en tu equipo".into()
    } else {
        cost(m.cost, m.unpriced, m.calls)
    };
    format!("{} · {} · {price}", m.provider, questions(m.calls))
}

/// One column per day; today, at the right, in the accent colour.
/// `tall` is the height of the highest bar.
fn chart(report: &UsageReport, tall: f32) -> Div {
    let most = report
        .days
        .iter()
        .map(|d| d.tokens)
        .max()
        .unwrap_or(0)
        .max(1);
    let last = report.days.len().saturating_sub(1);
    let few = report.days.len() <= 7;
    let bars = report.days.iter().enumerate().map(|(i, day)| {
        // A day with any use is always seen.
        let height = if day.tokens == 0 {
            2.
        } else {
            (day.tokens as f32 / most as f32 * tall).max(4.)
        };
        let color = match (day.tokens, i == last) {
            (0, _) => theme::HOVER,
            (_, true) => theme::ACCENT,
            _ => theme::FAINT,
        };
        let when = if i == last { "Hoy" } else { day.label.as_str() };
        let text = match day.tokens {
            0 => format!("{when}: sin uso"),
            n if day.cost > 0.0 => format!("{when}: {} tokens · {}", amount(n), money(day.cost)),
            n => format!("{when}: {} tokens", amount(n)),
        };
        div()
            .id(ElementId::NamedInteger("usage-day".into(), i as u64))
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .tooltip(tooltip(text))
            // With a month of bars there is no room for the figures: they are in the tooltip.
            .when(few && day.tokens > 0, |d| {
                d.child(caption(amount(day.tokens)).pb_1().whitespace_nowrap())
            })
            .child(
                div()
                    .w_full()
                    .max_w(rems(4.))
                    .h(px(height))
                    .rounded_sm()
                    .bg(rgb(color)),
            )
    });
    let labels = report.days.iter().enumerate().map(|(i, day)| {
        // Thirty names do not fit: one a week, counting back from today.
        let named = few || (last - i).is_multiple_of(7);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .justify_center()
            .whitespace_nowrap()
            .text_xs()
            .text_color(rgb(if i == last { theme::TEXT } else { theme::MUTED }))
            .when(named, |d| {
                d.child(if i == last {
                    "Hoy".to_string()
                } else {
                    day.label.clone()
                })
            })
    });
    let gap = if few { 12. } else { 4. };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .h(px(tall + if few { VALUE } else { 0. }))
                .flex()
                .gap(px(gap))
                .border_b_1()
                .border_color(rgb(theme::BORDER))
                .children(bars),
        )
        .child(div().flex().gap(px(gap)).children(labels))
}

/// Figure with its name, as in the head of the chart.
fn figure(value: String, name: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .child(div().text_2xl().child(value))
        .child(caption(name))
}

fn month(u: &UsageState) -> Div {
    let gone = u.month_day as f32 / u.month_days.max(1) as f32;
    let head = |right: String, color: u32| {
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(heading("Gasto de este mes"))
                    .child(caption(format!("Vuelve a cero el {}", u.resets))),
            )
            .child(div().text_2xl().text_color(rgb(color)).child(right))
    };
    let Some(spent) = u.spent() else {
        return block().child(head(money(u.month_cost), theme::TEXT));
    };
    let (color, note) = if spent >= 1. {
        (
            theme::ERROR,
            "Llegaste a tu límite. Nexora no corta la IA: puedes seguir, subirlo o cambiar a una local",
        )
    } else if spent >= NEAR {
        (theme::WARN, "Estás cerca de tu límite")
    } else if spent > gone {
        (theme::ACCENT, "Vas más rápido que el mes")
    } else {
        (theme::ACCENT, "Vas bien para lo que queda de mes")
    };
    block()
        .child(head(
            u.percent(),
            if spent >= NEAR { color } else { theme::TEXT },
        ))
        .child(meter(spent, color, Some(gone)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x_4()
                .child(div().flex_1().min_w(px(200.)).child(caption(note)))
                .child(caption(format!(
                    "{} de {} USD · hoy es día {} de {}",
                    money(u.month_cost).trim_end_matches(" USD"),
                    u.limit,
                    u.month_day,
                    u.month_days
                ))),
        )
}

impl MainWindow {
    pub(crate) fn open_usage(&mut self, cx: &mut Context<Self>) {
        self.go_to(crate::shell::window::Tab::Providers, cx);
        self.show_usage(1, cx);
    }

    pub(crate) fn show_usage(&mut self, page: usize, cx: &mut Context<Self>) {
        self.ai_page = page;
        if page == 1 {
            self.dispatch(Action::RefreshUsage);
        }
        cx.notify();
    }

    pub(crate) fn render_usage(&self, cx: &mut Context<Self>) -> AnyElement {
        let u = &self.state.usage;
        let view = cx.entity();
        let limit = LIMITS.iter().position(|l| *l == u.limit).unwrap_or(0);
        let budget = month(u).child(field("Avisarme al acercarme a", {
            let view = view.clone();
            div().max_w(px(640.)).child(segmented(
                "usage-limit",
                &LIMIT_NAMES,
                limit,
                true,
                move |i, _, cx| {
                    view.update(cx, |this, cx| {
                        this.dispatch(Action::SetUsageLimit(LIMITS[i]));
                        cx.notify();
                    })
                },
            ))
        }));

        let page = div()
            .id("usage")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_5()
            .p(px(self.screen.padding()))
            .child(budget.flex_shrink_0());

        let report = &u.reports[self.usage_view.min(1)];
        let picker = div().w(px(180.)).flex_shrink_0().child(segmented(
            "usage-view",
            &VIEWS,
            self.usage_view.min(1),
            true,
            move |i, _, cx| {
                view.update(cx, |this, cx| {
                    this.usage_view = i;
                    cx.notify();
                })
            },
        ));
        let title = div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().child(heading("Tokens por día")))
            .child(picker);
        if report.calls == 0 {
            return page
                .child(
                    block()
                        .pt_5()
                        .border_t_1()
                        .border_color(rgb(theme::BORDER))
                        .flex_1()
                        .min_h(px(240.))
                        .child(title)
                        .child(empty(
                            "Sin consultas en estos días",
                            "Cuando la IA busque clips o hables con el asistente, aquí verás \
                             cuánto usó cada modelo",
                        )),
                )
                .into_any_element();
        }

        let days = block()
            .pt_5()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .flex_shrink_0()
            .child(title)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x_8()
                    .gap_y_2()
                    .child(figure(amount(report.input + report.output), "tokens"))
                    .child(figure(report.calls.to_string(), "consultas"))
                    .child(figure(money(report.cost), "gasto estimado")),
            )
            .child(chart(
                report,
                (self.screen.height * 0.24).clamp(CHART.0, CHART.1),
            ));

        let most = report.models.first().map_or(0, |m| m.tokens);
        let models = block().child(heading("Modelos")).children(
            report
                .models
                .iter()
                .map(|m| share_row(m.name.clone(), model_detail(m), m.tokens, most)),
        );
        let most = report.areas.iter().copied().max().unwrap_or(0);
        let areas = block().child(heading("En qué se usa")).children(
            USAGE_AREAS
                .iter()
                .zip(report.areas)
                .map(|(name, tokens)| share_row(name.to_string(), String::new(), tokens, most)),
        );
        page.child(days)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_start()
                    .gap_8()
                    .pt_5()
                    .border_t_1()
                    .border_color(rgb(theme::BORDER))
                    .when(!self.screen.split(), |d| d.flex_col())
                    .child(models.flex_1().min_w_0().when(!self.screen.split(), |d| d.w_full()))
                    .child(if self.screen.split() {
                        areas.flex_shrink_0().w(px(300.))
                    } else {
                        areas.w_full()
                    }),
            )
            .child(caption(format!(
                "Un token son unas 4 letras: aquí van {} de lo que lee la IA y {} de lo que escribe. \
                 El gasto es aproximado, con los precios de models.dev; con una cuota gratis puede ser \
                 menos. Lo exacto está en la página de cada servicio.",
                amount(report.input),
                amount(report.output)
            )).flex_shrink_0())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_short_and_in_spanish() {
        assert_eq!(amount(850), "850");
        assert_eq!(amount(12_400), "12,4 mil");
        assert_eq!(amount(3_000), "3 mil");
        assert_eq!(amount(999_960), "1 M");
        assert_eq!(money(0.0), "0,00 USD");
        assert_eq!(money(0.004), "menos de 0,01 USD");
        assert_eq!(money(1.5), "1,50 USD");
    }

    #[test]
    fn a_missing_price_is_never_shown_as_free() {
        assert_eq!(cost(0.0, 0, 3), "gratis");
        assert_eq!(cost(0.0, 3, 3), "precio desconocido");
        assert_eq!(cost(1.0, 1, 3), "1,00 USD y 1 consulta sin precio conocido");
    }

    #[test]
    fn the_limit_is_a_share_of_the_month() {
        let mut u = UsageState {
            month_cost: 4.0,
            ..Default::default()
        };
        assert_eq!(u.spent(), None);
        u.limit = 5;
        assert!(u.spent().unwrap() >= NEAR);
        u.month_cost = 6.825;
        assert_eq!(u.percent(), "137 %");
        assert_eq!(LIMITS.len(), LIMIT_NAMES.len());
    }
}
