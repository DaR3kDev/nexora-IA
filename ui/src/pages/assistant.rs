//! "Asistente" page: a chat with an AI agent that can operate the app for the user.

use gpui::{
    AnyElement, Context, ElementId, Focusable, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, relative, rems, rgb, transparent_black,
};

use crate::parts::icons::{icon, tooltip};
use crate::parts::markdown::markdown;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    Reachable, banner, button, button_with_key, caption, dot, mark, quiet_button,
};
use crate::shell::window::{MainWindow, Tab};
use crate::state::{Action, QUICK_PROMPTS, Role};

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
        let field = self.assistant_input.focus_handle(cx);
        window.focus(&field, cx);
        self.dispatch(Action::AssistantSend(text));
        cx.notify();
    }

    /// What can be asked, shown before the first message.
    fn assistant_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        const ICONS: [&str; 4] = ["setup", "clips", "info", "clock"];
        let rows = QUICK_PROMPTS.iter().enumerate().map(|(i, prompt)| {
            div()
                .id(ElementId::NamedInteger("quick".into(), i as u64))
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_3()
                .rounded_md()
                .border_1()
                .border_color(transparent_black())
                .text_sm()
                .reachable()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(theme::RAISED)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.send_to_assistant(prompt.to_string(), window, cx)
                }))
                .child(icon(ICONS[i % ICONS.len()]).text_color(rgb(theme::MUTED)))
                .child(div().flex_1().min_w_0().child(*prompt))
        });
        let welcome = div()
            .flex_shrink_0()
            .my_auto()
            .flex()
            .flex_col()
            .py_4()
            .child(
                div()
                    .px_3()
                    .text_2xl()
                    .font_weight(FontWeight::MEDIUM)
                    .child("Cuéntame qué clips necesitas"),
            )
            .child(
                div()
                    .px_3()
                    .pt_2()
                    .pb_5()
                    .max_w(rems(35.))
                    .text_sm()
                    .text_color(rgb(theme::MUTED))
                    .child(
                        "Puedo buscar tus videos, elegir el formato, generar los clips y explicarte \
                         cualquier error. Escribe con tus palabras o empieza por una de estas:",
                    ),
            )
            .children(rows);
        div()
            .id("welcome")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(welcome)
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
            .gap_4()
            .py_4()
            .overflow_y_scroll()
            .track_scroll(&self.chat_scroll);
        for (n, m) in a.messages.iter().enumerate() {
            list = list.child(match m.role {
                Role::User => div().flex().justify_end().child(
                    div()
                        .max_w(relative(0.78))
                        .px_4()
                        .py_2()
                        .rounded_xl()
                        .bg(rgb(theme::RAISED))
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
                            .mt_1()
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(mark(20.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py_2()
                            .text_sm()
                            .child(markdown(("answer", n), &m.text)),
                    ),
                Role::Tool => div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl(px(40.))
                    .child(dot(Tone::Neutral))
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

        // "Llama local (Ollama) · qwen2.5:7b": here the model is enough.
        let model = match provider.rsplit(" · ").next() {
            Some(model) if !model.is_empty() => model.to_string(),
            _ => "Elegir IA".into(),
        };

        let body = if empty {
            self.assistant_welcome(cx)
        } else {
            self.assistant_messages()
        };

        let send = if thinking {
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
            button_with_key(
                "send",
                "Enviar",
                Some("Enter"),
                true,
                true,
                cx.listener(|this, _, window, cx| {
                    let text = this.assistant_input.read(cx).text();
                    this.send_to_assistant(text, window, cx);
                }),
            )
            .into_any_element()
        };
        // Which AI answers is part of what is being sent.
        let composer = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_xl()
            .bg(rgb(theme::RAISED))
            .border_1()
            .border_color(rgb(theme::HOVER))
            .child(self.assistant_input.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("change-ai")
                            .min_w_0()
                            .h(gpui::rems(theme::CONTROL_HEIGHT / 16.))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(transparent_black())
                            .reachable()
                            .text_sm()
                            .text_color(rgb(theme::MUTED))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.go_to(Tab::Providers, cx);
                                this.show_usage(0, cx);
                            }))
                            .tooltip(tooltip(format!("{provider}. Pulsa para cambiar de IA")))
                            .child(icon("ai").size(px(16.)).text_color(rgb(theme::MUTED)))
                            .child(div().min_w_0().truncate().child(model)),
                    )
                    .child(quiet_button(
                        "see-usage",
                        "Ver uso",
                        cx.listener(|this, _, _, cx| this.open_usage(cx)),
                    ))
                    .child(div().flex_1())
                    .child(send),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .px(px(self.screen.padding()))
            .pb_4()
            .child(
                div()
                    .size_full()
                    .max_w(rems(47.5))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().flex_1().min_h_0().flex().flex_col().child(body))
                    .child(composer)
                    .when(!self.screen.short(), |d| {
                        d.child(
                            caption(
                                "Con la IA local (Ollama) todo queda en tu equipo. Con una IA en la nube, \
                                 tus mensajes se envían a ese servicio.",
                            )
                            .px_3(),
                        )
                    }),
            )
    }
}
