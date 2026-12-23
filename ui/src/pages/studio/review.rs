//! The moments the AI found, before they are cut: watch them, take some away, move their
//! ends and correct their titles. It takes the place of the activity in "Crear clips".

use gpui::{
    AnyElement, Context, ElementId, FontWeight, ImageSource, IntoElement, ObjectFit, ParentElement,
    Styled, StyledImage, Window, div, img, prelude::*, px, rgb,
};

use crate::pages::editor::{clock, to_image};
use crate::parts::icons::icon;
use crate::parts::theme;
use crate::parts::widgets::{
    Reachable, block, button, caption, heading, quiet_button, small_button,
};
use crate::shell::window::MainWindow;
use crate::state::{Action, Candidate, ReviewState};

/// Height of the picture.
const SCREEN: (f32, f32) = (120., 300.);
/// What the rest of the page takes from the height of the window.
const AROUND: f32 = 640.;
/// Of the shortest clip, in seconds.
const SHORTEST: f64 = 2.0;

impl MainWindow {
    fn change_review(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ReviewState)) {
        change(&mut self.state.studio.review);
        self.dispatch(Action::ReviewChanged);
        cx.notify();
    }

    /// The title typed goes straight to the moment on screen.
    pub(crate) fn title_typed(&mut self, text: String, cx: &mut Context<Self>) {
        let review = &mut self.state.studio.review;
        // While the field still has the title of another one, nothing was typed.
        if self.review_shown != Some((review.id, review.selected)) {
            return;
        }
        if let Some(item) = review.items.get_mut(review.selected)
            && item.title != text
        {
            item.title = text;
            cx.notify();
        }
    }

    fn move_end(&mut self, is_start: bool, step: f64, cx: &mut Context<Self>) {
        self.change_review(cx, |r| {
            r.playing = false;
            let Some(item) = r.items.get_mut(r.selected) else {
                return;
            };
            item.trim(is_start, step, SHORTEST);
            r.position = if is_start { 0.0 } else { item.end - item.start };
        });
    }

    fn end_row(&self, is_start: bool, item: &Candidate, cx: &mut Context<Self>) -> AnyElement {
        const STEPS: [(&str, f64); 4] =
            [("−5 s", -5.0), ("−1 s", -1.0), ("+1 s", 1.0), ("+5 s", 5.0)];
        let (name, value) = if is_start {
            ("Empieza", item.start)
        } else {
            ("Termina", item.end)
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().text_sm().child(name))
            .child(
                div()
                    .w(px(64.))
                    .text_sm()
                    .text_color(rgb(theme::MUTED))
                    .child(clock(value)),
            )
            .children(STEPS.iter().enumerate().map(|(i, (label, step))| {
                small_button(
                    ElementId::NamedInteger(name.into(), i as u64),
                    label,
                    cx.listener(move |this, _, _, cx| this.move_end(is_start, *step, cx)),
                )
            }))
            .into_any_element()
    }

    fn candidate_row(&self, i: usize, item: &Candidate, cx: &mut Context<Self>) -> AnyElement {
        let active = self.state.studio.review.selected == i;
        let mark = div()
            .id(ElementId::NamedInteger("keep".into(), i as u64))
            .reachable()
            .flex_shrink_0()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .border_1()
            .border_color(rgb(if item.keep {
                theme::ACCENT
            } else {
                theme::FAINT
            }))
            .cursor_pointer()
            .when(item.keep, |d| {
                d.bg(rgb(theme::ACCENT))
                    .child(icon("check").text_color(rgb(theme::ON_ACCENT)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(item) = this.state.studio.review.items.get_mut(i) {
                    item.keep = !item.keep;
                }
                cx.notify();
            }));
        let secs = (item.end - item.start).round();
        let mut detail = format!("{} · {secs:.0} s", clock(item.start));
        if let Some(score) = item.score {
            detail = format!("{score} sobre 100 · {detail}");
        }
        if self.state.studio.videos.len() > 1 {
            detail = format!("{detail} · {}", item.source);
        }
        div()
            .id(ElementId::NamedInteger("moment".into(), i as u64))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(if active {
                theme::RAISED
            } else {
                theme::BACKGROUND
            }))
            .border_1()
            .border_color(rgb(if active { theme::ACCENT } else { theme::BORDER }))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(theme::HOVER)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_review(cx, |r| {
                    r.selected = i;
                    r.position = 0.0;
                    r.playing = false;
                })
            }))
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!item.keep, |d| d.text_color(rgb(theme::MUTED)))
                    .child(div().text_sm().truncate().child(item.title.clone()))
                    .child(caption(detail).truncate()),
            )
            .into_any_element()
    }

    pub(crate) fn review_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(image) = self.state.studio.review.frame.take().and_then(to_image)
            && let Some(old) = self.review_picture.replace(image)
        {
            let _ = window.drop_image(old);
        }
        let review = &self.state.studio.review;
        let (id, selected) = (review.id, review.selected);
        let Some(item) = review.items.get(selected).cloned() else {
            return div().into_any_element();
        };
        if self.review_shown != Some((id, selected)) {
            let title = item.title.clone();
            self.title_input
                .update(cx, |input, cx| input.set_text(title, cx));
            self.review_shown = Some((id, selected));
        }
        let review = &self.state.studio.review;
        let total = review.items.len();
        let kept = review.items.iter().filter(|i| i.keep).count();
        let all = kept == total;
        let playing = review.playing;

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(heading("Elige qué momentos se cortan"))
                    .child(caption(format!("{kept} de {total} elegidos"))),
            )
            .child(quiet_button(
                "review-all",
                if all { "Quitar todos" } else { "Elegir todos" },
                cx.listener(move |this, _, _, cx| {
                    for item in &mut this.state.studio.review.items {
                        item.keep = !all;
                    }
                    cx.notify();
                }),
            ));
        // Beside a tall picture there is room for the rest.
        let tall = self.review_picture.as_ref().is_some_and(|image| {
            let size = image.size(0);
            size.height > size.width
        });
        // The moments and the button to cut them stay in sight.
        let height = (self.screen.height - AROUND).clamp(SCREEN.0, SCREEN.1);
        let screen = div()
            .flex_shrink_0()
            .h(px(height))
            .when(tall, |d| d.w(px(height * 9. / 16.)))
            .relative()
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(0x000000))
            .children(self.review_picture.clone().map(|image| {
                img(ImageSource::Render(image))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }));
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(button(
                "review-play",
                if playing { "Pausa" } else { "Ver momento" },
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.change_review(cx, |r| {
                        r.playing = !r.playing;
                        let length = r.items.get(r.selected).map_or(0.0, |i| i.end - i.start);
                        if r.playing && r.position > length - 0.5 {
                            r.position = 0.0;
                        }
                    })
                }),
            ))
            .child(self.end_row(true, &item, cx))
            .child(self.end_row(false, &item, cx));
        let words = div()
            .id("review-words")
            .flex_shrink_0()
            .max_h(px(if tall { 130. } else { 66. }))
            .overflow_y_scroll()
            .child(caption(match item.words() {
                words if words.is_empty() => "Aquí no se dice nada".to_string(),
                words => format!("«{words}»"),
            }));
        let rows: Vec<AnyElement> = self
            .state
            .studio
            .review
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| self.candidate_row(i, item, cx))
            .collect();
        block()
            .id("review")
            .overflow_y_scroll()
            .pt_5()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .flex_1()
            .min_h_0()
            .child(header)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .gap_3()
                    .when(!tall, |d| d.flex_col())
                    .child(screen)
                    .child(
                        div()
                            .when(tall, |d| d.flex_1().min_w_0())
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(self.title_input.clone())
                            .child(controls)
                            .child(words),
                    ),
            )
            .child(
                div()
                    .id("moments")
                    .flex_1()
                    .min_h(px(90.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(div().font_weight(FontWeight::MEDIUM).child(button(
                "review-done",
                match kept {
                    0 => "Elige al menos un momento".to_string(),
                    1 => "Cortar 1 clip".to_string(),
                    n => format!("Cortar {n} clips"),
                },
                true,
                kept > 0,
                cx.listener(|this, _, _, cx| {
                    this.state.studio.review.playing = false;
                    this.dispatch(Action::ReviewDone);
                    cx.notify();
                }),
            )))
            .into_any_element()
    }
}
