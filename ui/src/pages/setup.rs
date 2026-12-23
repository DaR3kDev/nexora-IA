//! "Equipo y modelos" page: detected hardware, tools and models, and one-click install.

use gpui::{
    Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
};

use crate::parts::download::{Download, Stage, download_row};
use crate::parts::markdown::markdown;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    badge, block, button, caption, card, danger_button, divided, heading, section,
};
use crate::shell::layout::Side;
use crate::shell::window::MainWindow;
use crate::state::{Action, ToolItem};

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

        // ---- How it is, with the main action.
        let (title, text) = if s.tools.is_empty() {
            (
                "Revisando tu equipo…".to_string(),
                "En unos segundos verás qué hay instalado",
            )
        } else if missing == 0 {
            (
                "Todo listo".to_string(),
                "Tienes todo lo necesario. Ve al Asistente o a «Crear clips» para empezar.",
            )
        } else {
            (
                match missing {
                    1 => "Falta 1 cosa".to_string(),
                    n => format!("Faltan {n} cosas"),
                },
                if s.steps.is_empty() {
                    "Nexora instala lo que puede por sí sola y te lleva a la página de descarga de lo demás"
                } else {
                    "Se están instalando. Puedes seguir usando Nexora mientras tanto."
                },
            )
        };
        let summary = div()
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w(px(260.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(div().text_sm().text_color(rgb(theme::MUTED)).child(text)),
            )
            .when(missing > 0, |d| {
                d.child(button(
                    "install-all",
                    "Instalar lo que falta",
                    true,
                    idle,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::InstallAll);
                        cx.notify();
                    }),
                ))
            });
        let folders = div()
            .flex()
            .flex_wrap()
            .gap_2()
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
        let count = s.steps.len();
        let ended = |d: &&Download| matches!(d.stage, Stage::Done | Stage::Stopped);
        let current = (s.steps.iter().filter(ended).count() + 1).min(count);
        let progress = if count == 0 {
            caption(s.status.clone())
        } else {
            card()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_1().child(heading(if count == 1 {
                            "Descargando".to_string()
                        } else {
                            format!("Descargando {current} de {count}")
                        })))
                        .child(danger_button(
                            "setup-cancel",
                            "Cancelar",
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.dispatch(Action::SetupCancel);
                                cx.notify();
                            }),
                        )),
                )
                .children(s.steps.iter().map(download_row))
        };

        // ---- Tools list.
        let step = |tool: &ToolItem, stage: Stage| {
            s.steps
                .iter()
                .any(|d| d.name == tool.name && d.stage == stage)
        };
        let pairs = self.screen.main(0.4) >= 1000.;
        let first = if pairs { 2 } else { 1 };
        // What is missing goes first; each one keeps its place in the list of the logic.
        let mut tools: Vec<_> = s.tools.iter().enumerate().collect();
        tools.sort_by_key(|(_, tool)| tool.ok);
        let rows = tools.into_iter().enumerate().map(|(place, (i, tool))| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .py_3()
                .min_w_0()
                .when(place >= first, |d| {
                    d.border_t_1().border_color(rgb(theme::BORDER))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_sm().child(tool.name.clone()))
                        .child(caption(tool.detail.clone()).truncate()),
                )
                .child(if tool.ok || step(tool, Stage::Done) {
                    badge("Listo", Tone::Ok).into_any_element()
                } else if step(tool, Stage::Working) {
                    badge("Descargando", Tone::Accent).into_any_element()
                } else if step(tool, Stage::Waiting) {
                    badge("En espera", Tone::Neutral).into_any_element()
                } else {
                    badge("Falta", Tone::Warn).into_any_element()
                })
                .when_some(
                    tool.fix
                        .clone()
                        .filter(|_| !tool.ok && !step(tool, Stage::Done)),
                    |d, label| {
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
                    },
                )
        });
        let tools = div()
            .flex_shrink_0()
            .grid()
            .grid_cols(first as u16)
            .gap_x_8()
            .children(rows);

        // ---- Hardware.
        let parts = s.hardware.iter().map(|line| {
            let (label, value) = split_line(line);
            div()
                .flex()
                .gap_3()
                .child(caption(label).w(px(96.)).flex_shrink_0().pt(px(2.)))
                .child(div().flex_1().min_w_0().text_sm().child(value))
        });
        let tier = s.profile.split('|').map(str::trim).collect::<Vec<_>>();
        let hardware = block()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(heading("Tu equipo")),
                    )
                    .when_some(tier.first().filter(|t| !t.is_empty()), |d, t| {
                        d.child(badge(t.to_string(), Tone::Neutral))
                    }),
            )
            .children(parts)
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
        let update = block()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(heading("Nexora")),
                    )
                    .child(badge(format!("Versión {}", u.current), Tone::Neutral))
                    .when_some(u.available.clone(), |d, v| {
                        d.child(badge(format!("Nueva: {v}"), Tone::Accent))
                    }),
            )
            .when(!u.notes.is_empty(), |d| d.child(markdown("update-notes", &u.notes)))
            .when(!u.status.is_empty(), |d| {
                d.child(div().text_sm().text_color(rgb(theme::MUTED)).child(u.status.clone()))
            })
            .children(u.download.as_ref().map(download_row))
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

        let left = div()
            .id("setup")
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .child(summary)
            .when(count > 0 || !s.status.is_empty(), |d| {
                d.child(progress.flex_shrink_0())
            })
            .child(tools);
        let right = div()
            .id("setup-about")
            .size_full()
            .flex()
            .flex_col()
            .gap_5()
            .overflow_y_scroll()
            .children(divided([
                hardware,
                update,
                section("Carpetas").child(folders),
            ]));
        self.panes(
            ["Herramientas", "Equipo y versión"],
            [left.into_any_element(), right.into_any_element()],
            Side::Second,
            0.4,
            cx,
        )
    }
}
