//! "Crear clips" page: videos, edit options, run/cancel, progress and log.

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, PathPromptOptions,
    Styled, div, prelude::*, px, rgb, uniform_list,
};

use crate::state::{Action, CAMERA_POSITIONS, DURATIONS, LAYOUTS};
use crate::theme;
use crate::widgets::{
    button, caption, card, checkbox, danger_button, progress_bar, segmented, step,
};
use crate::window::{MainWindow, Tab};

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

    fn video_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.studio;
        let running = s.running;
        if s.videos.is_empty() {
            return div()
                .id("videos-empty")
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .py_5()
                .rounded_lg()
                .border_1()
                .border_dashed()
                .border_color(rgb(theme::HOVER))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(theme::RAISED)))
                .on_click(cx.listener(|this, _, _, cx| this.pick_videos(cx)))
                .child(
                    div()
                        .text_sm()
                        .child("Arrastra aquí tus videos o una carpeta"),
                )
                .child(caption("o haz clic para elegirlos"))
                .into_any_element();
        }
        div()
            .id("videos")
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(200.))
            .overflow_y_scroll()
            .children(s.videos.iter().enumerate().map(|(i, video)| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_3()
                    .pr_1()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(theme::RAISED))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(theme::FAINT))
                            .child(format!("{:02}", i + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .child(video.name.clone()),
                    )
                    .child({
                        let remove = div()
                            .id(ElementId::NamedInteger("remove".into(), i as u64))
                            .flex_shrink_0()
                            .size(px(26.))
                            .rounded_md()
                            .flex()
                            .justify_center()
                            .items_center()
                            .text_color(rgb(theme::MUTED))
                            .child("×");
                        if running {
                            remove.opacity(0.3)
                        } else {
                            remove
                                .cursor_pointer()
                                .hover(|d| {
                                    d.bg(rgb(theme::ERROR_SOFT)).text_color(rgb(theme::ERROR))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dispatch(Action::RemoveVideo(i));
                                    cx.notify();
                                }))
                        }
                    })
            }))
            .into_any_element()
    }

    fn results_list(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("results")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scroll()
            .children(
                self.state
                    .studio
                    .results
                    .iter()
                    .enumerate()
                    .map(|(i, clip)| {
                        let minutes = clip.secs / 60;
                        let length = if minutes > 0 {
                            format!("{minutes} min {:02} s", clip.secs % 60)
                        } else {
                            format!("{} s", clip.secs)
                        };
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(theme::RAISED))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .size(px(30.))
                                            .rounded_md()
                                            .bg(rgb(theme::ACCENT_SOFT))
                                            .text_color(rgb(theme::ACCENT_HOVER))
                                            .flex()
                                            .justify_center()
                                            .items_center()
                                            .text_xs()
                                            .child("▶"),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .truncate()
                                                    .child(clip.title.clone()),
                                            )
                                            .child(
                                                caption(format!("{} · {length}", clip.source))
                                                    .truncate(),
                                            )
                                            .when(!clip.note.is_empty(), |d| {
                                                d.child(caption(clip.note.clone()).line_clamp(2))
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(button(
                                        ElementId::NamedInteger("play".into(), i as u64),
                                        "Ver",
                                        true,
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.dispatch(Action::OpenClip(i));
                                            cx.notify();
                                        }),
                                    ))
                                    .child(button(
                                        ElementId::NamedInteger("edit".into(), i as u64),
                                        "Editar",
                                        false,
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.tab = Tab::Edit;
                                            this.dispatch(Action::EditClip(i));
                                            cx.notify();
                                        }),
                                    ))
                                    .child(button(
                                        ElementId::NamedInteger("post".into(), i as u64),
                                        "Publicar",
                                        false,
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.tab = Tab::Social;
                                            this.social_page = 0;
                                            this.dispatch(Action::PublishClip(i));
                                            cx.notify();
                                        }),
                                    ))
                                    .child(button(
                                        ElementId::NamedInteger("reveal".into(), i as u64),
                                        "Carpeta",
                                        false,
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.dispatch(Action::RevealClip(i));
                                            cx.notify();
                                        }),
                                    )),
                            )
                    }),
            )
            .into_any_element()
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

    pub(crate) fn render_studio(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.studio.clone_light();
        let idle = !s.running;

        let videos = step(
            1,
            format!("Videos ({})", s.videos_len),
            "La IA buscará los mejores momentos de cada uno.",
        )
        .child(self.video_list(cx))
        .child(
            div()
                .flex()
                .gap_2()
                .child(button(
                    "add",
                    "Agregar videos…",
                    false,
                    idle,
                    cx.listener(|this, _, _, cx| this.pick_videos(cx)),
                ))
                .when(s.videos_len > 0, |d| {
                    d.child(button(
                        "clear",
                        "Quitar todos",
                        false,
                        idle,
                        cx.listener(|this, _, _, cx| {
                            this.dispatch(Action::ClearVideos);
                            cx.notify();
                        }),
                    ))
                }),
        );

        let view = cx.entity();
        let format = step(2, "Formato", "Cómo quieres los clips.")
            .child(caption("Forma del video"))
            .child(segmented("layout", &LAYOUTS, s.layout_index, idle, {
                let view = view.clone();
                move |i, _, cx| {
                    view.update(cx, |this, cx| {
                        this.option_change(cx, |st| st.layout_index = i)
                    })
                }
            }))
            .when(s.layout_index == 3, |d| {
                let view = view.clone();
                d.child(caption("¿Dónde está la cámara en tu video?"))
                    .child(segmented(
                        "camera",
                        &CAMERA_POSITIONS,
                        s.camera_index,
                        idle,
                        move |i, _, cx| {
                            view.update(cx, |this, cx| {
                                this.option_change(cx, |st| st.camera_index = i)
                            })
                        },
                    ))
            })
            .child(caption("Duración máxima de cada clip"))
            .child(segmented("duration", &DURATIONS, s.duration_index, idle, {
                let view = view.clone();
                move |i, _, cx| {
                    view.update(cx, |this, cx| {
                        this.option_change(cx, |st| st.duration_index = i)
                    })
                }
            }))
            .child(caption(
                "Nicho o tema (opcional): ayuda a la IA a elegir mejor",
            ))
            .child(self.niche_input.clone())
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
                .gap_2()
                .child(button(
                    "output",
                    "Cambiar carpeta…",
                    false,
                    idle,
                    cx.listener(|this, _, _, cx| this.pick_output(cx)),
                ))
                .child(button(
                    "output-default",
                    "Usar la de siempre",
                    false,
                    idle,
                    cx.listener(|this, _, _, cx| {
                        this.dispatch(Action::SetOutput(None));
                        cx.notify();
                    }),
                )),
        );

        let can_start = s.ready && idle && s.videos_len > 0;
        let start_hint = if !s.ready {
            "Revisando tu equipo…"
        } else if s.videos_len == 0 {
            "Agrega al menos un video para empezar."
        } else if s.running {
            "Puedes seguir usando la app mientras trabaja."
        } else {
            "Tarda unos minutos según la duración de tus videos."
        };
        let actions = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().flex().child(div().flex_1().child(button(
                        "start",
                        if s.running {
                            "Generando clips…"
                        } else {
                            "Generar clips"
                        },
                        true,
                        can_start,
                        cx.listener(|this, _, _, cx| {
                            this.dispatch(Action::Start);
                            cx.notify();
                        }),
                    ))))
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
            .w(px(400.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll()
            .child(videos)
            .child(format)
            .child(output)
            .child(actions);

        let log_len = self.state.studio.log.len();
        let log = uniform_list(
            "log",
            log_len,
            cx.processor(|this, range: std::ops::Range<usize>, _window, _cx| {
                range
                    .map(|i| {
                        let line = this.state.studio.log.get(i).cloned().unwrap_or_default();
                        let strong = line.starts_with("===");
                        let error = line.starts_with("ERROR");
                        div()
                            .w_full()
                            .py_0p5()
                            .text_xs()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(rgb(theme::MUTED))
                            .when(strong, |d| {
                                d.pt_2()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(theme::ACCENT_HOVER))
                            })
                            .when(error, |d| d.text_color(rgb(theme::ERROR)))
                            .child(line)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.log_scroll)
        .flex_1();

        let percent = (s.progress * 100.0).round() as u32;
        let progress = card()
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
                            .child(if s.status.is_empty() {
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
            .child(progress_bar(s.progress))
            .when(s.running && !s.eta.is_empty(), |d| {
                d.child(caption(s.eta.clone()))
            })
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

        let results_len = self.state.studio.results.len();
        let show_results = results_len > 0 && !self.show_log;
        let header = if results_len > 0 {
            let view = cx.entity();
            let labels = [format!("Clips ({results_len})"), "Actividad".to_string()];
            div()
                .flex()
                .gap_1()
                .children(labels.into_iter().enumerate().map(move |(i, label)| {
                    let active = (i == 1) != show_results;
                    let view = view.clone();
                    div()
                        .id(ElementId::NamedInteger("panel".into(), i as u64))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .text_sm()
                        .cursor_pointer()
                        .when(active, |d| {
                            d.bg(rgb(theme::RAISED)).font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!active, |d| {
                            d.text_color(rgb(theme::MUTED))
                                .hover(|d| d.text_color(rgb(theme::TEXT)))
                        })
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| {
                                this.show_log = i == 1;
                                cx.notify();
                            })
                        })
                        .child(label)
                }))
                .into_any_element()
        } else {
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Actividad")
                .into_any_element()
        };
        let activity = card()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(if show_results {
                self.results_list(cx)
            } else if log_len == 0 {
                caption("Aquí verás paso a paso lo que hace Nexora: transcribir, buscar momentos con IA y cortar los clips.")
                    .into_any_element()
            } else {
                div().flex_1().min_h_0().flex().flex_col().child(log).into_any_element()
            });

        let right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(progress)
            .child(activity);

        div().size_full().flex().gap_4().child(left).child(right)
    }
}

/// The few fields the page needs, copied so the render closures don't borrow `self`.
pub(crate) struct StudioView {
    eta: String,
    videos_len: usize,
    layout_index: usize,
    camera_index: usize,
    duration_index: usize,
    montage: bool,
    subtitles: bool,
    output_label: String,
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
            duration_index: self.duration_index,
            montage: self.montage,
            subtitles: self.subtitles,
            output_label: self
                .output_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Junto al primer video (carpeta nexora_clips)".into()),
            ready: self.ready,
            running: self.running,
            progress: self.progress,
            status: self.status.clone(),
            has_output: self.last_output.is_some(),
        }
    }
}
