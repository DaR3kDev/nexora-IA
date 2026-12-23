//! The streamers whose new streams become clips on their own.

use super::{count, name, photo};
use crate::parts::download::download_row;
use crate::parts::theme::Tone;
use crate::parts::widgets::{
    badge, button, caption, checkbox, empty, field, heading, list_row, pane, quiet_button,
    segmented,
};
use crate::shell::window::MainWindow;
use crate::state::{Action, KICK_HOURS, KICK_QUALITIES, KickState};
use gpui::{
    AnyElement, Context, ElementId, IntoElement, ParentElement, Styled, div, prelude::*, px,
};

impl MainWindow {
    pub(super) fn kick_followed(&self, cx: &mut Context<Self>) -> AnyElement {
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
        let split = self.state.studio.layout_index == 3;
        let hours = KICK_HOURS.map(|(name, _)| name);
        let streamers = k.streamers.iter().enumerate().map(|(i, s)| {
            let [channel, opened, filmed] = [(); 3].map(|_| s.channel.clone());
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
            // Only the split format cuts the camera.
            .when(split || s.camera, |d| {
                d.child(quiet_button(
                    ElementId::NamedInteger("kick-camera".into(), i as u64),
                    if s.camera {
                        "Olvidar cámara"
                    } else {
                        "Guardar cámara"
                    },
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.dispatch(Action::KickCamera(filmed.clone()));
                        cx.notify();
                    }),
                ))
            })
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
            .when(split && !k.streamers.is_empty(), |d| {
                d.child(caption(
                    "«Guardar cámara» recuerda para ese streamer la que tienes marcada en Crear clips.",
                ))
            })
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
}
