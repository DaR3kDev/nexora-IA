//! Left navigation bar: the brand, one entry per page and a summary that always says
//! whether everything is ready, the computer's tier and the AI in use.

use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, ParentElement, Stateful, Styled, div,
    prelude::*, px, rgb, transparent_black,
};

use crate::parts::download::{Download, Stage, download_brief};
use crate::parts::icons::{icon, tooltip};
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{Reachable, badge, button, caption, cut_edge, dot, key_cap, mark};
use crate::shell::keys::SHORTCUT;
use crate::shell::page::HEAD;
use crate::shell::window::{MainWindow, Tab};
use crate::state::{Action, USAGE_NEAR as NEAR};

impl MainWindow {
    fn nav_item(&self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        let active = self.tab == tab;
        let rail = self.screen.rail();
        let shortcut = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0) + 1;
        let shortcut = format!("{SHORTCUT}{shortcut}");
        // The month's AI, when it gets close to the limit of the user.
        let spent = self.state.usage.spent();
        let spent = spent.filter(|s| tab == Tab::Providers && *s >= NEAR);
        let tone = match spent {
            Some(s) if s >= 1. => Tone::Error,
            _ => Tone::Warn,
        };
        div()
            .id(tab.label())
            .group("page")
            .relative()
            .flex()
            .items_center()
            .gap_3()
            .h_9()
            .flex_shrink_0()
            .when(rail, |d| d.justify_center())
            .when(!rail, |d| d.pl_3().pr_2())
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .reachable()
            .text_sm()
            .cursor_pointer()
            .when(active, |d| {
                d.bg(rgb(theme::RAISED))
                    .text_color(rgb(theme::TEXT))
                    .child(cut_edge())
            })
            .when(!active, |d| {
                d.text_color(rgb(theme::MUTED))
                    .hover(|s| s.bg(rgb(theme::PANEL)).text_color(rgb(theme::TEXT)))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(tab, cx)))
            .child(icon(tab.icon()).text_color(rgb(if active {
                theme::TEXT
            } else {
                theme::MUTED
            })))
            .map(|d| {
                if rail {
                    return d
                        .tooltip(tooltip(format!("{} · {shortcut}", tab.label())))
                        .when(spent.is_some(), |d| {
                            d.child(div().absolute().top_1().right_1().child(dot(tone)))
                        });
                }
                d.child(div().flex_1().min_w_0().truncate().child(tab.label()))
                    .map(|d| match spent {
                        Some(_) => d.child(badge(self.state.usage.percent(), tone)),
                        // The key is there when it is looked for, not on every row.
                        None => d.child(
                            key_cap(shortcut, theme::MUTED)
                                .absolute()
                                .right_2()
                                .bg(rgb(theme::RAISED))
                                .invisible()
                                .group_hover("page", |s| s.visible()),
                        ),
                    })
            })
            .into_any_element()
    }

    /// The pages in the order of the work: make, keep and publish, and prepare the app.
    fn nav(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (rail, short) = (self.screen.rail(), self.screen.short());
        let mut out = Vec::new();
        for tab in Tab::ALL {
            let group = match tab {
                Tab::Studio => Some("Crear"),
                Tab::History => Some("Tus clips"),
                Tab::Skills => Some("Ajustes"),
                _ => None,
            };
            if let Some(name) = group {
                out.push(if rail || short {
                    div().flex_shrink_0().h(px(8.)).into_any_element()
                } else {
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .pt_4()
                        .pb_1()
                        .text_xs()
                        .text_color(rgb(theme::FAINT))
                        .child(name)
                        .into_any_element()
                });
            }
            out.push(self.nav_item(tab, cx));
        }
        out
    }

    /// The one being installed or downloaded in "Equipo y modelos".
    pub(crate) fn setup_download(&self) -> Option<&Download> {
        let steps = &self.state.setup.steps;
        steps.iter().find(|d| d.stage == Stage::Working)
    }

    /// The download to follow from any page, and the page where it is.
    fn current_download(&self) -> Option<(&Download, Tab)> {
        let s = &self.state;
        let kick = s.kick.download.as_ref().or(s.kick.auto_download.as_ref());
        self.setup_download()
            .or(s.update.download.as_ref())
            .map(|d| (d, Tab::Setup))
            .or(s.library.pull.as_ref().map(|d| (d, Tab::Providers)))
            .or(kick.map(|d| (d, Tab::Kick)))
    }

    /// The foot of the bar: something that can be pressed, apart from the pages.
    fn sidebar_foot(&self, tab: Tab, cx: &mut Context<Self>) -> Stateful<Div> {
        let rail = self.screen.rail();
        div()
            .id("sidebar-foot")
            .flex_shrink_0()
            .py_2()
            .when(!rail, |d| d.px_3())
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .reachable()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::PANEL)))
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(tab, cx)))
    }

    fn sidebar_download(&self, d: &Download, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        let foot = self.sidebar_foot(tab, cx);
        if !self.screen.rail() {
            return foot.child(download_brief(d)).into_any_element();
        }
        let hint: Vec<String> = [Some(d.name.clone()), d.percent(), d.left()]
            .into_iter()
            .flatten()
            .collect();
        foot.flex()
            .flex_col()
            .items_center()
            .gap_1()
            .tooltip(tooltip(hint.join(" · ")))
            .child(icon("update").text_color(rgb(theme::ACCENT)))
            .children(d.percent().map(caption))
            .into_any_element()
    }

    /// Whether everything is ready, the computer's tier and the model in use.
    fn sidebar_status(&self, cx: &mut Context<Self>) -> AnyElement {
        let setup = &self.state.setup;
        let missing = setup.tools.iter().filter(|t| !t.ok).count();
        let (drawing, tone, title) = match missing {
            _ if setup.tools.is_empty() => {
                ("clock", Tone::Neutral, "Revisando tu equipo".to_string())
            }
            0 => ("done", Tone::Ok, "Todo listo".to_string()),
            1 => ("need", Tone::Warn, "Falta 1 cosa".to_string()),
            n => ("need", Tone::Warn, format!("Faltan {n} cosas")),
        };
        let tier = setup.profile.split('|').next().unwrap_or_default().trim();
        let ai = &self.state.assistant.provider_label;
        // "Llama local (Ollama) · qwen2.5:7b": here the model is enough.
        let model = ai.rsplit(" · ").next().unwrap_or_default();
        let about: Vec<&str> = [tier, model]
            .into_iter()
            .filter(|t| !t.is_empty() && !setup.tools.is_empty())
            .collect();
        let hint = format!("{title}. Equipo: {tier}. IA: {ai}");
        let foot = self.sidebar_foot(Tab::Setup, cx).tooltip(tooltip(hint));
        let picture = icon(drawing).text_color(rgb(tone.color()));
        if self.screen.rail() {
            return foot
                .flex()
                .justify_center()
                .child(picture)
                .into_any_element();
        }
        foot.flex()
            .items_center()
            .gap_3()
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(title))
                    .when(!about.is_empty(), |d| {
                        d.child(caption(about.join(" · ")).truncate())
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rail = self.screen.rail();
        let update = self.state.update.available.clone();
        let update = update.filter(|_| self.state.update.download.is_none());
        let status = match self.current_download() {
            Some((download, tab)) => self.sidebar_download(download, tab, cx),
            None => self.sidebar_status(cx),
        };

        div()
            .w(px(self.screen.bar()))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .px_2()
            .pb_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_3()
                    // In line with the head of the page.
                    .mt_2()
                    .h(px(HEAD))
                    .when(rail, |d| d.justify_center())
                    .when(!rail, |d| d.px_3())
                    .child(mark(20.))
                    .when(!rail, |d| {
                        d.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child("Nexora IA"),
                        )
                    }),
            )
            .child(
                div()
                    .id("pages")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .overflow_y_scroll()
                    .children(self.nav(cx)),
            )
            // While it downloads, the foot of the bar tells how it goes.
            .when_some(update, |d, version| {
                let busy = self.state.update.busy;
                if rail {
                    let text = if busy {
                        self.state.update.status.clone()
                    } else {
                        format!("Actualizar a la versión {version}")
                    };
                    return d.child(
                        div()
                            .id("sidebar-update")
                            .mb_1()
                            .h_9()
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .items_center()
                            .rounded_md()
                            .bg(rgb(theme::ACCENT))
                            .cursor_pointer()
                            .tooltip(tooltip(text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.state.update.busy {
                                    this.dispatch(Action::InstallUpdate);
                                    cx.notify();
                                }
                            }))
                            .child(icon("update").text_color(rgb(theme::ON_ACCENT))),
                    );
                }
                d.child(
                    div()
                        .mb_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(theme::PANEL))
                        .border_1()
                        .border_color(rgb(theme::BORDER))
                        .child(badge(format!("Nueva versión {version}"), Tone::Accent))
                        .child(caption(if busy {
                            self.state.update.status.clone()
                        } else {
                            "Se instala en un minuto y Nexora se reinicia sola".into()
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
            .child(div().flex_shrink_0().pt_2().child(status))
    }
}
