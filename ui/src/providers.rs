//! "IA" page: choose the AI (local Llama through Ollama/llama.cpp, or cloud services with a token).

use gpui::{
    Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
};

use crate::state::Action;
use crate::theme::{self, Tone};
use crate::widgets::{badge, button, caption, checkbox, section};
use crate::window::MainWindow;

impl MainWindow {
    /// Loads the selected provider's values into the editor fields.
    pub(crate) fn load_provider_editor(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self
            .state
            .providers
            .items
            .get(self.state.providers.selected)
            .cloned()
        else {
            return;
        };
        self.key_input.update(cx, |i, cx| i.set_text("", cx));
        self.model_input
            .update(cx, |i, cx| i.set_text(item.model.clone(), cx));
        self.url_input
            .update(cx, |i, cx| i.set_text(item.base_url.clone(), cx));
        self.editor_loaded_for = Some(self.state.providers.selected);
    }

    pub(crate) fn render_providers(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.editor_loaded_for != Some(self.state.providers.selected)
            && !self.state.providers.items.is_empty()
        {
            self.load_provider_editor(cx);
        }
        let p = &self.state.providers;
        let busy = p.busy;

        let list = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(p.items.iter().enumerate().map(|(i, item)| {
                let selected = i == p.selected;
                let active = i == p.active;
                let ready = !item.needs_key || !item.key_hint.is_empty();
                div()
                    .id(ElementId::NamedInteger("provider".into(), i as u64))
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .bg(rgb(if selected {
                        theme::ACCENT_SOFT
                    } else {
                        theme::PANEL
                    }))
                    .border_1()
                    .border_color(rgb(if selected {
                        theme::ACCENT
                    } else {
                        theme::BORDER
                    }))
                    .hover(|s| s.border_color(rgb(theme::HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.providers.selected = i;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(item.name.clone()),
                            )
                            .when(active, |d| d.child(badge("En uso", Tone::Accent))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(badge(
                                if item.local {
                                    "Local · gratis"
                                } else {
                                    "Nube"
                                },
                                if item.local { Tone::Ok } else { Tone::Neutral },
                            ))
                            .when(!ready, |d| d.child(badge("Falta el token", Tone::Warn))),
                    )
            }));

        let item = p.items.get(p.selected).cloned();
        let editor = match item {
            None => section("IA").child(caption("Cargando…")),
            Some(item) => {
                let index = p.selected;
                let mut s = section(item.name.clone())
                    .child(div().text_sm().child(item.description.clone()));
                if item.needs_key {
                    let hint = if item.key_hint.is_empty() {
                        "Aún no hay token guardado.".to_string()
                    } else {
                        format!(
                            "Token guardado de forma segura en el sistema: {}",
                            item.key_hint
                        )
                    };
                    s = s
                        .child(caption("Token (API key) — pégalo y pulsa Guardar"))
                        .child(self.key_input.clone())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().child(caption(hint)))
                                .when(!item.key_url.is_empty(), |d| {
                                    let url = item.key_url.clone();
                                    d.child(button(
                                        "get-key",
                                        "Conseguir un token",
                                        false,
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.dispatch(Action::OpenUrl(url.clone()));
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when(!item.key_hint.is_empty(), |d| {
                                    d.child(button(
                                        "delete-key",
                                        "Borrar token",
                                        false,
                                        !busy,
                                        cx.listener(move |this, _, _, cx| {
                                            this.dispatch(Action::DeleteKey(index));
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        );
                }
                s = s
                    .child(caption(format!(
                        "Modelo (vacío = {})",
                        item.model_placeholder
                    )))
                    .child(self.model_input.clone());
                if item.id == "ollama" {
                    s = s
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(caption("Modelos instalados en Ollama (clic para elegir):"))
                                .child(button(
                                    "refresh-ollama",
                                    "Actualizar",
                                    false,
                                    !busy,
                                    cx.listener(|this, _, _, cx| {
                                        this.dispatch(Action::RefreshOllamaModels);
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(div().flex().flex_wrap().gap_1().children(
                            p.ollama_models.iter().enumerate().map(|(n, m)| {
                                let name = m.clone();
                                div()
                                    .id(ElementId::NamedInteger("ollama-model".into(), n as u64))
                                    .px_2()
                                    .py_1()
                                    .rounded_full()
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(rgb(theme::RAISED))
                                    .hover(|s| s.bg(rgb(theme::BORDER)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let name = name.clone();
                                        this.model_input.update(cx, |i, cx| i.set_text(name, cx));
                                    }))
                                    .child(m.clone())
                            }),
                        ));
                }
                if item.url_editable {
                    s = s
                        .child(caption(
                            "Dirección del servidor (API compatible con OpenAI)",
                        ))
                        .child(self.url_input.clone());
                }
                s.child(
                    div()
                        .flex()
                        .gap_2()
                        .pt_1()
                        .child(button(
                            "save-provider",
                            "Guardar",
                            false,
                            !busy,
                            cx.listener(move |this, _, window, cx| {
                                let key = this.key_input.read(cx).text();
                                let model = this.model_input.read(cx).text();
                                let base_url = this.url_input.read(cx).text();
                                this.key_input.update(cx, |i, cx| i.clear(window, cx));
                                let key = (!key.trim().is_empty()).then(|| key.trim().to_string());
                                this.dispatch(Action::SaveProvider {
                                    index,
                                    key,
                                    model,
                                    base_url,
                                });
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "test-provider",
                            "Probar conexión",
                            false,
                            !busy,
                            cx.listener(move |this, _, _, cx| {
                                this.dispatch(Action::TestProvider(index));
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "use-provider",
                            if index == p.active {
                                "En uso"
                            } else {
                                "Usar esta IA"
                            },
                            true,
                            !busy && index != p.active,
                            cx.listener(move |this, _, _, cx| {
                                this.dispatch(Action::UseProvider(index));
                                cx.notify();
                            }),
                        )),
                )
            }
        };

        let auto_help = p.auto_help;
        let right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(editor)
            .child(div().text_sm().child(p.status.clone()))
            .child(checkbox("auto-help", "Si algo falla, que el asistente me explique qué pasó y cómo arreglarlo", auto_help, true, {
                let view = cx.entity();
                move |value, _, cx| {
                    view.update(cx, |this, cx| {
                        this.dispatch(Action::SetAutoHelp(value));
                        cx.notify();
                    })
                }
            }))
            .child(caption(
                "La IA elegida se usa en el asistente y para escoger los mejores momentos de tus videos. \
                 Los tokens se guardan en el almacén seguro del sistema (Administrador de credenciales, Llavero o Secret Service), nunca en archivos.",
            ));

        div()
            .id("providers")
            .size_full()
            .flex()
            .gap_4()
            .overflow_y_scroll()
            .child(
                div()
                    .w(px(300.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(caption("Elige una IA"))
                    .child(list),
            )
            .child(right)
    }
}
