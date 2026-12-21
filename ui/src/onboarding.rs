//! First-run guide: three short pages shown instead of the app until done or skipped.
//! 1. What Nexora does. 2. Install what is missing (one button). 3. Choose the AI.

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px, rgb,
};

use crate::state::Action;
use crate::theme::{self, Tone};
use crate::widgets::{badge, button, caption, card, dot, progress_bar};
use crate::window::{MainWindow, Tab};

const STEPS: usize = 3;

impl MainWindow {
    fn finish_onboarding(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.state.onboarding = false;
        self.dispatch(Action::FinishOnboarding);
        cx.notify();
    }

    fn go_to_step(&mut self, step: usize, cx: &mut Context<Self>) {
        self.onboarding_step = step.min(STEPS - 1);
        cx.notify();
    }

    pub(crate) fn render_onboarding(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let step = self.onboarding_step.min(STEPS - 1);
        let body = match step {
            0 => self.welcome_page(cx),
            1 => self.prepare_page(cx),
            _ => self.choose_ai_page(cx),
        };

        let dots = div().flex().gap_2().children((0..STEPS).map(|i| {
            div()
                .h(px(6.))
                .w(px(if i == step { 22. } else { 6. }))
                .rounded_full()
                .bg(rgb(if i <= step {
                    theme::ACCENT
                } else {
                    theme::HOVER
                }))
        }));

        div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(theme::BACKGROUND))
            .text_color(rgb(theme::TEXT))
            .child(
                div()
                    .w(px(620.))
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(dots)
                            .child(
                                div()
                                    .id("skip-guide")
                                    .text_sm()
                                    .text_color(rgb(theme::MUTED))
                                    .cursor_pointer()
                                    .hover(|d| d.text_color(rgb(theme::TEXT)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.finish_onboarding(Tab::Assistant, cx)
                                    }))
                                    .child("Saltar la guía"),
                            ),
                    )
                    .child(body),
            )
    }

    fn welcome_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let point = |n: &'static str, title: &'static str, text: &'static str| {
            div()
                .flex()
                .gap_3()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(28.))
                        .rounded_full()
                        .bg(rgb(theme::ACCENT_SOFT))
                        .text_color(rgb(theme::ACCENT_HOVER))
                        .flex()
                        .justify_center()
                        .items_center()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .child(n),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                        .child(caption(text)),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .size(px(52.))
                    .rounded_xl()
                    .bg(rgb(theme::ACCENT))
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xffffff))
                    .child("N"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Bienvenido a Nexora IA"),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme::MUTED))
                            .child("Convierte tus videos largos en clips cortos, listos para subir. Sin saber editar."),
                    ),
            )
            .child(
                card()
                    .gap_4()
                    .child(point(
                        "1",
                        "Agrega tus videos",
                        "Arrástralos a la ventana o elígelos. Pueden ser varios.",
                    ))
                    .child(point(
                        "2",
                        "La IA escucha y elige",
                        "Transcribe lo que se dice y busca los mejores momentos de cada video.",
                    ))
                    .child(point(
                        "3",
                        "Recibe tus clips",
                        "Cortados en el formato que quieras: horizontal, vertical 9:16 o pantalla dividida.",
                    )),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(button(
                        "guide-start",
                        "Empezar",
                        true,
                        true,
                        cx.listener(|this, _, _, cx| this.go_to_step(1, cx)),
                    )),
            )
            .into_any_element()
    }

    fn prepare_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let setup = &self.state.setup;
        let missing = setup.tools.iter().filter(|t| !t.ok).count();
        let checking = setup.tools.is_empty();
        let (tone, title): (Tone, SharedString) = if checking {
            (Tone::Neutral, "Revisando tu equipo…".into())
        } else if missing == 0 {
            (Tone::Ok, "Tu equipo está listo".into())
        } else {
            (
                Tone::Warn,
                format!(
                    "Falta{} {missing} cosa{} por instalar",
                    if missing == 1 { "" } else { "n" },
                    if missing == 1 { "" } else { "s" }
                )
                .into(),
            )
        };

        let rows = setup.tools.iter().enumerate().map(|(i, tool)| {
            div()
                .id(ElementId::NamedInteger("guide-tool".into(), i as u64))
                .flex()
                .items_center()
                .gap_3()
                .py_1()
                .child(dot(if tool.ok { Tone::Ok } else { Tone::Warn }))
                .child(div().flex_1().text_sm().child(tool.name.clone()))
                .child(badge(
                    if tool.ok { "Listo" } else { "Falta" },
                    if tool.ok { Tone::Ok } else { Tone::Warn },
                ))
        });

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Prepara tu equipo"),
                    )
                    .child(div().text_color(rgb(theme::MUTED)).child(
                        "Nexora necesita algunas herramientas gratuitas. Las instala por ti con un botón; \
                         lo que no pueda instalar solo, te lleva a su página de descarga.",
                    )),
            )
            .child(
                card()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(dot(tone))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                            .when(!setup.profile.is_empty() && !checking, |d| {
                                d.child(div().flex_1()).child(caption(
                                    setup.profile.split(" | ").next().unwrap_or_default().to_string(),
                                ))
                            }),
                    )
                    .children(rows)
                    .when(setup.busy || !setup.status.is_empty(), |d| {
                        d.child(caption(setup.status.clone()))
                    })
                    .when(setup.busy && setup.progress > 0.0, |d| {
                        d.child(progress_bar(setup.progress))
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button(
                        "guide-back-1",
                        "Atrás",
                        false,
                        true,
                        cx.listener(|this, _, _, cx| this.go_to_step(0, cx)),
                    ))
                    .child(div().flex_1())
                    .when(missing > 0, |d| {
                        d.child(button(
                            "guide-install",
                            if setup.busy {
                                "Instalando…"
                            } else {
                                "Instalar todo lo que falta"
                            },
                            true,
                            !setup.busy,
                            cx.listener(|this, _, _, cx| {
                                this.dispatch(Action::InstallAll);
                                cx.notify();
                            }),
                        ))
                    })
                    .child(button(
                        "guide-next-1",
                        if missing > 0 {
                            "Lo haré después"
                        } else {
                            "Siguiente"
                        },
                        missing == 0 && !checking,
                        true,
                        cx.listener(|this, _, _, cx| this.go_to_step(2, cx)),
                    )),
            )
            .into_any_element()
    }

    fn choose_ai_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let option = |id: &'static str,
                      title: &'static str,
                      tag: &'static str,
                      tone: Tone,
                      text: &'static str| {
            div()
                .id(id)
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded_xl()
                .bg(rgb(theme::PANEL))
                .border_1()
                .border_color(rgb(theme::BORDER))
                .cursor_pointer()
                .hover(|d| d.border_color(rgb(theme::ACCENT)).bg(rgb(theme::RAISED)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(badge(tag, tone)),
                )
                .child(caption(text))
        };
        let ollama = self
            .state
            .providers
            .items
            .iter()
            .position(|p| p.id == "ollama");

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Elige tu IA"),
                    )
                    .child(div().text_color(rgb(theme::MUTED)).child(
                        "Es la que lee lo que se dice en tus videos y decide qué momentos cortar. \
                         Puedes cambiarla cuando quieras en la pestaña «IA».",
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        option(
                            "guide-local",
                            "En tu equipo",
                            "Gratis",
                            Tone::Ok,
                            "Usa Ollama con el modelo recomendado para tu equipo. Privado: tus videos no salen de tu PC.",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(index) = ollama {
                                this.dispatch(Action::UseProvider(index));
                            }
                            this.finish_onboarding(Tab::Studio, cx)
                        })),
                    )
                    .child(
                        option(
                            "guide-cloud",
                            "En la nube",
                            "Con token",
                            Tone::Accent,
                            "OpenAI, Claude, Gemini, Ollama Cloud y más. Rápida aunque tu equipo sea modesto; solo pegas tu token.",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.finish_onboarding(Tab::Providers, cx)
                        })),
                    ),
            )
            .child(
                div().flex().child(button(
                    "guide-back-2",
                    "Atrás",
                    false,
                    true,
                    cx.listener(|this, _, _, cx| this.go_to_step(1, cx)),
                )),
            )
            .into_any_element()
    }
}
