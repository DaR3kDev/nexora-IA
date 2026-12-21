//! Left navigation bar: the brand, one entry per page and a summary that always says
//! whether everything is ready, the computer's tier and the AI in use.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
};

use crate::state::Action;
use crate::theme::{self, Tone};
use crate::widgets::{badge, button, caption, dot};
use crate::window::{MainWindow, Tab};

impl MainWindow {
    fn nav_item(&self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        let active = self.tab == tab;
        // Unread hint: missing tools on the setup entry.
        let missing = self.state.setup.tools.iter().filter(|t| !t.ok).count();
        div()
            .id(tab.label())
            .flex()
            .items_center()
            .gap_2()
            .h(px(36.))
            .px_3()
            .rounded_md()
            .text_sm()
            .cursor_pointer()
            .when(active, |d| {
                d.bg(rgb(theme::ACCENT_SOFT))
                    .text_color(rgb(theme::TEXT))
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!active, |d| {
                d.text_color(rgb(theme::MUTED))
                    .hover(|s| s.bg(rgb(theme::RAISED)).text_color(rgb(theme::TEXT)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if tab != Tab::Edit {
                    this.pause_preview();
                }
                this.save_skill(cx);
                this.tab = tab;
                cx.notify();
            }))
            .child(
                div()
                    .w(px(3.))
                    .h(px(16.))
                    .rounded_full()
                    .when(active, |d| d.bg(rgb(theme::ACCENT))),
            )
            .child(div().flex_1().child(tab.label()))
            .when(tab == Tab::Setup && missing > 0, |d| {
                d.child(badge(missing.to_string(), Tone::Warn))
            })
            .into_any_element()
    }

    pub(crate) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let setup = &self.state.setup;
        let missing = setup.tools.iter().filter(|t| !t.ok).count();
        let (tone, readiness) = if setup.tools.is_empty() {
            (Tone::Neutral, "Revisando tu equipo…".to_string())
        } else if missing == 0 {
            (Tone::Ok, "Todo listo".to_string())
        } else if missing == 1 {
            (Tone::Warn, "Falta 1 cosa por instalar".to_string())
        } else {
            (Tone::Warn, format!("Faltan {missing} cosas por instalar"))
        };
        let tier = setup
            .profile
            .split('|')
            .next()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("Detectando…")
            .to_string();
        let ai = self.state.assistant.provider_label.clone();

        let status = div()
            .id("sidebar-status")
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .cursor_pointer()
            .hover(|s| s.border_color(rgb(theme::HOVER)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.tab = Tab::Setup;
                cx.notify();
            }))
            .child(
                div().flex().items_center().gap_2().child(dot(tone)).child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(readiness),
                ),
            )
            .child(caption(format!("Equipo: {tier}")))
            .when(!ai.is_empty(), |d| d.child(caption(format!("IA: {ai}"))));

        div()
            .w(px(theme::SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .bg(rgb(theme::SIDEBAR))
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .pt_2()
                    .pb_5()
                    .child(
                        div()
                            .size(px(32.))
                            .rounded_lg()
                            .bg(rgb(theme::ACCENT))
                            .flex()
                            .justify_center()
                            .items_center()
                            .text_color(rgb(0xffffff))
                            .font_weight(FontWeight::BOLD)
                            .child("N"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Nexora IA"),
                            )
                            .child(caption("Clips con IA local")),
                    ),
            )
            .children(
                Tab::ALL
                    .iter()
                    .map(|tab| self.nav_item(*tab, cx))
                    .collect::<Vec<_>>(),
            )
            .child(div().flex_1())
            .when_some(self.state.update.available.clone(), |d, version| {
                let busy = self.state.update.busy;
                d.child(
                    div()
                        .mb_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(theme::ACCENT_SOFT))
                        .border_1()
                        .border_color(rgb(theme::ACCENT))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(format!("Nueva versión {version}")),
                        )
                        .child(caption(if busy {
                            self.state.update.status.clone()
                        } else {
                            "Se instala en un minuto y Nexora se reinicia sola.".into()
                        }))
                        .child(button(
                            "sidebar-update",
                            "Actualizar ahora",
                            true,
                            !busy,
                            cx.listener(|this, _, _, cx| {
                                this.dispatch(Action::InstallUpdate);
                                cx.notify();
                            }),
                        )),
                )
            })
            .child(status)
    }
}
