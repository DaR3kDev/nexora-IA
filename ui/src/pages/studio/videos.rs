//! The list of videos to cut.

use gpui::{
    AnyElement, Context, ElementId, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
    transparent_black,
};

use crate::parts::icons::icon;
use crate::parts::theme;
use crate::parts::widgets::{Reachable, caption, cut_marks, key_cap};
use crate::shell::keys::OPEN_KEY;
use crate::shell::window::MainWindow;
use crate::state::Action;

impl MainWindow {
    pub(super) fn video_list(&self, cx: &mut Context<Self>) -> AnyElement {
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
}
