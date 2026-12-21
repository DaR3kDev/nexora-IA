//! "Kick" page: bring a recorded stream by its link, and the streamers whose new streams
//! become clips on their own.

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px, rgb,
};

use crate::state::{Action, KICK_HOURS, KICK_QUALITIES, KickState};
use crate::theme::{self, Tone};
use crate::widgets::{badge, button, caption, card, checkbox, progress_bar, segmented};
use crate::window::MainWindow;

fn heading(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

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

/// "Unos 1,6 GB (1 h 00 min)", or what is wrong with the stretch.
fn estimate(k: &KickState, from: &str, to: &str) -> String {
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
        return "Escribe los tiempos así: 1:30:00".into();
    };
    if whole <= 0.0 && to <= 0.0 {
        return "Se descarga el directo completo.".into();
    }
    let to = if whole > 0.0 { to.min(whole) } else { to };
    if to <= from {
        return "El final tiene que ir después del comienzo.".into();
    }
    let rate = k.qualities.get(k.quality).map_or(0, |q| q.1) as f64;
    let gigabytes = rate * (to - from) / 1e9;
    format!(
        "{}, hasta {} GB",
        length(to - from),
        format!("{gigabytes:.1}").replace('.', ",")
    )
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

    fn kick_download(&mut self, clips: bool, cx: &mut Context<Self>) {
        let from = self.kick_from.read(cx).text();
        let to = self.kick_to.read(cx).text();
        self.dispatch(Action::KickDownload { from, to, clips });
        cx.notify();
    }

    /// Quality, stretch and the buttons for the stream that is open.
    fn kick_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = &self.state.kick;
        if k.downloading {
            return div()
                .flex()
                .flex_col()
                .gap_3()
                .child(progress_bar(k.progress))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .child(caption(format!("{:.0} %", k.progress * 100.0))),
                        )
                        .child(button(
                            "kick-cancel",
                            "Cancelar",
                            false,
                            true,
                            cx.listener(|this, _, _, _| this.dispatch(Action::KickCancel)),
                        )),
                )
                .into_any_element();
        }
        let from = self.kick_from.read(cx).text();
        let to = self.kick_to.read(cx).text();
        let qualities = k.qualities.iter().enumerate().map(|(i, (name, _))| {
            let active = i == k.quality;
            div()
                .id(ElementId::NamedInteger("kick-quality".into(), i as u64))
                .px_3()
                .py_1()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .bg(rgb(if active { theme::ACCENT } else { theme::RAISED }))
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
            .child(div().flex().flex_wrap().gap_1().children(qualities))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(caption("Desde"))
                            .child(self.kick_from.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(caption("Hasta"))
                            .child(self.kick_to.clone()),
                    ),
            )
            .child(caption(estimate(k, &from, &to)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button(
                        "kick-clips",
                        "Descargar y sacar clips",
                        true,
                        !k.busy,
                        cx.listener(|this, _, _, cx| this.kick_download(true, cx)),
                    ))
                    .child(button(
                        "kick-save",
                        "Solo descargar",
                        false,
                        !k.busy,
                        cx.listener(|this, _, _, cx| this.kick_download(false, cx)),
                    )),
            )
            .into_any_element()
    }

    fn kick_streams(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = &self.state.kick;
        let list = k.items.iter().enumerate().map(|(i, item)| {
            let active = k.selected == Some(i);
            let mut about = item.date.clone();
            if item.secs > 0.0 {
                if !about.is_empty() {
                    about.push_str(" · ");
                }
                about.push_str(&length(item.secs));
            }
            div()
                .id(ElementId::NamedInteger("kick-stream".into(), i as u64))
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap_0p5()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .cursor_pointer()
                .bg(rgb(if active {
                    theme::ACCENT_SOFT
                } else {
                    theme::RAISED
                }))
                .border_color(rgb(if active { theme::ACCENT } else { theme::BORDER }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.dispatch(Action::KickSelect(i));
                    cx.notify();
                }))
                .child(div().text_sm().truncate().child(item.title.clone()))
                .child(caption(about))
        });
        card()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(heading("Traer un directo grabado"))
            .child(
                div()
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
            .when(!k.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(rgb(if k.failed { theme::ERROR } else { theme::MUTED }))
                        .child(k.status.clone()),
                )
            })
            .child(
                div()
                    .id("kick-streams")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .overflow_y_scroll()
                    .children(list),
            )
            .when(k.selected.is_some(), |d| d.child(self.kick_options(cx)))
            .child(caption(
                "Descarga solo directos tuyos o de quien te haya dado permiso.",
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
        let streamers = k.streamers.iter().enumerate().map(|(i, name)| {
            let channel = name.clone();
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap_2()
                .pl_3()
                .pr_1()
                .py_1()
                .rounded_md()
                .bg(rgb(theme::RAISED))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(name.clone()),
                )
                .child(button(
                    ElementId::NamedInteger("unfollow".into(), i as u64),
                    "Quitar",
                    false,
                    true,
                    cx.listener(move |this, _, _, cx| {
                        this.dispatch(Action::KickUnfollow(channel.clone()));
                        cx.notify();
                    }),
                ))
        });
        card()
            .flex_shrink_0()
            .w(px(400.))
            .h_full()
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
                        true,
                        !k.busy,
                        cx.listener(|this, _, _, cx| this.kick_follow(cx)),
                    )),
            )
            .child(
                div()
                    .id("kick-streamers")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .overflow_y_scroll()
                    .children(streamers),
            )
            .child(checkbox(
                "kick-auto",
                "Sacar clips de cada directo nuevo",
                k.auto,
                true,
                toggle(|k, v| k.auto = v),
            ))
            .child(caption("Calidad"))
            .child(segmented(
                "kick-auto-quality",
                &KICK_QUALITIES,
                k.auto_quality,
                true,
                change(|k, v| k.auto_quality = v),
            ))
            .child(caption("Cuánto usar, desde el comienzo del directo"))
            .child(segmented(
                "kick-auto-hours",
                &hours,
                k.auto_hours,
                true,
                change(|k, v| k.auto_hours = v),
            ))
            .child(checkbox(
                "kick-auto-delete",
                "Borrar el directo descargado al tener los clips",
                k.auto_delete,
                true,
                toggle(|k, v| k.auto_delete = v),
            ))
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
        div()
            .size_full()
            .flex()
            .gap_4()
            .child(self.kick_streams(cx))
            .child(self.kick_followed(cx))
            .into_any_element()
    }
}

#[test]
fn estimates_the_download() {
    let k = KickState {
        items: vec![crate::state::KickItem {
            title: String::new(),
            date: String::new(),
            secs: 7200.0,
        }],
        selected: Some(0),
        qualities: vec![("720p60".into(), 436_000)],
        ..Default::default()
    };
    assert_eq!(estimate(&k, "", ""), "2 h 00 min, hasta 3,1 GB");
    assert_eq!(estimate(&k, "30", "1:00:00"), "30 min, hasta 0,8 GB");
    assert!(estimate(&k, "x", "").contains("1:30:00"));
    assert!(estimate(&k, "90", "10:00").contains("después"));
}
