//! "Redes" page: publish a video on the linked networks, and link the accounts.

use gpui::{
    AnyElement, ClipboardItem, Context, Div, ElementId, FontWeight, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, Styled, StyledImage, div, prelude::*, px, rems, rgb,
};

use crate::parts::icons::icon;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    badge, button, caption, checkbox, cut_marks, danger_button, field, heading, list_row, pane,
    progress_bar, quiet_button, section, segmented,
};
use crate::shell::layout::{Side, column};
use crate::shell::window::MainWindow;
use crate::state::{Action, PRIVACY, PostState, Toast};

/// Share of the page for the networks.
const SIDE: f32 = 0.42;

impl MainWindow {
    fn pick_post_video(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Elegir".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    this.dispatch(Action::PublishVideo(path));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Puts in the fields what the logic loaded.
    fn load_social(&mut self, cx: &mut Context<Self>) {
        let s = &self.state.social;
        if self.post_loaded != s.form {
            self.post_loaded = s.form;
            let (title, text) = (s.title.clone(), s.text.clone());
            self.post_title.update(cx, |i, cx| i.set_text(title, cx));
            self.post_text.update(cx, |i, cx| i.set_text(text, cx));
        }
        let s = &self.state.social;
        let shown = (s.version, s.selected);
        if self.account_loaded != Some(shown) {
            self.account_loaded = Some(shown);
            let id = s
                .items
                .get(s.selected)
                .map(|i| i.app_id.clone())
                .unwrap_or_default();
            self.social_id.update(cx, |i, cx| i.set_text(id, cx));
            for input in [self.social_secret.clone(), self.social_token.clone()] {
                input.update(cx, |i, cx| i.set_text("", cx));
            }
        }
    }

    fn post_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.social;
        let name = s
            .video
            .as_ref()
            .and_then(|v| v.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let ready = s.video.is_some();
        let free = !s.busy && !s.publishing;
        let wide = self.screen.main(SIDE) >= 860.;
        let choose = || {
            button(
                "post-video",
                if ready {
                    "Cambiar video"
                } else {
                    "Elegir video"
                },
                !ready,
                free,
                cx.listener(|this, _, _, cx| this.pick_post_video(cx)),
            )
        };
        let shown = |d: Div| match &s.picture {
            Some(picture) => d.child(picture.draw().size_full().object_fit(ObjectFit::Contain)),
            None => d.child(icon("play").text_color(rgb(theme::FAINT))),
        };
        // The video as it will be seen, next to what is written about it.
        let preview = wide.then(|| {
            div()
                .w(rems(18.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .relative()
                        .h(rems(32.))
                        .child(shown(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .rounded_lg()
                                .bg(rgb(0x000000)),
                        ))
                        .children(cut_marks()),
                )
                .child(
                    div().text_sm().truncate().child(
                        name.clone()
                            .unwrap_or_else(|| "Ningún video todavía".into()),
                    ),
                )
                .child(choose())
        });
        let form = pane()
            .when(!wide, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when(ready, |d| {
                            d.child(shown(
                                div()
                                    .size(rems(3.5))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .overflow_hidden()
                                    .rounded_md()
                                    .bg(rgb(0x000000)),
                            ))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(
                                    name.unwrap_or_else(|| {
                                        "Elige el video que vas a publicar".into()
                                    }),
                                ),
                        )
                        .child(choose()),
                )
            })
            .child(field("Título", self.post_title.clone()))
            .child(caption("Descripción y hashtags"))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(wide, |d| d.max_h(rems(24.)))
                    .child(self.post_text.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button(
                        "write-post",
                        "Escribir con IA",
                        false,
                        ready && free,
                        cx.listener(|this, _, _, cx| {
                            let title = this.post_title.read(cx).text();
                            this.dispatch(Action::WritePost(title));
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        "copy-post",
                        "Copiar texto",
                        false,
                        true,
                        cx.listener(|this, _, _, cx| {
                            let title = this.post_title.read(cx).text();
                            let text = this.post_text.read(cx).text();
                            let all = format!("{}\n\n{}", title.trim(), text.trim());
                            // What was copied before is not replaced with nothing.
                            this.state.toast(if all.trim().is_empty() {
                                Toast::info("Todavía no hay texto que copiar")
                            } else {
                                cx.write_to_clipboard(ClipboardItem::new_string(all.trim().into()));
                                Toast::done("Texto copiado")
                            });
                            cx.notify();
                        }),
                    )),
            )
            .child(caption(
                "X admite 280 caracteres: si no cabe, van el título y los hashtags",
            ));
        if !wide {
            return form.into_any_element();
        }
        column(1080.)
            .flex_row()
            .gap_8()
            .children(preview)
            .child(form.flex_1().min_w_0())
            .into_any_element()
    }

    fn network_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = &self.state.social;
        let free = !s.busy && !s.publishing;
        s.items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let chosen = s.chosen.get(i) == Some(&true);
                let linked = item.account.is_some();
                let mut row = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .py_3()
                    .when(i > 0, |d| d.border_t_1().border_color(rgb(theme::BORDER)));
                let head = div().flex().items_center().gap_2();
                let head = if linked {
                    let view = cx.entity();
                    head.child(div().flex_1().child(checkbox(
                        item.name,
                        item.name,
                        chosen,
                        free,
                        move |value, _, cx| {
                            view.update(cx, |this, cx| {
                                if let Some(c) = this.state.social.chosen.get_mut(i) {
                                    *c = value;
                                }
                                cx.notify();
                            })
                        },
                    )))
                    .child(badge(item.account.clone().unwrap_or_default(), Tone::Ok))
                } else {
                    head.flex_wrap()
                        .child(div().flex_1().min_w(px(80.)).text_sm().child(item.name))
                        .child(button(
                            ElementId::NamedInteger("post-link".into(), i as u64),
                            "Vincular",
                            false,
                            free,
                            cx.listener(move |this, _, _, cx| {
                                this.state.social.selected = i;
                                this.social_page = 1;
                                this.pane = 1;
                                cx.notify();
                            }),
                        ))
                        .child(quiet_button(
                            ElementId::NamedInteger("post-web".into(), i as u64),
                            "Subir a mano",
                            cx.listener(move |this, _, _, cx| {
                                this.dispatch(Action::OpenNetwork {
                                    index: i,
                                    console: false,
                                });
                                cx.notify();
                            }),
                        ))
                };
                row = row.child(head);
                if chosen {
                    row = row.child(caption(item.note));
                }
                if chosen && item.name == "YouTube" {
                    let (view, kids) = (cx.entity(), cx.entity());
                    row = row
                        .child(segmented(
                            "privacy",
                            &PRIVACY,
                            s.privacy,
                            free,
                            move |value, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.state.social.privacy = value;
                                    cx.notify();
                                })
                            },
                        ))
                        .child(checkbox(
                            "kids",
                            "Es contenido creado para niños",
                            s.kids,
                            free,
                            move |value, _, cx| {
                                kids.update(cx, |this, cx| {
                                    this.state.social.kids = value;
                                    cx.notify();
                                })
                            },
                        ));
                }
                row.into_any_element()
            })
            .collect()
    }

    fn post_results(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.state
            .social
            .results
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let (label, tone) = match r.state {
                    PostState::Waiting => ("En espera", Tone::Neutral),
                    PostState::Working => ("Subiendo", Tone::Accent),
                    PostState::Done => ("Listo", Tone::Ok),
                    PostState::Failed => ("Falló", Tone::Error),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().text_sm().child(r.name))
                            .child(badge(label, tone))
                            .when(r.url.is_some(), |d| {
                                d.child(button(
                                    ElementId::NamedInteger("open-post".into(), i as u64),
                                    "Ver",
                                    false,
                                    true,
                                    cx.listener(move |this, _, _, _| {
                                        this.dispatch(Action::OpenPost(i))
                                    }),
                                ))
                            }),
                    )
                    .when(r.state == PostState::Working, |d| {
                        d.child(progress_bar(r.progress))
                    })
                    .child(caption(r.text.clone()))
                    .into_any_element()
            })
            .collect()
    }

    fn publish_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.social;
        let count = s.chosen.iter().filter(|c| **c).count();
        let main = if s.publishing {
            button(
                "cancel-post",
                "Cancelar",
                false,
                true,
                cx.listener(|this, _, _, _| this.dispatch(Action::CancelSocial)),
            )
            .into_any_element()
        } else {
            button(
                "publish",
                // The button says what is still missing.
                match count {
                    _ if s.items.iter().all(|i| i.account.is_none()) => {
                        "Vincula una red para publicar".to_string()
                    }
                    _ if s.video.is_none() => "Elige un video para publicar".into(),
                    0 => "Elige dónde publicar".into(),
                    1 => "Publicar en 1 red".into(),
                    n => format!("Publicar en {n} redes"),
                },
                true,
                count > 0 && s.video.is_some() && !s.busy,
                cx.listener(|this, _, _, cx| {
                    let title = this.post_title.read(cx).text();
                    let text = this.post_text.read(cx).text();
                    this.dispatch(Action::Publish { title, text });
                    cx.notify();
                }),
            )
            .into_any_element()
        };
        let networks = self.network_rows(cx);
        let results = self.post_results(cx);
        let where_to = pane()
            .child(heading("Dónde publicar"))
            .child(
                div()
                    .id("post-networks")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .overflow_y_scroll()
                    .children(networks)
                    .children(results),
            )
            .child(main)
            .into_any_element();
        let parts = [self.post_form(cx), where_to];
        self.panes(
            ["Video y texto", "Dónde publicar"],
            parts,
            Side::Second,
            SIDE,
            cx,
        )
    }

    fn accounts_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.social;
        let index = s.selected;
        let list = s.items.iter().enumerate().map(|(i, item)| {
            let active = i == index;
            list_row(ElementId::NamedInteger("network".into(), i as u64), active)
                .flex()
                .items_center()
                .gap_2()
                .h(px(44.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state.social.selected = i;
                    this.pane = 1;
                    cx.notify();
                }))
                .child(div().flex_1().text_sm().child(item.name))
                .child(match &item.account {
                    Some(name) => badge(name.clone(), Tone::Ok).into_any_element(),
                    None => badge("Sin vincular", Tone::Neutral).into_any_element(),
                })
        });
        let detail = match s.items.get(index) {
            None => section("Cuentas").child(caption("Cargando…")),
            Some(item) => {
                let steps = item.steps.iter().enumerate().map(|(n, step)| {
                    div()
                        .flex()
                        .gap_2()
                        .text_sm()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(rgb(theme::FAINT))
                                .child((n + 1).to_string()),
                        )
                        .child(div().flex_1().min_w_0().child(*step))
                });
                let mut d = section(format!("Vincular {}", item.name))
                    .child(caption(
                        "Nexora usa tu propia app de cada red: se crea una sola vez y es tuya.",
                    ))
                    .children(steps)
                    .child(div().flex().child(button(
                        "network-console",
                        "Abrir la página para crearla",
                        false,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            this.dispatch(Action::OpenNetwork {
                                index,
                                console: true,
                            });
                            cx.notify();
                        }),
                    )));
                if !item.redirect.is_empty() {
                    let address = item.redirect;
                    d = d
                        .child(caption("Dirección de retorno (redirect URI)"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().text_sm().child(address))
                                .child(button(
                                    "copy-redirect",
                                    "Copiar",
                                    false,
                                    true,
                                    move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            address.into(),
                                        ))
                                    },
                                )),
                        );
                }
                d = d.child(field(item.id_label, self.social_id.clone()));
                if !item.secret_label.is_empty() {
                    d = d
                        .child(caption(if item.secret_hint.is_empty() {
                            item.secret_label.to_string()
                        } else {
                            format!(
                                "{} (guardado: {}; déjalo vacío para no cambiarlo)",
                                item.secret_label, item.secret_hint
                            )
                        }))
                        .child(self.social_secret.clone());
                }
                if !item.token_label.is_empty() {
                    d = d.child(field(item.token_label, self.social_token.clone()));
                }
                let mut buttons = div().flex().flex_wrap().gap_2().child(button(
                    "link-account",
                    if item.account.is_some() {
                        "Vincular otra vez"
                    } else {
                        "Vincular"
                    },
                    true,
                    !s.busy,
                    cx.listener(move |this, _, _, cx| {
                        let id = this.social_id.read(cx).text();
                        let secret = this.social_secret.read(cx).text();
                        let token = this.social_token.read(cx).text();
                        this.dispatch(Action::LinkAccount {
                            index,
                            id,
                            secret,
                            token,
                        });
                        cx.notify();
                    }),
                ));
                if s.linking {
                    buttons = buttons.child(button(
                        "cancel-link",
                        "Cancelar",
                        false,
                        true,
                        cx.listener(|this, _, _, _| this.dispatch(Action::CancelSocial)),
                    ));
                }
                if item.account.is_some() {
                    buttons = buttons.child(danger_button(
                        "unlink",
                        if self.confirming == Some(("unlink", index)) {
                            "Sí, desvincular"
                        } else {
                            "Desvincular"
                        },
                        !s.busy,
                        cx.listener(move |this, _, _, cx| {
                            if this.confirmed(("unlink", index)) {
                                this.dispatch(Action::UnlinkAccount(index));
                            }
                            cx.notify();
                        }),
                    ));
                }
                d.child(buttons).child(caption(
                    "Tu contraseña solo se escribe en la página de la red. Las claves se guardan en el almacén seguro de tu sistema.",
                ))
            }
        };
        let list = div()
            .id("accounts")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .overflow_y_scroll()
            .children(list)
            .into_any_element();
        let detail = div()
            .id("account")
            .size_full()
            .overflow_y_scroll()
            .child(column(720.).child(detail))
            .into_any_element();
        self.panes(["Redes", "Vincular"], [list, detail], Side::First, 0.34, cx)
    }

    pub(crate) fn render_social(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.load_social(cx);
        let status = &self.state.social.status;
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!status.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .px(px(self.screen.padding()))
                        .py_3()
                        .border_b_1()
                        .border_color(rgb(theme::BORDER))
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(status.clone()),
                )
            })
            .child(div().flex_1().min_h_0().child(if self.social_page == 0 {
                self.publish_page(cx)
            } else {
                self.accounts_page(cx)
            }))
            .into_any_element()
    }
}
