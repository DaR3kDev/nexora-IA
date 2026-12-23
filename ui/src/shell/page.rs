//! The head of a page: its name, its parts as tabs and what can be done on all of it.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, rgb, transparent_black,
};

use crate::parts::theme;
use crate::parts::widgets::{Reachable, button, caption};
use crate::shell::window::{MainWindow, Tab};
use crate::state::Action;

/// Height of the head, the same as the brand's in the navigation bar.
pub const HEAD: f32 = 56.;

impl MainWindow {
    /// The parts of the page and the one on screen.
    fn page_parts(&self) -> Option<([&'static str; 2], usize)> {
        match self.tab {
            Tab::Social => Some((["Publicar", "Cuentas"], self.social_page)),
            Tab::Providers => Some((["Elegir IA", "Uso"], self.ai_page)),
            _ => None,
        }
    }

    fn show_part(&mut self, part: usize, cx: &mut Context<Self>) {
        if self.tab == Tab::Providers {
            self.show_usage(part, cx);
        } else {
            self.social_page = part;
            self.pane = 0;
            cx.notify();
        }
    }

    fn page_tabs(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (names, shown) = self.page_parts()?;
        let tabs = names.into_iter().enumerate().map(|(i, label)| {
            let active = i == shown;
            div()
                .id(ElementId::NamedInteger("part".into(), i as u64))
                .relative()
                .h_full()
                .flex()
                .items_center()
                .px_3()
                .border_1()
                .border_color(transparent_black())
                .reachable()
                .text_sm()
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                .hover(|s| s.text_color(rgb(theme::TEXT)))
                .on_click(cx.listener(move |this, _, _, cx| this.show_part(i, cx)))
                .child(label)
                .when(active, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left_3()
                            .right_3()
                            .bottom_0()
                            .h(px(2.))
                            .bg(rgb(theme::ACCENT)),
                    )
                })
        });
        Some(div().h_full().flex_shrink_0().flex().children(tabs))
    }

    fn page_tools(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.tab {
            Tab::Assistant if !self.state.assistant.messages.is_empty() => Some(
                button(
                    "new-chat",
                    "Nueva conversación",
                    false,
                    !self.state.assistant.thinking,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::AssistantClear);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            ),
            Tab::History if !self.state.history.clips.is_empty() => Some(
                div()
                    .w(px(if self.screen.width < 760. { 200. } else { 320. }))
                    .child(self.history_input.clone())
                    .into_any_element(),
            ),
            Tab::Setup => Some(
                button(
                    "detect",
                    "Volver a revisar",
                    false,
                    !self.state.setup.busy && !self.state.studio.running,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::Detect);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            ),
            _ => None,
        }
    }

    pub(crate) fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let tabs = self.page_tabs(cx);
        let tools = self.page_tools(cx);
        // With tabs, they already say what the page is for.
        let about = tabs.is_none() && self.screen.width >= 900.;
        div()
            .flex_shrink_0()
            .h(px(HEAD))
            .flex()
            .items_center()
            .gap_3()
            .px(px(self.screen.padding()))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_lg()
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.tab.title()),
            )
            .children(tabs)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(about, |d| d.child(caption(self.tab.subtitle()).truncate())),
            )
            .children(tools)
    }
}
