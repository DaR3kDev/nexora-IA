//! "Editar video" page: preview, trim, format, subtitles, music and a picture on top.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FontWeight, ImageSource, IntoElement,
    ObjectFit, ParentElement, PathPromptOptions, RenderImage, Styled, StyledImage, Window, canvas,
    div, img, prelude::*, px, relative, rgb,
};

use crate::parts::camera::camera_picker;
use crate::parts::icons::icon;
use crate::parts::text_look::LookOf;
use crate::parts::theme;
use crate::parts::widgets::{
    block, button, button_with_key, caption, checkbox, cut_marks, danger_button, divided, pane,
    section, segmented, slider, small_button,
};
use crate::shell::layout::Side;
use crate::shell::window::{MainWindow, OPEN_KEY, Tab};
use crate::state::{
    Action, CAMERA_DRAWN, CAMERA_POSITIONS, CueItem, EditorState, LAYOUTS, PICTURE_PLACES,
    PreviewFrame, QUALITIES, QUALITY_HINT, TEXT_POSITIONS, TEXT_SIZES,
};

/// The loudest a volume bar goes.
const MAX_VOLUME: f32 = 1.5;

/// "1:05.3"
pub(crate) fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

fn percent(share: f32) -> String {
    format!("{:.0} %", share * 100.0)
}

/// Position of a volume bar to a volume, in steps of 5 %.
fn volume(share: f32) -> f32 {
    (share * MAX_VOLUME * 20.0).round() / 20.0
}

pub(crate) fn to_image(frame: PreviewFrame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// What a file picker is for.
#[derive(Clone, Copy)]
enum Pick {
    Video,
    Music,
    Picture,
}

/// A handler that applies a chosen index or value to the clip.
fn set<T: 'static>(
    view: &Entity<MainWindow>,
    change: impl Fn(&mut EditorState, T) + 'static,
) -> impl Fn(T, &mut Window, &mut App) + 'static {
    let view = view.clone();
    move |value, _, cx| view.update(cx, |this, cx| this.edit(cx, |e| change(e, value)))
}

/// An imported file with a button to take it away.
fn file_row(
    path: &Path,
    id: &'static str,
    on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_1().min_w_0().truncate().text_sm().child(name))
        .child(small_button(id, "Quitar", on_remove))
}

/// The name of a bar and its value.
fn labelled(label: &'static str, value: String) -> impl IntoElement {
    div()
        .flex()
        .justify_between()
        .child(caption(label))
        .child(caption(value))
}

impl MainWindow {
    /// Changes the clip being edited and refreshes the preview.
    pub(crate) fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut EditorState)) {
        let editor = &mut self.state.editor;
        let before = editor.decided();
        change(editor);
        if editor.decided() != before {
            editor.undo.changed(before, Instant::now());
        }
        self.dispatch(Action::EditorChanged);
        cx.notify();
    }

    /// Ctrl+Z and Ctrl+Y on the editor.
    pub(crate) fn step_edit(&mut self, back: bool, cx: &mut Context<Self>) {
        let editor = &self.state.editor;
        if self.tab != Tab::Edit || !editor.open || editor.loading {
            return;
        }
        if self.state.editor.step(back) {
            self.dispatch(Action::EditorChanged);
            cx.notify();
        }
    }

    fn pick_file(&mut self, what: Pick, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Elegir".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    this.dispatch(match what {
                        Pick::Video => Action::EditVideo(path),
                        Pick::Music => Action::EditorMusic(path),
                        Pick::Picture => Action::EditorPicture(path),
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pause_preview(&mut self) {
        if self.state.studio.review.playing {
            self.state.studio.review.playing = false;
            self.dispatch(Action::ReviewChanged);
        }
        if self.state.editor.playing {
            self.state.editor.playing = false;
            self.dispatch(Action::EditorChanged);
        }
    }

    /// Index of the subtitle line being corrected.
    fn selected_cue(&self) -> Option<usize> {
        let editor = &self.state.editor;
        self.cue_selected
            .filter(|(version, i)| *version == editor.cues_version && *i < editor.cues.len())
            .map(|(_, index)| index)
    }

    /// Text typed in the subtitle field goes straight to the selected line.
    pub(crate) fn cue_typed(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_cue()
            && self.state.editor.cues[index].text != text
        {
            self.edit(cx, |e| {
                e.cues[index].text = text;
                e.cues_edited = true;
                e.playing = false;
            });
        }
    }

    fn select_cue(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(cue) = self.state.editor.cues.get(index).cloned() else {
            return;
        };
        self.cue_selected = Some((self.state.editor.cues_version, index));
        self.cue_input
            .update(cx, |input, cx| input.set_text(cue.text.clone(), cx));
        self.edit(cx, |e| {
            e.playing = false;
            e.position = ((cue.start + cue.end) / 2.0 - e.start).clamp(0.0, e.length());
        });
    }

    fn add_cue(&mut self, cx: &mut Context<Self>) {
        let editor = &mut self.state.editor;
        let before = editor.decided();
        let last = (editor.end - 0.5).max(editor.start);
        let start = (editor.start + editor.position).min(last);
        let index = editor.cues.partition_point(|c| c.start <= start);
        editor.cues.insert(
            index,
            CueItem {
                start,
                end: (start + 2.5).min(editor.end),
                text: "Escribe aquí".into(),
                words: Vec::new(),
            },
        );
        editor.cues_edited = true;
        editor.undo.pause();
        editor.undo.changed(before, Instant::now());
        self.select_cue(index, cx);
    }

    fn remove_cue(&mut self, index: usize, cx: &mut Context<Self>) {
        self.cue_selected = None;
        self.edit(cx, |e| {
            if index < e.cues.len() {
                e.cues.remove(index);
                e.cues_edited = true;
            }
        });
    }

    /// Moves one end and shows the frame where the clip will begin or finish.
    fn trim(&mut self, is_start: bool, to: f64, cx: &mut Context<Self>) {
        self.edit(cx, |e| {
            e.playing = false;
            if is_start {
                e.start = to.min(e.end - 0.5).max(0.0);
                e.position = 0.0;
            } else {
                e.end = to.max(e.start + 0.5).min(e.duration);
                e.position = e.length();
            }
        });
    }

    /// Puts the newest frame on screen and frees the one before it.
    fn update_preview(&mut self, window: &mut Window) {
        if let Some(image) = self.state.editor.frame.take().and_then(to_image)
            && let Some(old) = self.preview.replace(image)
        {
            let _ = window.drop_image(old);
        }
    }

    /// Asks for pictures as large as the place they fill, so they are never enlarged.
    fn measure_preview(&mut self, area: (u32, u32), cx: &mut Context<Self>) {
        if self.preview_area == area || area.0 < 2 || area.1 < 2 {
            return;
        }
        self.preview_area = area;
        cx.spawn(async move |this, cx| {
            // While the window is being resized only the last size matters.
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let _ = this.update(cx, |this, _| {
                if this.preview_area == area {
                    this.dispatch(Action::EditorScreen(area.0, area.1));
                }
            });
        })
        .detach();
    }

    fn preview_panel(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.state.editor;
        let length = e.length();
        let title = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(e.title.clone()),
            )
            .child(button(
                "undo",
                "Deshacer",
                false,
                e.undo.can_undo() && !e.loading,
                cx.listener(|this, _, _, cx| this.step_edit(true, cx)),
            ))
            .child(button(
                "redo",
                "Rehacer",
                false,
                e.undo.can_redo() && !e.loading,
                cx.listener(|this, _, _, cx| this.step_edit(false, cx)),
            ))
            .child(button(
                "open-other",
                "Abrir otro video",
                false,
                !e.loading && !e.exporting,
                cx.listener(|this, _, _, cx| this.pick_file(Pick::Video, cx)),
            ));
        let measured = view.clone();
        let screen = div()
            .flex_1()
            .min_h_0()
            .relative()
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(0x000000))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let pixels = |side: gpui::Pixels| {
                            (f32::from(side) * window.scale_factor()).round() as u32
                        };
                        let area = (pixels(bounds.size.width), pixels(bounds.size.height));
                        measured.update(cx, |this, cx| this.measure_preview(area, cx));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(self.preview.clone().map(|image| {
                img(ImageSource::Render(image))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }));
        let share = if length > 0.0 {
            (e.position / length) as f32
        } else {
            0.0
        };
        let seek = slider(
            "seek",
            share,
            set(view, |e, share: f32| {
                e.playing = false;
                e.position = share as f64 * e.length();
            }),
        );
        let controls = div()
            .flex()
            .items_center()
            .gap_3()
            .child(button(
                "play",
                if e.playing { "Pausa" } else { "Reproducir" },
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.edit(cx, |e| {
                        e.playing = !e.playing;
                        if e.playing && e.position > e.length() - 0.2 {
                            e.position = 0.0;
                        }
                    })
                }),
            ))
            .child(div().text_sm().text_color(rgb(theme::MUTED)).child(format!(
                "{} / {}",
                clock(e.position),
                clock(length)
            )));
        pane()
            .child(title)
            .child(screen)
            .child(seek)
            .child(controls)
            .into_any_element()
    }

    /// One end of the clip: its time, small steps and "here".
    fn trim_row(&self, is_start: bool, cx: &mut Context<Self>) -> AnyElement {
        const STEPS: [(&str, f64); 4] =
            [("−1 s", -1.0), ("−0,1", -0.1), ("+0,1", 0.1), ("+1 s", 1.0)];
        let e = &self.state.editor;
        let (name, value) = if is_start {
            ("Inicio", e.start)
        } else {
            ("Fin", e.end)
        };
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_1()
            .child(div().w(px(44.)).text_sm().child(name))
            .child(
                div()
                    .flex_1()
                    .min_w(px(48.))
                    .text_sm()
                    .text_color(rgb(theme::MUTED))
                    .child(clock(value)),
            )
            .children(STEPS.iter().enumerate().map(|(i, (label, step))| {
                small_button(
                    ElementId::NamedInteger(name.into(), i as u64),
                    label,
                    cx.listener(move |this, _, _, cx| this.trim(is_start, value + step, cx)),
                )
            }))
            .child(small_button(
                ElementId::NamedInteger(name.into(), 9),
                "Aquí",
                cx.listener(move |this, _, _, cx| {
                    let e = &this.state.editor;
                    this.trim(is_start, e.start + e.position, cx)
                }),
            ))
            .into_any_element()
    }

    fn cue_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.state.editor;
        let selected = self.selected_cue();
        let now = e.start + e.position;
        div()
            .id("cues")
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(170.))
            .overflow_y_scroll()
            .children(
                e.cues
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| (e.start..e.end).contains(&((c.start + c.end) / 2.0)))
                    .map(|(i, cue)| {
                        let spoken = (cue.start..cue.end).contains(&now);
                        let (background, border) = if selected == Some(i) {
                            (theme::RAISED, theme::ACCENT)
                        } else {
                            (theme::PANEL, theme::BORDER)
                        };
                        div()
                            .id(ElementId::NamedInteger("cue".into(), i as u64))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .cursor_pointer()
                            .bg(rgb(background))
                            .border_1()
                            .border_color(rgb(border))
                            .hover(|s| s.bg(rgb(theme::HOVER)))
                            .on_click(cx.listener(move |this, _, _, cx| this.select_cue(i, cx)))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(44.))
                                    .text_xs()
                                    .text_color(rgb(if spoken {
                                        theme::ACCENT
                                    } else {
                                        theme::FAINT
                                    }))
                                    .child(clock(cue.start - e.start)),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(cue.text.clone()))
                            .child(
                                div()
                                    .id(ElementId::NamedInteger("cue-remove".into(), i as u64))
                                    .flex_shrink_0()
                                    .p_0p5()
                                    .rounded_sm()
                                    .hover(|d| d.bg(rgb(theme::ERROR_SOFT)))
                                    .child(icon("close").text_color(rgb(theme::MUTED)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.remove_cue(i, cx)
                                    })),
                            )
                    }),
            )
            .into_any_element()
    }

    fn text_section(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> gpui::Div {
        let e = &self.state.editor;
        let panel = section("Subtítulos y textos").child(checkbox(
            "edit-subtitles",
            "Mostrar en el video",
            e.subtitles,
            true,
            set(view, |e, on| e.subtitles = on),
        ));
        if !e.subtitles {
            return panel;
        }
        panel
            .child(segmented(
                "text-size",
                &TEXT_SIZES,
                e.text_size,
                true,
                set(view, |e, i| e.text_size = i),
            ))
            .child(segmented(
                "text-position",
                &TEXT_POSITIONS,
                e.text_position,
                true,
                set(view, |e, i| e.text_position = i),
            ))
            .child(self.look_controls(LookOf::Editor, true, cx))
            .child(if e.cues.is_empty() {
                caption("Este video no tiene texto todavía. Agrega el que quieras.")
                    .into_any_element()
            } else {
                self.cue_list(cx)
            })
            .when(self.selected_cue().is_some(), |d| {
                d.child(caption("Corrige la línea elegida:"))
                    .child(self.cue_input.clone())
            })
            .child(button(
                "add-cue",
                "Agregar texto en este punto",
                false,
                true,
                cx.listener(|this, _, _, cx| this.add_cue(cx)),
            ))
    }

    fn sound_section(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> gpui::Div {
        let e = &self.state.editor;
        let panel = section("Sonido")
            .child(labelled("Volumen del video", percent(e.voice)))
            .child(slider(
                "voice",
                e.voice / MAX_VOLUME,
                set(view, |e, share| e.voice = volume(share)),
            ));
        match &e.music {
            Some(path) => panel
                .child(file_row(
                    path,
                    "remove-music",
                    cx.listener(|this, _, _, cx| this.edit(cx, |e| e.music = None)),
                ))
                .child(labelled("Volumen de la música", percent(e.music_volume)))
                .child(slider(
                    "music",
                    e.music_volume / MAX_VOLUME,
                    set(view, |e, share| e.music_volume = volume(share)),
                )),
            None => panel.child(button(
                "add-music",
                "Agregar música…",
                false,
                true,
                cx.listener(|this, _, _, cx| this.pick_file(Pick::Music, cx)),
            )),
        }
    }

    fn picture_section(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> gpui::Div {
        let e = &self.state.editor;
        let panel = section("Imagen o logo");
        match &e.picture {
            Some(path) => panel
                .child(file_row(
                    path,
                    "remove-picture",
                    cx.listener(|this, _, _, cx| this.edit(cx, |e| e.picture = None)),
                ))
                .child(segmented(
                    "picture-place",
                    &PICTURE_PLACES,
                    e.picture_place,
                    true,
                    set(view, |e, i| e.picture_place = i),
                ))
                .child(labelled("Tamaño", percent(e.picture_width)))
                .child(slider(
                    "picture-width",
                    e.picture_width,
                    set(view, |e, share: f32| e.picture_width = share.max(0.05)),
                )),
            None => panel.child(button(
                "add-picture",
                "Agregar imagen…",
                false,
                true,
                cx.listener(|this, _, _, cx| this.pick_file(Pick::Picture, cx)),
            )),
        }
    }

    fn options_panel(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.state.editor;
        let trim = section("Recorte")
            .child(self.trim_row(true, cx))
            .child(self.trim_row(false, cx))
            .child(caption("«Aquí» corta en el punto que estás viendo"));
        let format = section("Formato")
            .child(segmented(
                "edit-layout",
                &LAYOUTS,
                e.layout_index,
                true,
                set(view, |e, i| e.layout_index = i),
            ))
            .when(e.layout_index == 3, |d| {
                d.child(caption("Dónde está la cámara en el video original"))
                    .child(segmented(
                        "edit-camera",
                        &CAMERA_POSITIONS,
                        e.camera_index,
                        true,
                        set(view, |e, i| e.camera_index = i),
                    ))
            })
            .when(e.layout_index == 3 && e.camera_index == CAMERA_DRAWN, |d| {
                d.child(camera_picker(
                    "edit-camera-place",
                    e.whole.as_ref(),
                    e.camera_box,
                    true,
                    view,
                    |this, place, cx| {
                        this.edit(cx, |e| {
                            e.playing = false;
                            e.camera_box = place;
                        })
                    },
                ))
            })
            .child(caption("Calidad al guardar"))
            .child(segmented(
                "edit-quality",
                &QUALITIES,
                e.quality_index,
                true,
                set(view, |e, i| e.quality_index = i),
            ))
            .child(caption(QUALITY_HINT));
        let sections = [
            trim,
            format,
            self.text_section(view, cx),
            self.sound_section(view, cx),
            self.picture_section(view, cx),
        ];
        div()
            .id("edit-options")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_5()
            .overflow_y_scroll()
            .children(divided(sections))
            .into_any_element()
    }

    fn export_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.state.editor;
        let main_button = if e.exporting {
            danger_button(
                "cancel-export",
                "Cancelar",
                true,
                cx.listener(|this, _, _, _| this.dispatch(Action::EditorCancelExport)),
            )
            .into_any_element()
        } else {
            button(
                "export",
                "Guardar video",
                true,
                !e.loading,
                cx.listener(|this, _, _, cx| {
                    this.pause_preview();
                    this.dispatch(Action::EditorExport);
                    cx.notify();
                }),
            )
            .into_any_element()
        };
        block()
            .flex_shrink_0()
            .pt_4()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .when(!e.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(e.status.clone()),
                )
            })
            .child(div().flex().flex_wrap().gap_2().child(main_button).when(
                e.exported.is_some() && !e.exporting,
                |d| {
                    d.child(button(
                        "play-export",
                        "Ver",
                        false,
                        true,
                        cx.listener(|this, _, _, _| this.dispatch(Action::EditorPlayExport)),
                    ))
                    .child(button(
                        "post-export",
                        "Publicar",
                        false,
                        true,
                        cx.listener(|this, _, _, cx| {
                            if let Some(path) = this.state.editor.exported.clone() {
                                this.pause_preview();
                                this.tab = crate::shell::window::Tab::Social;
                                this.social_page = 0;
                                this.dispatch(Action::PublishVideo(path));
                                cx.notify();
                            }
                        }),
                    ))
                    .child(button(
                        "reveal-export",
                        "Carpeta",
                        false,
                        true,
                        cx.listener(|this, _, _, _| this.dispatch(Action::EditorRevealExport)),
                    ))
                },
            ))
            .into_any_element()
    }

    pub(crate) fn pick_editor_video(&mut self, cx: &mut Context<Self>) {
        let e = &self.state.editor;
        if !e.loading && !e.exporting {
            self.pick_file(Pick::Video, cx);
        }
    }

    fn empty_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.state.editor;
        let message = if e.loading {
            e.status.clone()
        } else {
            "Arrastra aquí un video o un clip".into()
        };
        let area = div()
            .id("editor-empty")
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_3()
            .relative()
            .children(cut_marks())
            .child(div().text_lg().child(message))
            .child(caption(
                "También puedes pulsar «Editar» en cualquiera de los clips que generes",
            ))
            .child(button_with_key(
                "open-video",
                "Abrir un video…",
                Some(OPEN_KEY),
                true,
                !e.loading,
                cx.listener(|this, _, _, cx| this.pick_file(Pick::Video, cx)),
            ));
        div()
            .size_full()
            .p(px(self.screen.padding()))
            .child(area)
            .into_any_element()
    }

    pub(crate) fn render_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.update_preview(window);
        if !self.state.editor.open {
            return self.empty_editor(cx);
        }
        let view = cx.entity();
        let preview = self.preview_panel(&view, cx);
        let options = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.options_panel(&view, cx))
            .child(self.export_panel(cx))
            .into_any_element();
        // A tall and narrow window shows the video above its options.
        if !self.screen.split() && self.screen.height >= 720. {
            return div()
                .size_full()
                .p(px(self.screen.padding()))
                .flex()
                .flex_col()
                .gap_4()
                .child(div().h(relative(0.46)).flex_shrink_0().child(preview))
                .child(div().flex_1().min_h_0().child(options))
                .into_any_element();
        }
        self.panes(
            ["Video", "Ajustes"],
            [preview, options],
            Side::Second,
            0.4,
            cx,
        )
    }
}
