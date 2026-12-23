//! "Kick" page: bring a recorded stream by its link, and the streamers whose new streams
//! become clips on their own.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, rems, rgb,
};

use crate::parts::download::download_row;
use crate::parts::icons::icon;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    Reachable, badge, button, caption, danger_button, empty, field, heading, list_row, pane,
};
use crate::shell::layout::Side;
use crate::shell::window::MainWindow;
use crate::state::{Action, KickChannel};

mod followed;
mod stretch;
use self::stretch::{estimate, length, stretch, strip};

/// 5975934 as "5,9 M", 59618 as "59.618".
fn count(n: u64) -> String {
    if n >= 1_000_000 {
        // Cut, not rounded: nobody has the followers they still lack.
        return format!("{},{} M", n / 1_000_000, n / 100_000 % 10).replace(",0 ", " ");
    }
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

/// Share of the page for the streamers that are followed.
const SIDE: f32 = 0.42;

/// The photo of a channel or, without one, its first letter.
fn photo(channel: Option<&KickChannel>, slug: &str, size: f32) -> AnyElement {
    if let Some(picture) = channel.and_then(|c| c.photo.as_ref()) {
        return picture
            .draw()
            .size(px(size))
            .flex_shrink_0()
            .rounded_full()
            .into_any_element();
    }
    let letter = slug.chars().next().unwrap_or('?').to_uppercase();
    div()
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(theme::HOVER))
        .text_color(rgb(theme::MUTED))
        .text_size(px(size * 0.4))
        .child(letter.to_string())
        .into_any_element()
}

/// The name as the streamer writes it, with Kick's mark if it is verified.
fn name(channel: Option<&KickChannel>, slug: &str) -> Div {
    let shown = channel.map_or(slug, |c| c.name.as_str()).to_string();
    div()
        .flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .child(div().min_w_0().truncate().child(shown))
        .when(channel.is_some_and(|c| c.verified), |d| {
            d.child(icon("done").size(px(14.)).text_color(rgb(theme::MUTED)))
        })
}

fn join(parts: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join(" · ")
}

impl MainWindow {
    pub(crate) fn kick_search(&mut self, cx: &mut Context<Self>) {
        if !self.state.kick.busy {
            let text = self.kick_link.read(cx).text();
            self.dispatch(Action::KickSearch(text));
            cx.notify();
        }
    }

    pub(crate) fn kick_follow(&mut self, cx: &mut Context<Self>) {
        if !self.state.kick.busy {
            let text = self.kick_channel.read(cx).text();
            self.kick_channel.update(cx, |i, cx| i.set_text("", cx));
            self.dispatch(Action::KickFollow(text));
            cx.notify();
        }
    }

    /// Lists the streams of a channel that is already on the page.
    fn kick_open(&mut self, channel: String, cx: &mut Context<Self>) {
        if !self.state.kick.busy {
            self.pane = 0;
            self.kick_link.update(cx, |i, cx| i.set_text(&channel, cx));
            self.dispatch(Action::KickSearch(channel));
            cx.notify();
        }
    }

    fn kick_download(&mut self, clips: bool, cx: &mut Context<Self>) {
        let from = self.kick_from.read(cx).text();
        let to = self.kick_to.read(cx).text();
        self.dispatch(Action::KickDownload { from, to, clips });
        cx.notify();
    }

    fn kick_wide(&self) -> bool {
        self.screen.main(SIDE) >= 960.
    }

    /// Quality, stretch and the buttons for the stream that is open.
    fn kick_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = &self.state.kick;
        if let Some(download) = &k.download {
            return div()
                .flex()
                .flex_col()
                .gap_3()
                .pt_1()
                .child(download_row(download))
                .child(div().flex().justify_end().child(danger_button(
                    "kick-cancel",
                    "Cancelar",
                    true,
                    cx.listener(|this, _, _, _| this.dispatch(Action::KickCancel)),
                )))
                .into_any_element();
        }
        let from = self.kick_from.read(cx).text();
        let to = self.kick_to.read(cx).text();
        let chosen = stretch(k, &from, &to);
        let ready = !k.busy && chosen.is_ok();
        let (about, strip) = match &chosen {
            Ok(s) => (estimate(k, s), strip(s)),
            Err(why) => (why.to_string(), None),
        };
        let qualities = k.qualities.iter().enumerate().map(|(i, (name, _))| {
            let active = i == k.quality;
            div()
                .id(ElementId::NamedInteger("kick-quality".into(), i as u64))
                .px_3()
                .py_1()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .bg(rgb(if active { theme::HOVER } else { theme::PANEL }))
                .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                .border_1()
                .border_color(rgb(if active { theme::ACCENT } else { theme::BORDER }))
                .reachable()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state.kick.quality = i;
                    cx.notify();
                }))
                .child(name.clone())
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(field(
                "Calidad",
                div().flex().flex_wrap().gap_1().children(qualities),
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field("Desde", self.kick_from.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field("Hasta", self.kick_to.clone())),
                    ),
            )
            .children(strip)
            .child(caption(about))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button(
                        "kick-clips",
                        "Descargar y sacar clips",
                        true,
                        ready,
                        cx.listener(|this, _, _, cx| this.kick_download(true, cx)),
                    ))
                    .child(button(
                        "kick-save",
                        "Solo descargar",
                        false,
                        ready,
                        cx.listener(|this, _, _, cx| this.kick_download(false, cx)),
                    )),
            )
            .into_any_element()
    }

    /// Whose streams are listed. The banner is a small picture of its own: across the page, a
    /// loud one takes over and covers what is next to it.
    fn kick_header(&self, cx: &mut Context<Self>) -> Option<Div> {
        let k = &self.state.kick;
        let slug = k.open.as_ref()?;
        let c = k.channels.get(slug)?;
        let room = self.screen.main(SIDE);
        let banner = c.banner.as_ref().filter(|_| {
            (k.selected.is_none() || self.kick_wide()) && !self.screen.short() && room >= 540.
        });
        let followed = k.streamers.iter().any(|s| &s.channel == slug);
        let followers = match c.followers {
            0 => String::new(),
            1 => "1 seguidor".into(),
            n => format!("{} seguidores", count(n)),
        };
        let (state, about) = match c.live {
            Some(people) => (
                Some(badge(
                    join([
                        "En directo".into(),
                        format!("{} viendo", count(people)),
                        c.category.clone(),
                    ]),
                    Tone::Accent,
                )),
                String::new(),
            ),
            None => (None, join([followers, c.category.clone()])),
        };
        let channel = slug.clone();
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(name(Some(c), slug).font_weight(FontWeight::MEDIUM))
                    .when(state.is_some() || !about.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .children(state)
                                .child(caption(about).min_w_0().truncate()),
                        )
                    }),
            )
            // As wide as four times its height: it is cut from the middle.
            .children(banner.map(|picture| {
                div()
                    .flex_shrink_0()
                    .w(px(224.))
                    .h(px(56.))
                    .overflow_hidden()
                    .child(picture.draw().w(px(224.)).h(px(56.)).rounded_lg())
            }))
            .child(if followed {
                caption("Lo sigues").into_any_element()
            } else {
                button(
                    "kick-follow-open",
                    "Seguir",
                    false,
                    !k.busy,
                    cx.listener(move |this, _, _, cx| {
                        this.dispatch(Action::KickFollow(channel.clone()));
                        cx.notify();
                    }),
                )
                .into_any_element()
            });
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_3()
                .py_2()
                .child(photo(Some(c), slug, 56.))
                .child(words),
        )
    }

    fn kick_streams(&self, cx: &mut Context<Self>) -> AnyElement {
        let header = self.kick_header(cx);
        let k = &self.state.kick;
        let list = k.items.iter().enumerate().map(|(i, item)| {
            let active = k.selected == Some(i);
            let views = match item.views {
                0 => String::new(),
                1 => "1 vista".into(),
                n => format!("{} vistas", count(n)),
            };
            let about = join([item.category.clone(), views]);
            let (day, month) = item.date.split_once(' ').unwrap_or_default();
            list_row(
                ElementId::NamedInteger("kick-stream".into(), i as u64),
                active,
            )
            .flex()
            .items_center()
            .gap_3()
            .h(px(56.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.dispatch(Action::KickSelect(i));
                cx.notify();
            }))
            .when(!day.is_empty(), |d| {
                d.child(
                    div()
                        .w(px(28.))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(day.to_string()),
                        )
                        .child(caption(month.to_string())),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().text_sm().truncate().child(item.title.clone()))
                    .when(!about.is_empty(), |d| d.child(caption(about).truncate())),
            )
            .when(item.secs > 0.0, |d| {
                d.child(caption(length(item.secs)).flex_shrink_0())
            })
        });
        // The channel is there and has nothing to choose.
        let nothing = k.items.is_empty() && !k.busy && header.is_some() && !k.status.is_empty();
        let list: Vec<_> = list.collect();
        // With room, what to do with a stream goes next to the list and not under it.
        let wide = self.kick_wide();
        let showing = !nothing && (!k.items.is_empty() || !k.status.is_empty());
        let options = (wide && !k.items.is_empty()).then(|| {
            div()
                .w(rems(26.))
                .flex_shrink_0()
                .pl_5()
                .border_l_1()
                .border_color(rgb(theme::BORDER))
                .map(|d| match k.selected.and_then(|i| k.items.get(i)) {
                    Some(item) => d
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(heading(item.title.clone()))
                        .child(self.kick_options(cx)),
                    None => d.flex().child(empty(
                        "Elige un directo",
                        "Aquí eliges la calidad y qué parte se descarga",
                    )),
                })
        });
        pane()
            .id("kick-bring")
            // In a low window the list keeps some room and the rest is reached by scrolling.
            .overflow_y_scroll()
            .child(heading("Traer un directo grabado"))
            .child(
                div()
                    .max_w(rems(48.))
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.kick_link.clone()))
                    .child(button(
                        "kick-search",
                        "Buscar",
                        true,
                        !k.busy,
                        cx.listener(|this, _, _, cx| this.kick_search(cx)),
                    )),
            )
            .children(header)
            .when(k.items.is_empty() && k.status.is_empty(), |d| {
                d.child(empty(
                    "Todavía no hay ningún directo",
                    "Pega el enlace de uno grabado o escribe un canal. También puedes pulsar un streamer que sigues.",
                ))
            })
            .when(nothing, |d| {
                d.child(empty(
                    k.status.clone(),
                    "Prueba con otro canal o pega el enlace de un directo",
                ))
            })
            .when(!k.status.is_empty() && !nothing, |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(k.status.clone()),
                )
            })
            .when(showing, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_h(px(120.))
                        .flex()
                        .gap_5()
                        .child(
                            div()
                                .id("kick-streams")
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .overflow_y_scroll()
                                .children(list),
                        )
                        .children(options),
                )
            })
            .when(k.selected.is_some() && !wide, |d| {
                d.child(div().flex_shrink_0().child(self.kick_options(cx)))
            })
            .child(caption(
                "Descarga solo directos tuyos o de quien te haya dado permiso",
            ))
            .into_any_element()
    }

    pub(crate) fn render_kick(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.kick_loaded != self.state.kick.version {
            self.kick_loaded = self.state.kick.version;
            for input in [self.kick_from.clone(), self.kick_to.clone()] {
                input.update(cx, |i, cx| i.set_text("", cx));
            }
        }
        let parts = [self.kick_streams(cx), self.kick_followed(cx)];
        self.panes(
            ["Traer un directo", "Streamers que sigues"],
            parts,
            Side::Second,
            SIDE,
            cx,
        )
    }
}

#[test]
fn counts_people() {
    assert_eq!(count(7), "7");
    assert_eq!(count(59_618), "59.618");
    assert_eq!(count(5_975_934), "5,9 M");
    assert_eq!(count(2_063_104), "2 M");
}
