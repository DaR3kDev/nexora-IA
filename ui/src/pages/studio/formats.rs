//! The formats of a clip, each shown with the video of the user.

use gpui::{
    AnyElement, Context, ElementId, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
};

use super::shape;
use crate::parts::theme;
use crate::parts::widgets::{Reachable, caption};
use crate::shell::window::MainWindow;
use crate::state::LAYOUTS;

impl MainWindow {
    /// The formats, each with the user's own video in it once there is one.
    pub(super) fn layout_choice(&self, cx: &mut Context<Self>) -> AnyElement {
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
}
