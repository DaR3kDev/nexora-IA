//! "Asistente" page: a chat with an AI agent that can operate the app for the user.

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, relative, rgb,
};

use crate::state::{Action, QUICK_PROMPTS, Role};
use crate::theme::{self, Tone};
use crate::widgets::{badge, banner, button, caption, dot};
use crate::window::{MainWindow, Tab};

impl MainWindow {
    pub(crate) fn send_to_assistant(
        &mut self,
        text: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.trim().to_string();
        if text.is_empty() || self.state.assistant.thinking {
            return;
        }
        self.assistant_input
            .update(cx, |input, cx| input.clear(window, cx));
        self.dispatch(Action::AssistantSend(text));
        cx.notify();
    }

    /// Welcome screen with suggestion cards, shown before the first message.
    fn assistant_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let cards = QUICK_PROMPTS.iter().enumerate().map(|(i, prompt)| {
            div()
                .id(ElementId::NamedInteger("quick".into(), i as u64))
                .w(relative(0.48))
                .p_3()
                .rounded_lg()
                .bg(rgb(theme::PANEL))
                .border_1()
                .border_color(rgb(theme::BORDER))
                .text_sm()
                .cursor_pointer()
                .hover(|s| s.border_color(rgb(theme::ACCENT)).bg(rgb(theme::RAISED)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.send_to_assistant(prompt.to_string(), window, cx)
                }))
                .child(*prompt)
        });
        div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_4()
            .px_6()
            .child(
                div()
                    .size(px(48.))
                    .rounded_xl()
                    .bg(rgb(theme::ACCENT_SOFT))
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme::ACCENT_HOVER))
                    .child("N"),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("¿Qué quieres crear hoy?"),
            )
            .child(
                div()
                    .max_w(px(520.))
                    .text_sm()
                    .text_color(rgb(theme::MUTED))
                    .text_center()
                    .child(
                        "Puedo buscar tus videos, elegir el formato, generar los clips y explicarte \
                         cualquier error. Escribe con tus palabras o prueba una de estas ideas:",
                    ),
            )
            .child(
                div()
                    .max_w(px(640.))
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .children(cards),
            )
            .into_any_element()
    }

    fn assistant_messages(&self) -> AnyElement {
        let a = &self.state.assistant;
        let mut list = div()
            .id("chat")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_4()
            .overflow_y_scroll()
            .track_scroll(&self.chat_scroll);
        for m in &a.messages {
            list = list.child(match m.role {
                Role::User => div().flex().justify_end().child(
                    div()
                        .max_w(relative(0.78))
                        .px_4()
                        .py_2()
                        .rounded_xl()
                        .bg(rgb(theme::ACCENT))
                        .text_color(rgb(0xffffff))
                        .text_sm()
                        .child(m.text.clone()),
                ),
                Role::Assistant => div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(28.))
                            .rounded_lg()
                            .bg(rgb(theme::ACCENT_SOFT))
                            .flex()
                            .justify_center()
                            .items_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(theme::ACCENT_HOVER))
                            .child("N"),
                    )
                    .child(
                        div()
                            .max_w(relative(0.82))
                            .px_4()
                            .py_2()
                            .rounded_xl()
                            .bg(rgb(theme::PANEL))
                            .border_1()
                            .border_color(rgb(theme::BORDER))
                            .text_sm()
                            .child(m.text.clone()),
                    ),
                Role::Tool => div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(40.))
                    .child(dot(Tone::Accent))
                    .child(caption(m.text.clone())),
                Role::Error => div().pl(px(40.)).child(banner(
                    Tone::Error,
                    "No se pudo completar",
                    m.text.clone(),
                )),
            });
        }
        if a.thinking {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(40.))
                    .child(dot(Tone::Accent))
                    .child(caption("Pensando…")),
            );
        }
        list.into_any_element()
    }

    pub(crate) fn render_assistant(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let thinking = self.state.assistant.thinking;
        let empty = self.state.assistant.messages.is_empty() && !thinking;
        let provider = self.state.assistant.provider_label.clone();

        let toolbar = div()
            .flex()
            .items_center()
            .gap_2()
            .child(caption("IA en uso:"))
            .child(badge(
                if provider.is_empty() {
                    "…".to_string()
                } else {
                    provider
                },
                Tone::Accent,
            ))
            .child(
                div()
                    .id("change-ai")
                    .text_xs()
                    .text_color(rgb(theme::ACCENT_HOVER))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tab = Tab::Providers;
                        cx.notify();
                    }))
                    .child("Cambiar"),
            )
            .child(div().flex_1())
            .when(!empty, |d| {
                d.child(button(
                    "new-chat",
                    "Nueva conversación",
                    false,
                    !thinking,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::AssistantClear);
                        cx.notify();
                    }),
                ))
            });

        let body = if empty {
            self.assistant_welcome(cx)
        } else {
            self.assistant_messages()
        };

        let composer = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .rounded_xl()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .child(div().flex_1().child(self.assistant_input.clone()))
            .child(if thinking {
                button(
                    "stop",
                    "Detener",
                    false,
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::AssistantStop);
                        cx.notify();
                    }),
                )
                .into_any_element()
            } else {
                button(
                    "send",
                    "Enviar",
                    true,
                    true,
                    cx.listener(|this, _, window, cx| {
                        let text = this.assistant_input.read(cx).text();
                        this.send_to_assistant(text, window, cx);
                    }),
                )
                .into_any_element()
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .bg(rgb(theme::SIDEBAR))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .child(body),
            )
            .child(composer)
            .child(caption(
                "Con la IA local (Ollama) todo queda en tu equipo. Con una IA en la nube, tus mensajes \
                 se envían a ese servicio.",
            ))
    }
}
