//! "Crear clips" page: videos, edit options, run/cancel, progress and log.

use gpui::{
    Context, Div, ElementId, FontWeight, IntoElement, ParentElement, PathPromptOptions, Styled,
    Window, div, prelude::*, px, rgb,
};

use crate::pages::studio::work::WorkTab;
use crate::parts::camera::{CameraBox, camera_picker};
use crate::parts::download::download_row;
use crate::parts::text_look::LookOf;
use crate::parts::theme;
use crate::parts::widgets::{
    block, button, button_with_key, caption, checkbox, danger_button, divided, empty, field,
    moments, progress_bar, quiet_button, segmented, step,
};
use crate::shell::keys::{GENERATE_KEY, OPEN_KEY};
use crate::shell::layout::Side;
use crate::shell::window::{MainWindow, Tab};
use crate::state::{
    Action, CAMERA_DRAWN, CAMERA_POSITIONS, CLIP_COUNTS, DURATIONS, MICROPHONES, QUALITIES,
    QUALITY_HINT,
};

mod formats;
mod results;
pub(crate) mod review;
mod videos;
pub(crate) mod work;

/// The outline of a format, while there is no video to show it with.
fn shape(layout: usize, active: bool) -> Div {
    let (width, height) = [(44., 34.), (52., 29.), (29., 52.), (29., 52.)][layout.min(3)];
    let color = rgb(if active { theme::TEXT } else { theme::FAINT });
    div()
        .w(px(width))
        .h(px(height))
        .rounded_sm()
        .border_1()
        .border_color(color)
        .when(layout == 0, |d| d.border_dashed())
        // The camera above and the game below.
        .when(layout == 3, |d| {
            d.child(div().h(px(19.)).border_b_1().border_color(color))
        })
}

/// Share of the page for the options.
const SIDE: f32 = 0.42;

impl MainWindow {
    fn pick_videos(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Agregar".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update(cx, |this, cx| {
                    this.dispatch(Action::AddVideos(paths));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Ctrl+O: a video for the editor if it is open, videos for clips otherwise.
    pub(crate) fn open_videos(&mut self, cx: &mut Context<Self>) {
        if self.tab == Tab::Edit {
            self.pick_editor_video(cx);
        } else if !self.state.studio.running {
            self.go_to(Tab::Studio, cx);
            self.pick_videos(cx);
        }
    }

    fn can_generate(&self) -> bool {
        let s = &self.state.studio;
        s.ready && !s.running && !s.videos.is_empty()
    }

    pub(crate) fn generate(&mut self, cx: &mut Context<Self>) {
        if self.can_generate() {
            self.pane = 1;
            self.dispatch(Action::Start);
            cx.notify();
        }
    }

    fn pick_output(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Elegir carpeta".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(dir) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    this.dispatch(Action::SetOutput(Some(dir)));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn option_change(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut crate::state::StudioState),
    ) {
        f(&mut self.state.studio);
        self.dispatch(Action::OptionsChanged);
        cx.notify();
    }

    pub(crate) fn render_studio(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let s = self.state.studio.clone_light();
        let idle = !s.running;

        let videos = step(
            1,
            match s.videos_len {
                0 => "Videos".to_string(),
                n => format!("Videos ({n})"),
            },
            "La IA buscará los mejores momentos de cada uno",
        )
        .child(self.video_list(cx))
        // Without videos, the area to drop them also picks them.
        .when(s.videos_len > 0, |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button_with_key(
                        "add",
                        "Agregar videos…",
                        Some(OPEN_KEY),
                        false,
                        idle,
                        cx.listener(|this, _, _, cx| this.pick_videos(cx)),
                    ))
                    .child(button(
                        "clear",
                        "Quitar todos",
                        false,
                        idle,
                        cx.listener(|this, _, _, cx| {
                            this.dispatch(Action::ClearVideos);
                            cx.notify();
                        }),
                    )),
            )
        });

        let view = cx.entity();
        let format = step(2, "Formato", "Cómo quieres los clips")
            .child(field("Forma del video", self.layout_choice(cx)))
            .when(s.layout_index == 3, |d| {
                let view = view.clone();
                d.child(field(
                    "¿Dónde está la cámara en tu video?",
                    segmented(
                        "camera",
                        &CAMERA_POSITIONS,
                        s.camera_index,
                        idle,
                        move |i, _, cx| {
                            view.update(cx, |this, cx| {
                                this.option_change(cx, |st| st.camera_index = i)
                            })
                        },
                    ),
                ))
            })
            .when(s.layout_index == 3 && s.videos_len > 0, |d| {
                d.child(button(
                    "find-camera",
                    if s.finding_camera {
                        "Buscando la cámara…"
                    } else {
                        "Encontrar la cámara"
                    },
                    false,
                    idle && !s.finding_camera,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::FindCamera);
                        cx.notify();
                    }),
                ))
            })
            .when(s.layout_index == 3 && s.camera_index == CAMERA_DRAWN, |d| {
                d.child(camera_picker(
                    "camera-place",
                    self.state.studio.samples.first(),
                    s.camera_box,
                    idle,
                    &view,
                    |this, place, cx| this.option_change(cx, |st| st.camera_box = place),
                ))
            })
            .child(checkbox(
                "subtitles",
                "Poner subtítulos con lo que se dice",
                s.subtitles,
                idle,
                {
                    let view = view.clone();
                    move |value, _, cx| {
                        view.update(cx, |this, cx| {
                            this.option_change(cx, |st| st.subtitles = value)
                        })
                    }
                },
            ))
            .when(s.subtitles, |d| {
                d.child(self.look_controls(LookOf::Clips, idle, cx))
            })
            .child(field(
                "Calidad de los clips",
                segmented("quality", &QUALITIES, s.quality_index, idle, {
                    let view = view.clone();
                    move |i, _, cx| {
                        view.update(cx, |this, cx| {
                            this.option_change(cx, |st| st.quality_index = i)
                        })
                    }
                }),
            ))
            .child(caption(QUALITY_HINT))
            .child(field(
                "Duración máxima de cada clip",
                segmented("duration", &DURATIONS, s.duration_index, idle, {
                    let view = view.clone();
                    move |i, _, cx| {
                        view.update(cx, |this, cx| {
                            this.option_change(cx, |st| st.duration_index = i)
                        })
                    }
                }),
            ))
            .child(field(
                "Cuántos clips de cada video («Los mejores» descarta el relleno)",
                segmented("count", &CLIP_COUNTS, s.count_index, idle, {
                    let view = view.clone();
                    move |i, _, cx| {
                        view.update(cx, |this, cx| {
                            this.option_change(cx, |st| st.count_index = i)
                        })
                    }
                }),
            ))
            .child(field(
                "Pista de audio con tu voz, si en OBS grabas el micrófono aparte",
                segmented("microphone", &MICROPHONES, s.microphone, idle, {
                    let view = view.clone();
                    move |i, _, cx| {
                        view.update(cx, |this, cx| {
                            this.option_change(cx, |st| st.microphone = i)
                        })
                    }
                }),
            ))
            .child(field(
                "Nicho o tema (opcional): ayuda a la IA a elegir mejor",
                self.niche_input.clone(),
            ))
            .child(checkbox(
                "ask-first",
                "Dejarme elegir los momentos antes de cortar",
                s.ask_first,
                idle,
                {
                    let view = view.clone();
                    move |value, _, cx| {
                        view.update(cx, |this, cx| {
                            this.option_change(cx, |st| st.ask_first = value)
                        })
                    }
                },
            ))
            .child(checkbox(
                "montage",
                "Además, unir todos los clips en un solo video",
                s.montage,
                idle,
                move |value, _, cx| {
                    view.update(cx, |this, cx| {
                        this.option_change(cx, |st| st.montage = value)
                    })
                },
            ));

        let output = step(3, "Guardar en", s.output_label.clone()).child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(button(
                    "output",
                    "Cambiar carpeta…",
                    false,
                    idle,
                    cx.listener(|this, _, _, cx| this.pick_output(cx)),
                ))
                .when(s.custom_output, |d| {
                    d.child(button(
                        "output-default",
                        "Usar la de siempre",
                        false,
                        idle,
                        cx.listener(|this, _, _, cx| {
                            this.dispatch(Action::SetOutput(None));
                            cx.notify();
                        }),
                    ))
                }),
        );

        let can_start = self.can_generate();
        let start_hint = if !s.ready {
            "Revisando tu equipo…".to_string()
        } else if s.videos_len == 0 {
            "Agrega al menos un video para empezar".into()
        } else if s.running {
            "Puedes seguir usando la app mientras trabaja".into()
        } else {
            "Tarda unos minutos según la duración de tus videos".into()
        };
        let actions = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_4()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .child(div().flex_1().child(button_with_key(
                                "start",
                                if s.running {
                                    "Generando clips…"
                                } else {
                                    "Generar clips"
                                },
                                Some(GENERATE_KEY),
                                true,
                                can_start,
                                cx.listener(|this, _, _, cx| this.generate(cx)),
                            ))),
                    )
                    .when(s.running, |d| {
                        d.child(danger_button(
                            "cancel",
                            "Cancelar",
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.dispatch(Action::Cancel);
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(caption(start_hint));

        let left = div()
            .id("left")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_5()
            .overflow_y_scroll()
            .children(divided([videos, format, output]));
        // The main button stays in sight however long the options are.
        let left = div()
            .size_full()
            .flex()
            .flex_col()
            .child(left)
            .child(actions);

        let percent = (s.progress * 100.0).round() as u32;
        // What is missing is installed from here, without looking for the page.
        let setup = &self.state.setup;
        let names: Vec<_> = setup
            .tools
            .iter()
            .filter(|t| !t.ok)
            .map(|t| t.name.clone())
            .collect();
        let install = (!s.running && !names.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .map(|d| match self.setup_download() {
                    Some(download) => d.child(download_row(download)),
                    None => d.child(caption(names.join(", "))),
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "studio-install",
                            if setup.busy {
                                "Instalando…"
                            } else {
                                "Instalar lo que falta"
                            },
                            !can_start,
                            !setup.busy,
                            cx.listener(|this, _, _, cx| {
                                this.dispatch(Action::InstallAll);
                                cx.notify();
                            }),
                        ))
                        .child(quiet_button(
                            "studio-setup",
                            "Ver detalles",
                            cx.listener(|this, _, _, cx| this.go_to(Tab::Setup, cx)),
                        )),
                )
        });
        let progress = block()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(if install.is_some() && percent == 0 {
                                match names.len() {
                                    1 => "Falta 1 cosa para sacar clips".to_string(),
                                    n => format!("Faltan {n} cosas para sacar clips"),
                                }
                            } else if s.status.is_empty() {
                                "Listo para empezar".to_string()
                            } else {
                                s.status.clone()
                            }),
                    )
                    .when(s.running || percent > 0, |d| {
                        d.child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme::MUTED))
                                .child(format!("{percent} %")),
                        )
                    }),
            )
            .when(s.running || percent > 0, |d| {
                d.child(progress_bar(s.progress))
            })
            .when(s.running && !s.eta.is_empty(), |d| {
                d.child(caption(s.eta.clone()))
            })
            .children(install)
            .when(s.has_output, |d| {
                d.child(div().flex().child(button(
                    "open",
                    "Abrir carpeta con los clips",
                    false,
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::OpenOutput);
                        cx.notify();
                    }),
                )))
            });

        let reviewing = !self.state.studio.review.items.is_empty();
        let results_len = self.state.studio.results.len();
        let mut tabs = vec![
            (WorkTab::Steps, "Progreso".to_string()),
            (WorkTab::Log, "Registro".to_string()),
        ];
        if results_len > 0 {
            tabs.insert(0, (WorkTab::Clips, format!("Clips ({results_len})")));
        }
        let shown = match self.work_tab {
            WorkTab::Clips if results_len == 0 => WorkTab::Steps,
            tab => tab,
        };
        let header = div()
            .flex()
            .gap_1()
            .children(tabs.into_iter().map(|(tab, label)| {
                let active = tab == shown;
                div()
                    .id(ElementId::NamedInteger("panel".into(), tab as u64))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .when(active, |d| d.bg(rgb(theme::HOVER)))
                    .when(!active, |d| {
                        d.text_color(rgb(theme::MUTED))
                            .hover(|d| d.text_color(rgb(theme::TEXT)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.work_tab = tab;
                        this.log_scroll.scroll_to_bottom();
                        cx.notify();
                    }))
                    .child(label)
            }));
        let started = !self.state.studio.work.is_empty() || results_len > 0;
        let activity = block()
            .pt_5()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .flex_1()
            .min_h_0()
            .gap_4()
            .when(started, |d| d.child(header))
            .child(match shown {
                _ if !started => div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap_5()
                    .overflow_hidden()
                    .child(moments())
                    .child(
                        empty(
                            "Aquí aparecerán tus clips",
                            "Nexora escucha el video, marca los mejores momentos y corta cada uno",
                        )
                        .flex_none(),
                    )
                    .into_any_element(),
                WorkTab::Clips => self.results_list(cx),
                WorkTab::Steps => self.work_steps(),
                WorkTab::Log => self.work_log(cx),
            });

        let right = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_5()
            .child(progress)
            .child(if reviewing {
                self.review_panel(window, cx)
            } else {
                activity.into_any_element()
            });

        self.panes(
            ["Preparar", "Progreso y clips"],
            [left.into_any_element(), right.into_any_element()],
            Side::First,
            SIDE,
            cx,
        )
    }
}

/// The few fields the page needs, copied so the render closures don't borrow `self`.
pub(crate) struct StudioView {
    eta: String,
    videos_len: usize,
    layout_index: usize,
    camera_index: usize,
    camera_box: CameraBox,
    finding_camera: bool,
    quality_index: usize,
    duration_index: usize,
    count_index: usize,
    microphone: usize,
    montage: bool,
    subtitles: bool,
    ask_first: bool,
    output_label: String,
    custom_output: bool,
    ready: bool,
    running: bool,
    progress: f32,
    status: String,
    has_output: bool,
}

impl crate::state::StudioState {
    fn clone_light(&self) -> StudioView {
        StudioView {
            eta: self.eta.clone(),
            videos_len: self.videos.len(),
            layout_index: self.layout_index,
            camera_index: self.camera_index,
            camera_box: self.camera_box,
            finding_camera: self.finding_camera,
            quality_index: self.quality_index,
            duration_index: self.duration_index,
            count_index: self.count_index,
            microphone: self.microphone,
            montage: self.montage,
            subtitles: self.subtitles,
            ask_first: self.ask_first,
            output_label: self
                .output_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Junto al primer video (carpeta nexora_clips)".into()),
            custom_output: self.output_dir.is_some(),
            ready: self.ready,
            running: self.running,
            progress: self.progress,
            status: self.status.clone(),
            has_output: self.last_output.is_some(),
        }
    }
}
