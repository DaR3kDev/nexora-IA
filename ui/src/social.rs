//! "Redes" page: publish a video on the linked networks, and link the accounts.

use gpui::{
    AnyElement, ClipboardItem, Context, ElementId, FontWeight, IntoElement, ParentElement,
    PathPromptOptions, Styled, div, prelude::*, px, rgb,
};

use crate::state::{Action, PRIVACY, PostState};
use crate::theme::{self, Tone};
use crate::widgets::{
    badge, button, caption, card, checkbox, danger_button, progress_bar, section, segmented,
};
use crate::window::MainWindow;

const PAGES: [&str; 2] = ["Publicar", "Cuentas"];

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
        card()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                name.unwrap_or_else(|| "Elige el video que vas a publicar".into()),
                            ),
                    )
                    .child(button(
                        "post-video",
                        if ready {
                            "Cambiar video"
                        } else {
                            "Elegir video"
                        },
                        !ready,
                        free,
                        cx.listener(|this, _, _, cx| this.pick_post_video(cx)),
                    )),
            )
            .child(caption("Título"))
            .child(self.post_title.clone())
            .child(caption("Descripción y hashtags"))
            .child(div().flex_1().min_h_0().child(self.post_text.clone()))
            .child(
                div()
                    .flex()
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
                            cx.write_to_clipboard(ClipboardItem::new_string(all.trim().into()));
                            this.state.social.failed = false;
                            this.state.social.status = "Texto copiado.".into();
                            cx.notify();
                        }),
                    )),
            )
            .child(caption(
                "X admite 280 caracteres: si no cabe, van el título y los hashtags.",
            ))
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
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(theme::RAISED));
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
                    head.child(div().flex_1().text_sm().child(item.name))
                        .child(button(
                            ElementId::NamedInteger("post-link".into(), i as u64),
                            "Vincular",
                            false,
                            free,
                            cx.listener(move |this, _, _, cx| {
                                this.state.social.selected = i;
                                this.social_page = 1;
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            ElementId::NamedInteger("post-web".into(), i as u64),
                            "Subir a mano",
                            false,
                            true,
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
                match count {
                    0 => "Elige dónde publicar".to_string(),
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
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_4()
            .child(self.post_form(cx))
            .child(
                card()
                    .flex_shrink_0()
                    .w(px(400.))
                    .h_full()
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
                    .child(main),
            )
            .into_any_element()
    }

    fn accounts_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.social;
        let index = s.selected;
        let list = s.items.iter().enumerate().map(|(i, item)| {
            let active = i == index;
            div()
                .id(ElementId::NamedInteger("network".into(), i as u64))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .cursor_pointer()
                .bg(rgb(if active {
                    theme::ACCENT_SOFT
                } else {
                    theme::PANEL
                }))
                .border_color(rgb(if active { theme::ACCENT } else { theme::BORDER }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state.social.selected = i;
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
                                .text_color(rgb(theme::ACCENT_HOVER))
                                .child(format!("{}.", n + 1)),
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
                d = d
                    .child(caption(item.id_label))
                    .child(self.social_id.clone());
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
                    d = d
                        .child(caption(item.token_label))
                        .child(self.social_token.clone());
                }
                let mut buttons = div().flex().gap_2().child(button(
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
                        "Desvincular",
                        !s.busy,
                        cx.listener(move |this, _, _, cx| {
                            this.dispatch(Action::UnlinkAccount(index));
                            cx.notify();
                        }),
                    ));
                }
                d.child(buttons).child(caption(
                    "Tu contraseña solo se escribe en la página de la red. Las claves se guardan en el almacén seguro de tu sistema.",
                ))
            }
        };
        div()
            .id("accounts")
            .flex_1()
            .min_h_0()
            .flex()
            .gap_4()
            .overflow_y_scroll()
            .child(
                div()
                    .w(px(280.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(list),
            )
            .child(div().flex_1().min_w_0().child(detail))
            .into_any_element()
    }

    pub(crate) fn render_social(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.load_social(cx);
        let s = &self.state.social;
        let view = cx.entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(div().w(px(280.)).child(segmented(
                        "social-page",
                        &PAGES,
                        self.social_page,
                        true,
                        move |page, _, cx| {
                            view.update(cx, |this, cx| {
                                this.social_page = page;
                                cx.notify();
                            })
                        },
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(rgb(if s.failed { theme::ERROR } else { theme::MUTED }))
                            .child(s.status.clone()),
                    ),
            )
            .child(if self.social_page == 0 {
                self.publish_page(cx)
            } else {
                self.accounts_page(cx)
            })
            .into_any_element()
    }
}
