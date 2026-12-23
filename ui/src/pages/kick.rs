//! "Kick" page: bring a recorded stream by its link, and the streamers whose new streams
//! become clips on their own.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, relative, rems, rgb,
};

use crate::parts::download::download_row;
use crate::parts::icons::icon;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    Reachable, badge, button, caption, checkbox, danger_button, empty, field, heading, list_row,
    pane, quiet_button, segmented,
};
use crate::shell::layout::Side;
use crate::shell::window::MainWindow;
use crate::state::{Action, KICK_HOURS, KICK_QUALITIES, KickChannel, KickState};

fn length(secs: f64) -> String {
    let minutes = (secs / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

/// "1:30:00", "45:10" or minutes, as the logic reads it.
fn seconds(text: &str) -> Option<f64> {
    text.trim()
        .split(':')
        .try_fold((0.0, 0), |(total, n), part| {
            let value = part.trim().parse::<u32>().ok()? as f64;
            Some((total * 60.0 + value, n + 1))
        })
        .map(|(total, n)| if n == 1 { total * 60.0 } else { total })
}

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

/// "1:30:00", as it is written in the fields.
fn clock(secs: f64) -> String {
    let secs = secs.round() as u64;
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

/// The part of a stream that will be downloaded, in seconds.
struct Stretch {
    from: f64,
    to: f64,
    /// 0 = unknown.
    whole: f64,
}

/// What is written in the fields, or what is wrong with it.
fn stretch(k: &KickState, from: &str, to: &str) -> Result<Stretch, &'static str> {
    let whole = k
        .selected
        .and_then(|i| k.items.get(i))
        .map_or(0.0, |i| i.secs);
    let time = |text: &str, empty: f64| {
        if text.trim().is_empty() {
            Some(empty)
        } else {
            seconds(text)
        }
    };
    let (Some(from), Some(to)) = (time(from, 0.0), time(to, whole)) else {
        return Err("Escribe los tiempos así: 1:30:00");
    };
    let to = if whole > 0.0 { to.min(whole) } else { to };
    if to <= from && (whole > 0.0 || to > 0.0) {
        return Err("El final tiene que ir después del comienzo");
    }
    Ok(Stretch { from, to, whole })
}

/// "1 h 00 min, hasta 1,6 GB".
fn estimate(k: &KickState, s: &Stretch) -> String {
    if s.to <= s.from {
        return "Hasta el final del directo".into();
    }
    let rate = k.qualities.get(k.quality).map_or(0, |q| q.1) as f64;
    let gigabytes = rate * (s.to - s.from) / 1e9;
    format!(
        "{}, hasta {} GB",
        length(s.to - s.from),
        format!("{gigabytes:.1}").replace('.', ",")
    )
}

/// The whole stream as a strip, with the chosen part between two cut marks.
fn strip(s: &Stretch) -> Option<Div> {
    (s.whole > 0.0).then(|| {
        let share = |secs: f64| relative((secs / s.whole) as f32);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .relative()
                    .h(px(24.))
                    .rounded_sm()
                    .bg(rgb(theme::RAISED))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(share(s.from))
                            .w(share(s.to - s.from))
                            // A few minutes of a long stream are still seen.
                            .min_w(px(4.))
                            .bg(rgb(theme::HOVER))
                            .border_l_2()
                            .border_r_2()
                            .border_color(rgb(theme::ACCENT)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(caption(clock(0.0)))
                    .child(caption(clock(s.whole))),
            )
    })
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

    fn kick_followed(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = &self.state.kick;
        let view = cx.entity();
        let change = |f: fn(&mut KickState, usize)| {
            let view = view.clone();
            move |value: usize, _: &mut gpui::Window, cx: &mut gpui::App| {
                view.update(cx, |this, cx| {
                    f(&mut this.state.kick, value);
                    this.dispatch(Action::KickAutoChanged);
                    cx.notify();
                })
            }
        };
        let toggle = |f: fn(&mut KickState, bool)| {
            let view = view.clone();
            move |value: bool, _: &mut gpui::Window, cx: &mut gpui::App| {
                view.update(cx, |this, cx| {
                    f(&mut this.state.kick, value);
                    this.dispatch(Action::KickAutoChanged);
                    cx.notify();
                })
            }
        };
        let hours = KICK_HOURS.map(|(name, _)| name);
        let streamers = k.streamers.iter().enumerate().map(|(i, s)| {
            let (channel, opened) = (s.channel.clone(), s.channel.clone());
            let c = k.channels.get(&s.channel);
            let about = match c.and_then(|c| c.live) {
                Some(people) => badge(
                    format!("En directo · {} viendo", count(people)),
                    Tone::Accent,
                )
                .into_any_element(),
                None if s.last.is_empty() => caption("Sin directos todavía").into_any_element(),
                None => caption(format!("Último directo: {}", s.last)).into_any_element(),
            };
            let open = k.open.as_ref() == Some(&s.channel);
            list_row(
                ElementId::NamedInteger("kick-streamer".into(), i as u64),
                open,
            )
            .flex()
            .items_center()
            .gap_3()
            .h(px(56.))
            .pr_1()
            .on_click(cx.listener(move |this, _, _, cx| this.kick_open(opened.clone(), cx)))
            .child(photo(c, &s.channel, 36.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(name(c, &s.channel).text_sm())
                    .child(about),
            )
            .child(quiet_button(
                ElementId::NamedInteger("unfollow".into(), i as u64),
                "Quitar",
                cx.listener(move |this, _, _, cx| {
                    // Not a click on the row too.
                    cx.stop_propagation();
                    this.dispatch(Action::KickUnfollow(channel.clone()));
                    cx.notify();
                }),
            ))
        });
        pane()
            .id("kick-followed")
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Streamers que sigues"))
                    .child(if k.auto && !k.streamers.is_empty() {
                        badge("Vigilando", Tone::Ok).into_any_element()
                    } else {
                        badge("En pausa", Tone::Neutral).into_any_element()
                    }),
            )
            .child(caption(
                "Cuando uno termina un directo, Nexora lo descarga y saca los clips en segundo plano. Tiene que estar abierta; puede estar minimizada.",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.kick_channel.clone()))
                    .child(button(
                        "kick-follow",
                        "Seguir",
                        false,
                        !k.busy,
                        cx.listener(|this, _, _, cx| this.kick_follow(cx)),
                    )),
            )
            .child(
                div()
                    .id("kick-streamers")
                    .flex_1()
                    .min_h(px(120.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .overflow_y_scroll()
                    .when(k.streamers.is_empty(), |d| {
                        d.child(empty(
                            "No sigues a ningún streamer",
                            "Escribe arriba el nombre de su canal",
                        ))
                    })
                    .children(streamers),
            )
            .child(checkbox(
                "kick-auto",
                "Sacar clips de cada directo nuevo",
                k.auto,
                true,
                toggle(|k, v| k.auto = v),
            ))
            .child(field(
                "Calidad",
                segmented(
                    "kick-auto-quality",
                    &KICK_QUALITIES,
                    k.auto_quality,
                    true,
                    change(|k, v| k.auto_quality = v),
                ),
            ))
            .child(field(
                "Cuánto usar, desde el comienzo del directo",
                segmented(
                    "kick-auto-hours",
                    &hours,
                    k.auto_hours,
                    true,
                    change(|k, v| k.auto_hours = v),
                ),
            ))
            .child(checkbox(
                "kick-auto-delete",
                "Borrar el directo descargado al tener los clips",
                k.auto_delete,
                true,
                toggle(|k, v| k.auto_delete = v),
            ))
            .children(k.auto_download.as_ref().map(download_row))
            .when(!k.auto_status.is_empty(), |d| {
                d.child(caption(k.auto_status.clone()))
            })
            .child(button(
                "kick-check",
                "Buscar directos nuevos ahora",
                false,
                k.auto && !k.streamers.is_empty(),
                cx.listener(|this, _, _, cx| {
                    this.dispatch(Action::KickCheck);
                    cx.notify();
                }),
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
fn estimates_the_download() {
    let k = KickState {
        items: vec![crate::state::KickItem {
            title: String::new(),
            secs: 7200.0,
            ..Default::default()
        }],
        selected: Some(0),
        qualities: vec![("720p60".into(), 436_000)],
        ..Default::default()
    };
    let estimate = |from: &str, to: &str| match stretch(&k, from, to) {
        Ok(s) => crate::pages::kick::estimate(&k, &s),
        Err(why) => why.into(),
    };
    assert_eq!(estimate("", ""), "2 h 00 min, hasta 3,1 GB");
    assert_eq!(estimate("30", "1:00:00"), "30 min, hasta 0,8 GB");
    assert!(estimate("x", "").contains("1:30:00"));
    assert!(estimate("90", "10:00").contains("después"));
}

#[test]
fn counts_people() {
    assert_eq!(count(7), "7");
    assert_eq!(count(59_618), "59.618");
    assert_eq!(count(5_975_934), "5,9 M");
    assert_eq!(count(2_063_104), "2 M");
}
