//! "Equipo y modelos" page: detected hardware, tools and models, and one-click install.

use gpui::{
    Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
};

use crate::state::Action;
use crate::theme::{self, Tone};
use crate::widgets::{badge, banner, button, caption, card, progress_bar, section};
use crate::window::MainWindow;

/// "CPU: AMD Ryzen…" → ("CPU", "AMD Ryzen…").
fn split_line(line: &str) -> (String, String) {
    match line.split_once(": ") {
        Some((label, value)) => (label.to_string(), value.to_string()),
        None => (String::new(), line.to_string()),
    }
}

impl MainWindow {
    pub(crate) fn render_setup(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state.setup;
        let idle = !s.busy && !self.state.studio.running;
        let missing = s.tools.iter().filter(|t| !t.ok).count();

        // ---- Summary banner with the main action.
        let summary = if s.tools.is_empty() {
            banner(
                Tone::Neutral,
                "Revisando tu equipo…",
                "En unos segundos verás qué hay instalado.",
            )
        } else if missing == 0 {
            banner(
                Tone::Ok,
                "Todo listo",
                "Tienes todo lo necesario. Ve al Asistente o a «Crear clips» para empezar.",
            )
        } else {
            banner(
                Tone::Warn,
                if missing == 1 {
                    "Falta 1 cosa".to_string()
                } else {
                    format!("Faltan {missing} cosas")
                },
                "Pulsa «Instalar todo lo que falta»: Nexora instala lo que puede por sí sola \
                 y te lleva a la página de descarga de lo demás.",
            )
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(button(
                "install-all",
                "Instalar todo lo que falta",
                true,
                idle && missing > 0,
                cx.listener(|this, _, _, cx| {
                    this.dispatch(Action::InstallAll);
                    cx.notify();
                }),
            ))
            .child(button(
                "detect",
                "Volver a revisar",
                false,
                idle,
                cx.listener(|this, _, _, cx| {
                    this.dispatch(Action::Detect);
                    cx.notify();
                }),
            ))
            .child(div().flex_1())
            .child(button(
                "models",
                "Carpeta de modelos",
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.dispatch(Action::OpenModels);
                    cx.notify();
                }),
            ))
            .child(button(
                "logs",
                "Ver registros",
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.dispatch(Action::OpenLogs);
                    cx.notify();
                }),
            ));
        let progress = div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!s.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(s.status.clone()),
                )
            })
            .when(s.busy, |d| d.child(progress_bar(s.progress)));

        // ---- Tools list.
        let rows = s.tools.iter().enumerate().map(|(i, tool)| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .py_3()
                .when(i > 0, |d| d.border_t_1().border_color(rgb(theme::BORDER)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(tool.name.clone()),
                        )
                        .child(caption(tool.detail.clone())),
                )
                .child(if tool.ok {
                    badge("Listo", Tone::Ok).into_any_element()
                } else {
                    badge("Falta", Tone::Warn).into_any_element()
                })
                .when_some(tool.fix.clone().filter(|_| !tool.ok), |d, label| {
                    d.child(button(
                        ElementId::NamedInteger("fix".into(), i as u64),
                        label,
                        false,
                        idle,
                        cx.listener(move |this, _, _, cx| {
                            this.dispatch(Action::FixTool(i));
                            cx.notify();
                        }),
                    ))
                })
        });
        let tools = section("Herramientas y modelos").child(div().flex().flex_col().children(rows));

        // ---- Hardware tiles.
        let tiles = s.hardware.iter().map(|line| {
            let (label, value) = split_line(line);
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w(px(200.))
                .flex_1()
                .p_3()
                .rounded_lg()
                .bg(rgb(theme::RAISED))
                .child(caption(label))
                .child(div().text_sm().child(value))
        });
        let tier = s.profile.split('|').map(str::trim).collect::<Vec<_>>();
        let hardware = card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Tu equipo"),
                    )
                    .when_some(tier.first().filter(|t| !t.is_empty()), |d, t| {
                        d.child(badge(t.to_string(), Tone::Accent))
                    }),
            )
            .child(div().flex().flex_wrap().gap_2().children(tiles))
            .when(tier.len() > 1, |d| {
                d.child(caption(format!(
                    "Configuración automática: {}",
                    tier[1..].join(" · ")
                )))
            })
            .child(caption(
                "Whisper (transcripción) y la IA local se ejecutan en tu equipo. Se usa CUDA en \
                 NVIDIA, ROCm/Vulkan en AMD, Vulkan/Quick Sync en Intel y Metal en Apple; si no, la CPU.",
            ));

        let u = &self.state.update;
        let update = card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Nexora"),
                    )
                    .child(badge(format!("Versión {}", u.current), Tone::Neutral))
                    .when_some(u.available.clone(), |d, v| {
                        d.child(badge(format!("Nueva: {v}"), Tone::Accent))
                    }),
            )
            .when(!u.notes.is_empty(), |d| d.child(caption(u.notes.clone())))
            .when(!u.status.is_empty(), |d| {
                d.child(div().text_sm().text_color(rgb(theme::MUTED)).child(u.status.clone()))
            })
            .when(u.busy && u.progress > 0.0, |d| d.child(progress_bar(u.progress)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(u.available.is_some(), |d| {
                        d.child(button(
                            "install-update",
                            "Actualizar ahora",
                            true,
                            !u.busy,
                            cx.listener(|this, _, _, cx| {
                                this.dispatch(Action::InstallUpdate);
                                cx.notify();
                            }),
                        ))
                    })
                    .child(button(
                        "check-update",
                        "Buscar actualizaciones",
                        false,
                        !u.busy,
                        cx.listener(|this, _, _, cx| {
                            this.dispatch(Action::CheckUpdate);
                            cx.notify();
                        }),
                    )),
            )
            .child(caption(
                "La actualización reemplaza la aplicación completa por la nueva versión, comprueba \
                 que el archivo descargado es auténtico y reinicia Nexora. Tus ajustes, modelos y tokens se conservan.",
            ));

        div()
            .id("setup")
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .child(summary)
            .child(actions)
            .child(progress)
            .child(tools)
            .child(hardware)
            .child(update)
    }
}
