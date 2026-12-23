//! Notices at the top right of the window, over any page: how something ended, and the
//! button that solves it. What went well leaves on its own; a failure, or something the
//! user has to do, stays until it is closed.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, ClipboardItem, Context, ElementId, IntoElement,
    ParentElement, Styled, div, ease_out_quint, prelude::*, px, rgb, transparent_black,
};

use crate::pages::studio::work::WorkTab;
use crate::parts::icons::icon;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{Reachable, button, heading, quiet_button};
use crate::shell::window::{MainWindow, Tab};
use crate::state::{AppState, Place, Toast, ToastButton, ToastKind};

/// At most this many at once; the oldest leave first.
const SHOWN: usize = 3;
const WIDTH: f32 = 360.;
/// Characters of the text, about five lines.
const LONGEST: usize = 200;
const RISE: Duration = Duration::from_millis(180);

/// The start of a long error. The whole one can be copied.
fn shorten(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.into(),
    }
}

impl ToastKind {
    fn look(self) -> (&'static str, Tone) {
        match self {
            ToastKind::Done => ("done", Tone::Ok),
            ToastKind::Info => ("info", Tone::Neutral),
            ToastKind::Need => ("need", Tone::Warn),
            ToastKind::Failed => ("failed", Tone::Error),
        }
    }
}

impl Toast {
    /// How long it stays; `None` until it is closed.
    fn life(&self) -> Option<Duration> {
        match (self.kind, &self.button) {
            (ToastKind::Need | ToastKind::Failed, _) => None,
            (_, Some(_)) => Some(Duration::from_secs(9)),
            _ => Some(Duration::from_secs(5)),
        }
    }
}

impl AppState {
    /// Shows a notice. The same one twice is shown once, as new.
    pub fn toast(&mut self, mut toast: Toast) {
        self.toasts
            .retain(|t| (&t.title, &t.text) != (&toast.title, &toast.text));
        self.last_toast += 1;
        toast.id = self.last_toast;
        self.toasts.push(toast);
        while self.toasts.len() > SHOWN {
            // What only informs makes room for what waits for the user.
            let first = self.toasts[..SHOWN]
                .iter()
                .position(|t| t.life().is_some())
                .unwrap_or(0);
            self.toasts.remove(first);
        }
    }
}

impl MainWindow {
    fn is_at(&self, place: Place) -> bool {
        match place {
            Place::Assistant => self.tab == Tab::Assistant,
            Place::Clips => self.tab == Tab::Studio,
            Place::Social => self.tab == Tab::Social && self.social_page == 0,
            Place::Setup => self.tab == Tab::Setup,
            Place::Ai => self.tab == Tab::Providers && self.ai_page == 0,
            Place::Usage => self.tab == Tab::Providers && self.ai_page == 1,
        }
    }

    fn visit(&mut self, place: Place, cx: &mut Context<Self>) {
        match place {
            Place::Assistant => self.go_to(Tab::Assistant, cx),
            Place::Clips => {
                self.go_to(Tab::Studio, cx);
                self.work_tab = WorkTab::Clips;
            }
            Place::Social => {
                self.social_page = 0;
                self.go_to(Tab::Social, cx);
            }
            Place::Setup => self.go_to(Tab::Setup, cx),
            Place::Ai => {
                self.go_to(Tab::Providers, cx);
                self.show_usage(0, cx);
            }
            Place::Usage => self.open_usage(cx),
        }
    }

    pub(crate) fn close_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.state.toasts.retain(|t| t.id != id);
        self.toasts_held = false;
        cx.notify();
    }

    /// Escape closes the newest one.
    pub(crate) fn close_last_toast(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.state.toasts.last().map(|t| t.id) {
            self.close_toast(id, cx);
        }
    }

    /// Starts the time of the new ones. It waits while the pointer is over them.
    fn time_toasts(&mut self, cx: &mut Context<Self>) {
        let seen = std::mem::replace(&mut self.toasts_timed, self.state.last_toast);
        for toast in self.state.toasts.iter().filter(|t| t.id > seen) {
            let (id, Some(mut life)) = (toast.id, toast.life()) else {
                continue;
            };
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(life).await;
                    let wait = this.update(cx, |this, cx| {
                        if !this.toasts_held {
                            this.state.toasts.retain(|t| t.id != id);
                            cx.notify();
                        }
                        this.toasts_held
                    });
                    if !wait.unwrap_or(false) {
                        break;
                    }
                    life = Duration::from_secs(2);
                }
            })
            .detach();
        }
    }

    pub(crate) fn render_toasts(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.time_toasts(cx);
        if self.state.toasts.is_empty() {
            return None;
        }
        let shown: Vec<_> = self
            .state
            .toasts
            .iter()
            .map(|t| self.render_toast(t, cx))
            .collect();
        Some(
            div()
                .id("toasts")
                .absolute()
                .top_4()
                .right_4()
                .w(px(WIDTH))
                .flex()
                .flex_col()
                .gap_2()
                .on_hover(cx.listener(|this, over: &bool, _, _| this.toasts_held = *over))
                .children(shown)
                .into_any_element(),
        )
    }

    fn render_toast(&self, toast: &Toast, cx: &mut Context<Self>) -> AnyElement {
        let id = toast.id;
        let named = |name: &'static str| ElementId::NamedInteger(name.into(), id);
        let (drawing, tone) = toast.kind.look();
        // A button that leads to the page on screen would do nothing.
        let action = toast
            .button
            .clone()
            .filter(|(_, what)| !matches!(what, ToastButton::Go(place) if self.is_at(*place)));
        let copy = toast.kind == ToastKind::Failed && !toast.text.is_empty();
        let details = format!("{}\n{}", toast.title, toast.text);
        let buttons = (action.is_some() || copy).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .pt_2()
                // Alone, its text lines up with the rest.
                .when(action.is_none(), |d| d.ml(px(-13.)))
                .when_some(action, |d, (label, what)| {
                    d.child(button(
                        named("toast-do"),
                        label,
                        false,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            this.close_toast(id, cx);
                            match what.clone() {
                                ToastButton::Do(action) => this.dispatch(action),
                                ToastButton::Go(place) => this.visit(place, cx),
                            }
                        }),
                    ))
                })
                .when(copy, |d| {
                    d.child(quiet_button(
                        named("toast-copy"),
                        "Copiar detalle",
                        cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(details.clone()));
                        }),
                    ))
                })
        });
        div()
            .id(named("toast"))
            .occlude()
            .relative()
            .flex()
            .items_start()
            .gap_3()
            .p_3()
            .rounded_lg()
            .bg(rgb(theme::RAISED))
            .border_1()
            .border_color(rgb(theme::HOVER))
            .shadow_lg()
            .child(icon(drawing).mt(px(1.)).text_color(rgb(tone.color())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(heading(toast.title.clone()))
                    .when(!toast.text.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::MUTED))
                                .child(shorten(&toast.text)),
                        )
                    })
                    .children(buttons),
            )
            .child(
                div()
                    .id(named("toast-close"))
                    .flex_shrink_0()
                    .size(px(24.))
                    .flex()
                    .justify_center()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(transparent_black())
                    .reachable()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .tooltip(crate::parts::icons::tooltip("Cerrar · Esc"))
                    .on_click(cx.listener(move |this, _, _, cx| this.close_toast(id, cx)))
                    .child(icon("close").size(px(14.)).text_color(rgb(theme::MUTED))),
            )
            .with_animation(
                named("toast-in"),
                Animation::new(RISE).with_easing(ease_out_quint()),
                |toast, t| toast.opacity(t).top(px(-8. * (1. - t))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_notice_is_shown_once() {
        let mut state = AppState::default();
        state.toast(Toast::done("Guardado"));
        state.toast(Toast::done("Guardado"));
        assert_eq!(state.toasts.len(), 1);
        // As new: its time starts again.
        assert_eq!(state.toasts[0].id, 2);
    }

    #[test]
    fn what_waits_for_the_user_is_kept() {
        let mut state = AppState::default();
        state.toast(Toast::failed("Fallo"));
        for n in 0..5 {
            state.toast(Toast::done(format!("Listo {n}")));
        }
        assert_eq!(state.toasts.len(), SHOWN);
        assert_eq!(state.toasts[0].title, "Fallo");
        // Even when all of them wait, the last one is seen.
        for n in 0..5 {
            state.toast(Toast::need(format!("Falta {n}")));
        }
        assert_eq!(state.toasts.len(), SHOWN);
        assert_eq!(state.toasts.last().unwrap().title, "Falta 4");
    }

    #[test]
    fn long_errors_are_cut_between_letters() {
        assert_eq!(shorten("corto"), "corto");
        let cut = shorten(&"ñ".repeat(500));
        assert_eq!(cut.chars().count(), LONGEST + 1);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn only_good_news_leave_on_their_own() {
        assert!(Toast::done("a").life().is_some());
        assert!(Toast::info("a").life().is_some());
        assert!(Toast::need("a").life().is_none());
        assert!(Toast::failed("a").life().is_none());
        let with_button = Toast::done("a").go("Ver", Place::Clips);
        assert!(with_button.life() > Toast::done("a").life());
    }
}
