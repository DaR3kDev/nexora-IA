//! The video as it will be: the newest frame, its size and the controls.

use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, FontWeight, ImageSource, IntoElement, ObjectFit, ParentElement,
    Styled, StyledImage, Window, canvas, div, img, rgb,
};

use super::{Pick, clock, set, to_image};
use crate::parts::theme;
use crate::parts::widgets::{button, pane, slider};
use crate::shell::window::MainWindow;
use crate::state::Action;

impl MainWindow {
    /// Puts the newest frame on screen and frees the one before it.
    pub(super) fn update_preview(&mut self, window: &mut Window) {
        if let Some(image) = self.state.editor.frame.take().and_then(to_image)
            && let Some(old) = self.preview.replace(image)
        {
            let _ = window.drop_image(old);
        }
    }

    /// Asks for pictures as large as the place they fill, so they are never enlarged.
    pub(super) fn measure_preview(&mut self, area: (u32, u32), cx: &mut Context<Self>) {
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

    pub(super) fn preview_panel(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> AnyElement {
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
}
