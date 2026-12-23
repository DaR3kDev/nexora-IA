//! "Crear clips" page: videos, edit options, run/cancel, progress and log.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, IntoElement, ParentElement, PathPromptOptions,
    Styled, Window, div, prelude::*, px, rgb, transparent_black,
};

use crate::pages::history::thumb;
use crate::pages::studio::work::WorkTab;
use crate::parts::camera::{CameraBox, camera_picker};
use crate::parts::download::download_row;
use crate::parts::icons::icon;
use crate::parts::text_look::LookOf;
use crate::parts::theme;
use crate::parts::widgets::{
    Reachable, block, button, button_with_key, caption, checkbox, cut_marks, danger_button,
    divided, empty, field, icon_button, key_cap, moments, progress_bar, quiet_button, segmented,
    small_button, step,
};
use crate::shell::layout::Side;
use crate::shell::window::{GENERATE_KEY, MainWindow, OPEN_KEY, Tab};
use crate::state::{
    Action, CAMERA_DRAWN, CAMERA_POSITIONS, CLIP_COUNTS, CLIP_REASONS, ClipResult, DURATIONS,
    LAYOUTS, MICROPHONES, QUALITIES, QUALITY_HINT,
};

pub(crate) mod review;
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
                .relative()
                .py_8()
                .border_1()
                .border_color(transparent_black())
                .reachable()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(theme::RAISED)))
                .on_click(cx.listener(|this, _, _, cx| this.pick_videos(cx)))
                .child(
                    div()
                        .text_sm()
                        .child("Arrastra aquí tus videos o una carpeta"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(caption("o haz clic para elegirlos"))
                        .child(key_cap(OPEN_KEY, theme::MUTED)),
                )
                .children(cut_marks())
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
                            .size(px(28.))
                            .rounded_md()
                            .flex()
                            .justify_center()
                            .items_center()
                            .child(icon("close").text_color(rgb(theme::MUTED)));
                        if running {
                            remove.opacity(0.3)
                        } else {
                            remove
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(theme::ERROR_SOFT)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dispatch(Action::RemoveVideo(i));
                                    cx.notify();
                                }))
                        }
                    })
            }))
            .into_any_element()
    }

    /// "¿Te sirve?": the answer teaches the AI what to look for in the next videos.
    fn clip_answer(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(clip) = self.state.studio.results.get(i) else {
            return div().into_any_element();
        };
        let current = clip.answer;
        let option = |n: usize, label: &'static str, active: bool, value| {
            let clip = clip.path.clone();
            div()
                .id(ElementId::NamedInteger(
                    "answer".into(),
                    (i * 10 + n) as u64,
                ))
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(transparent_black())
                .reachable()
                .text_xs()
                .cursor_pointer()
                .bg(rgb(if active { theme::HOVER } else { theme::PANEL }))
                .text_color(rgb(if active { theme::ACCENT } else { theme::MUTED }))
                .when(!active, |d| d.hover(|s| s.bg(rgb(theme::HOVER))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dispatch(Action::RateClip {
                        clip: clip.clone(),
                        // A second click takes it back.
                        answer: if active { None } else { value },
                    });
                    cx.notify();
                }))
                .child(label)
        };
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let yes = current.is_some_and(|(liked, _)| liked);
        let no = current.is_some_and(|(liked, _)| !liked);
        let main = row()
            .child(caption("¿Te sirve?").mr_1())
            .child(option(0, "Sí", yes, Some((true, None))))
            .child(option(1, "No", no, Some((false, None))));
        let reasons = no.then(|| {
            row()
                .child(caption("¿Por qué?").mr_1())
                .children(CLIP_REASONS.iter().enumerate().map(|(r, label)| {
                    let active = current == Some((false, Some(r)));
                    option(2 + r, label, active, Some((false, Some(r))))
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(main)
            .children(reasons)
            .into_any_element()
    }

    /// What can be done with a finished clip, here and in "Mis clips".
    pub(crate) fn clip_buttons(&self, i: usize, clip: &ClipResult, cx: &mut Context<Self>) -> Div {
        let id = |name: &'static str| ElementId::NamedInteger(name.into(), i as u64);
        let (watch, edit, reveal) = (clip.path.clone(), clip.path.clone(), clip.path.clone());
        let (post, title) = (clip.path.clone(), clip.title.clone());
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(small_button(
                id("play"),
                "Ver",
                cx.listener(move |this, _, _, cx| {
                    this.dispatch(Action::OpenClip(watch.clone()));
                    cx.notify();
                }),
            ))
            .child(small_button(
                id("edit"),
                "Editar",
                cx.listener(move |this, _, _, cx| {
                    this.tab = Tab::Edit;
                    this.dispatch(Action::EditClip(edit.clone()));
                    cx.notify();
                }),
            ))
            .child(small_button(
                id("post"),
                "Publicar",
                cx.listener(move |this, _, _, cx| {
                    this.tab = Tab::Social;
                    this.social_page = 0;
                    this.dispatch(Action::PublishClip {
                        clip: post.clone(),
                        title: title.clone(),
                    });
                    cx.notify();
                }),
            ))
            .child(icon_button(
                id("reveal"),
                "folder",
                "Abrir su carpeta",
                cx.listener(move |this, _, _, cx| {
                    this.dispatch(Action::RevealClip(reveal.clone()));
                    cx.notify();
                }),
            ))
    }

    fn results_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let best = self
            .state
            .studio
            .results
            .iter()
            .filter_map(|c| c.score)
            .max();
        div()
            .id("results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .grid()
                    .grid_cols(self.tiles(self.screen.main(SIDE)))
                    .gap_3()
                    .children(
                        self.state
                            .studio
                            .results
                            .iter()
                            .enumerate()
                            .map(|(i, clip)| {
                                let length = clip.length();
                                let watch = clip.path.clone();
                                let open = clip.path.clone();
                                let picture = thumb(self.state.studio.pictures.get(&clip.path))
                                    .id(ElementId::NamedInteger("result-thumb".into(), i as u64))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.dispatch(Action::OpenClip(open.clone()));
                                        cx.notify();
                                    }));
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .rounded_lg()
                                    .bg(rgb(theme::PANEL))
                                    .border_1()
                                    .border_color(rgb(theme::BORDER))
                                    .child(picture)
                                    .child(
                                        div()
                                            .p_3()
                                            .flex()
                                            .flex_col()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .id(ElementId::NamedInteger(
                                                        "watch".into(),
                                                        i as u64,
                                                    ))
                                                    .flex()
                                                    .items_center()
                                                    .gap_3()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.dispatch(Action::OpenClip(
                                                            watch.clone(),
                                                        ));
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .w(px(44.))
                                                            .flex()
                                                            .justify_center()
                                                            .map(|d| match clip.score {
                                                                Some(score) => d
                                                                    .text_2xl()
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(rgb(
                                                                        if Some(score) == best {
                                                                            theme::ACCENT
                                                                        } else {
                                                                            theme::TEXT
                                                                        },
                                                                    ))
                                                                    .child(score.to_string()),
                                                                None => d.child(
                                                                    icon("play").text_color(rgb(
                                                                        theme::MUTED,
                                                                    )),
                                                                ),
                                                            }),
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
                                                                caption(match clip.score {
                                                                    Some(_) => format!(
                                                                        "sobre 100 · {length} · {}",
                                                                        clip.source
                                                                    ),
                                                                    None => format!(
                                                                        "{length} · {}",
                                                                        clip.source
                                                                    ),
                                                                })
                                                                .truncate(),
                                                            )
                                                            .when(!clip.note.is_empty(), |d| {
                                                                d.child(
                                                                    caption(clip.note.clone())
                                                                        .line_clamp(2)
                                                                        .text_ellipsis(),
                                                                )
                                                            }),
                                                    ),
                                            )
                                            .child(self.clip_buttons(i, clip, cx))
                                            .when(clip.source != "Todos los videos", |d| {
                                                d.child(self.clip_answer(i, cx))
                                            }),
                                    )
                            }),
                    ),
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

    /// The formats, each with the user's own video in it once there is one.
    fn layout_choice(&self, cx: &mut Context<Self>) -> AnyElement {
        const SMALL: (f32, f32) = (84., 84.);
        const LARGE: (f32, f32) = (360., 240.);
        let s = &self.state.studio;
        let (selected, idle) = (s.layout_index, !s.running);
        // Without a video there is only the shape of each one.
        let samples = &s.samples[..if s.samples.len() == LAYOUTS.len() {
            LAYOUTS.len()
        } else {
            0
        }];
        let options = LAYOUTS.iter().enumerate().map(|(i, label)| {
            let active = i == selected;
            let picture = match samples.get(i) {
                Some(sample) => {
                    let (width, height) = sample.fit(SMALL);
                    sample
                        .picture
                        .draw()
                        .w(px(width))
                        .h(px(height))
                        .into_any_element()
                }
                None => shape(i, active).into_any_element(),
            };
            div()
                .id(ElementId::NamedInteger("layout".into(), i as u64))
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .p_1()
                .rounded_md()
                .border_1()
                .border_color(if active {
                    rgb(theme::ACCENT)
                } else {
                    rgb(theme::BORDER)
                })
                .text_sm()
                .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                .child(
                    div()
                        .h(px(if samples.is_empty() { 60. } else { SMALL.1 }))
                        .flex()
                        .items_center()
                        .child(picture),
                )
                .child(*label)
                .when(idle && !active, |d| {
                    d.reachable()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(theme::RAISED)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.option_change(cx, |st| st.layout_index = i)
                        }))
                })
        });
        let options = div().flex().gap_1().children(options);
        let Some(chosen) = samples.get(selected) else {
            return options.into_any_element();
        };
        let (width, height) = chosen.fit(LARGE);
        let tall = samples[0].height > samples[0].width;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(options)
            .child(
                div()
                    .flex()
                    .justify_center()
                    .p_2()
                    .rounded_lg()
                    .bg(rgb(theme::BACKGROUND))
                    .child(chosen.picture.draw().w(px(width)).h(px(height))),
            )
            .child(caption(match selected {
                1 if tall => {
                    "Tu video es vertical: en Horizontal queda pequeño, con barras negras a los lados"
                }
                2 if !tall => "Se recortan los lados y queda el centro del video",
                3 => "Arriba la cámara y abajo el juego",
                _ => "Así quedarán tus clips",
            }))
            .into_any_element()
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
