//! The clips that are ready: their buttons and what the user thinks of each one.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, rgb, transparent_black,
};

use super::SIDE;
use crate::pages::history::thumb;
use crate::parts::icons::icon;
use crate::parts::theme;
use crate::parts::widgets::{Reachable, caption, icon_button, small_button};
use crate::shell::window::{MainWindow, Tab};
use crate::state::{Action, CLIP_REASONS, ClipResult};

impl MainWindow {
    /// "¿Te sirve?": the answer teaches the AI what to look for in the next videos.
    pub(super) fn clip_answer(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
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

    pub(super) fn results_list(&self, cx: &mut Context<Self>) -> AnyElement {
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
}
