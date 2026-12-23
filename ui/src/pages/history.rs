//! "Mis clips" page: the clips of every job, to find, watch, edit or publish them again.

use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, IntoElement, ObjectFit, ParentElement, Styled,
    StyledImage, div, prelude::*, px, rems, rgb,
};

use crate::parts::icons::icon;
use crate::parts::picture::Picture;
use crate::parts::theme;
use crate::parts::widgets::{button, caption, empty, icon_button, small_button};
use crate::shell::window::{MainWindow, Tab};
use crate::state::{Action, HISTORY_PAGE, PastClip, searchable};

/// Height of the picture: tall and wide clips fit in the same place.
const THUMB: f32 = 176.;
/// Narrowest a clip gets before there is one less in each row.
const TILE: f32 = 280.;

/// The picture on top of the card of a clip.
pub(crate) fn thumb(picture: Option<&Picture>) -> Div {
    div()
        .flex_shrink_0()
        .w_full()
        .h(rems(THUMB / 16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_t(px(7.))
        .overflow_hidden()
        .bg(rgb(0x000000))
        .map(|d| match picture {
            Some(picture) => d.child(picture.draw().size_full().object_fit(ObjectFit::Contain)),
            None => d.child(icon("play").text_color(rgb(theme::FAINT))),
        })
}

impl MainWindow {
    /// How many cards of a clip fit side by side.
    pub(crate) fn tiles(&self, room: f32) -> u16 {
        let tile = TILE * self.screen.scale();
        ((room + 12.) / (tile + 12.)).floor().max(1.) as u16
    }

    /// Positions of the clips that match the search, as many as are on screen.
    fn past_shown(&self, cx: &Context<Self>) -> (Vec<usize>, usize) {
        let query = searchable(&self.history_input.read(cx).text());
        let clips = &self.state.history.clips;
        let mut found: Vec<usize> = (0..clips.len())
            .filter(|&i| clips[i].matches(&query))
            .collect();
        let total = found.len();
        found.truncate(self.history_count);
        (found, total)
    }

    /// Asks for the pictures that are missing on screen.
    pub(crate) fn history_pictures(&mut self, cx: &mut Context<Self>) {
        let clips = &self.state.history.clips;
        let missing: Vec<_> = self
            .past_shown(cx)
            .0
            .into_iter()
            .map(|i| &clips[i])
            .filter(|p| p.here && p.picture.is_none())
            .map(|p| p.clip.path.clone())
            .collect();
        self.history_seen = self.state.history.changed;
        // The question was about the clip that was in that place.
        if matches!(self.confirming, Some(("forget", _))) {
            self.confirming = None;
        }
        if !missing.is_empty() {
            self.dispatch(Action::HistoryPictures(missing));
        }
        cx.notify();
    }

    pub(crate) fn history_typed(&mut self, cx: &mut Context<Self>) {
        self.history_count = HISTORY_PAGE;
        self.history_pictures(cx);
    }

    fn past_card(&self, i: usize, past: &PastClip, cx: &mut Context<Self>) -> AnyElement {
        let clip = &past.clip;
        let mut detail = format!("{} · {}", clip.length(), past.when);
        if let Some(score) = clip.score {
            detail = format!("{score} sobre 100 · {detail}");
        }
        let (watch, forget) = (clip.path.clone(), clip.path.clone());
        let thumb = thumb(past.picture.as_ref())
            .id(ElementId::NamedInteger("past-watch".into(), i as u64))
            .when(past.here, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dispatch(Action::OpenClip(watch.clone()));
                        cx.notify();
                    }))
            });
        let asked = self.confirming == Some(("forget", i));
        let buttons = if past.here {
            self.clip_buttons(i, clip, cx)
        } else {
            div().flex().items_center().gap_1()
        };
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .child(thumb)
            .child(
                div()
                    .min_w_0()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .when(!past.here, |d| d.text_color(rgb(theme::MUTED)))
                            .child(clip.title.clone()),
                    )
                    .child(caption(detail).truncate())
                    .child(
                        caption(if asked {
                            "Sale de esta lista, pero el video no se borra".into()
                        } else if past.here {
                            clip.source.clone()
                        } else {
                            "El video ya no está donde se guardó".into()
                        })
                        .truncate(),
                    )
                    .child(buttons.pt_2().child(div().flex_1()).child({
                        let id = ElementId::NamedInteger("forget".into(), i as u64);
                        let press = cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if this.confirmed(("forget", i)) {
                                this.dispatch(Action::ForgetClip(forget.clone()));
                            }
                            cx.notify();
                        });
                        if asked {
                            small_button(id, "¿Quitar?", press).into_any_element()
                        } else {
                            icon_button(id, "close", "Quitar de la lista", press).into_any_element()
                        }
                    })),
            )
            .into_any_element()
    }

    pub(crate) fn render_history(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let history = &self.state.history;
        if history.clips.is_empty() {
            return if history.loaded {
                empty(
                    "Todavía no hay clips",
                    "Los que saques en «Crear clips», «Directos de Kick» y «Editar video» se quedan aquí.",
                )
                .size_full()
                .gap_3()
                .child(button(
                    "history-start",
                    "Crear clips",
                    true,
                    true,
                    cx.listener(|this, _, _, cx| this.go_to(Tab::Studio, cx)),
                ))
                .into_any_element()
            } else {
                empty("Buscando tus clips…", "")
                    .size_full()
                    .into_any_element()
            };
        }
        let (shown, total) = self.past_shown(cx);
        let cards: Vec<AnyElement> = shown
            .iter()
            .map(|&i| self.past_card(i, &self.state.history.clips[i], cx))
            .collect();
        let count = match total {
            1 => "1 clip".to_string(),
            n => format!("{n} clips"),
        };
        let pad = self.screen.padding();
        div()
            .id("history")
            .size_full()
            .p(px(pad))
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .child(caption(count).flex_shrink_0())
            .when(total == 0, |d| {
                d.child(empty(
                    "Ningún clip coincide",
                    "Prueba con otra palabra del título, del video o de lo que se dice",
                ))
            })
            .child(
                div()
                    .flex_shrink_0()
                    .grid()
                    .grid_cols(self.tiles(self.screen.page() - 2. * pad))
                    .gap_3()
                    .children(cards),
            )
            .when(total > shown.len(), |d| {
                d.child(div().flex_shrink_0().flex().justify_center().child(button(
                    "history-more",
                    "Ver más",
                    false,
                    true,
                    cx.listener(|this, _, _, cx| {
                        this.history_count += HISTORY_PAGE;
                        this.history_pictures(cx);
                    }),
                )))
            })
            .into_any_element()
    }
}
