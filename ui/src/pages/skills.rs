//! "Skills" page: the guides the AI follows, their editor and the search on GitHub.

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, rgb,
};

use crate::parts::markdown::{markdown, without_title};
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    badge, button, caption, checkbox, danger_button, empty, field, list_row, pane, segmented,
};
use crate::shell::layout::{Side, column};
use crate::shell::window::MainWindow;
use crate::state::{Action, SkillItem};

const PAGES: [&str; 2] = ["Mis skills", "Buscar en GitHub"];
const VIEWS: [&str; 2] = ["Vista normal", "Markdown"];

/// A list row that can be clicked.
fn row(id: ElementId, active: bool) -> gpui::Stateful<gpui::Div> {
    list_row(id, active).flex().flex_col().gap_1()
}

/// A bold name and, under it, up to two lines of explanation.
fn title(name: String) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(name)
}

impl MainWindow {
    fn selected_skill(&self) -> Option<&SkillItem> {
        let id = self.state.skills.selected.as_ref()?;
        self.state.skills.items.iter().find(|s| &s.id == id)
    }

    /// The skill in the fields, if it differs from the saved one.
    fn edited_skill(&self, cx: &Context<Self>) -> Option<SkillItem> {
        let saved = self
            .selected_skill()
            .filter(|s| self.skill_loaded.as_deref() == Some(s.id.as_str()))?;
        let edited = SkillItem {
            name: self.skill_name.read(cx).text(),
            description: self.skill_description.read(cx).text(),
            body: self.skill_body.read(cx).text(),
            ..saved.clone()
        };
        (edited != *saved).then_some(edited)
    }

    /// Saves pending changes, so that opening another skill never loses them.
    /// Saves what was written; what the AI proposed is only saved with the button.
    pub(crate) fn save_skill(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.skill_proposed) {
            self.skill_loaded = None;
            return;
        }
        if let Some(skill) = self.edited_skill(cx) {
            self.dispatch(Action::SaveSkill(skill));
            cx.notify();
        }
    }

    /// Puts the selected skill in the fields, or what the AI proposes for it.
    fn load_skill(&mut self, cx: &mut Context<Self>) {
        self.load_selected(cx);
        let loaded = self.skill_loaded.clone();
        let ready = self
            .state
            .skills
            .proposal
            .take_if(|(id, _)| loaded.as_ref() == Some(id));
        if let Some((_, body)) = ready {
            self.skill_body.update(cx, |i, cx| i.set_text(body, cx));
            self.skill_proposed = true;
        }
    }

    fn load_selected(&mut self, cx: &mut Context<Self>) {
        let Some(skill) = self.selected_skill().cloned() else {
            self.skill_loaded = None;
            return;
        };
        if self.skill_loaded.as_ref() == Some(&skill.id) {
            return;
        }
        self.skill_name
            .update(cx, |i, cx| i.set_text(skill.name, cx));
        self.skill_description
            .update(cx, |i, cx| i.set_text(skill.description, cx));
        self.skill_body
            .update(cx, |i, cx| i.set_text(skill.body, cx));
        self.skill_loaded = Some(skill.id);
        self.skill_delete = false;
    }

    pub(crate) fn search_skills(&mut self, cx: &mut Context<Self>) {
        if !self.state.skills.busy {
            let text = self.skill_search.read(cx).text();
            self.dispatch(Action::SearchSkills(text));
            cx.notify();
        }
    }

    fn my_skills(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.skills;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("skills")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .overflow_y_scroll()
                    .children(s.items.iter().enumerate().map(|(i, skill)| {
                        let id = skill.id.clone();
                        row(
                            ElementId::NamedInteger("skill".into(), i as u64),
                            s.selected.as_ref() == Some(&skill.id),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_skill(cx);
                            this.state.skills.selected = Some(id.clone());
                            this.skill_raw = false;
                            this.pane = 1;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(title(skill.name.clone()))
                                .child(if skill.active {
                                    badge("En uso", Tone::Ok)
                                } else {
                                    badge("Apagada", Tone::Neutral)
                                }),
                        )
                        .child(
                            caption(skill.description.clone())
                                .line_clamp(2)
                                .text_ellipsis(),
                        )
                    })),
            )
            .child(self.learned(cx))
            .child(button(
                "new-skill",
                "Crear una skill",
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.save_skill(cx);
                    this.dispatch(Action::NewSkill);
                    // It is empty: the first thing is to write it.
                    this.skill_raw = true;
                    this.pane = 1;
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    /// What the AI knows from the answers about other clips.
    fn learned(&self, cx: &mut Context<Self>) -> AnyElement {
        let (good, bad) = self.state.skills.learned;
        let text = if good + bad == 0 {
            "La IA aprende de los momentos que quitas o recuperas antes de cortar, y de si marcas que un clip te sirve. Desde 2 de cada tipo, la IA empieza a elegir según tu gusto.".to_string()
        } else {
            format!(
                "Aprendido de ti: {good} clip(s) que te sirvieron y {bad} que no. La IA lo lee en cada video, y «Mejorar con IA» lo convierte en reglas."
            )
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .child(caption(text).flex_1().min_w_0())
            .when(good + bad > 0, |d| {
                d.child(button(
                    "forget-taste",
                    if self.confirming == Some(("taste", 0)) {
                        "Sí, olvidarlo"
                    } else {
                        "Olvidar"
                    },
                    false,
                    true,
                    cx.listener(|this, _, _, cx| {
                        if this.confirmed(("taste", 0)) {
                            this.dispatch(Action::ForgetTaste);
                        }
                        cx.notify();
                    }),
                ))
            })
            .into_any_element()
    }

    /// Repositories found, or the skills of the one that was opened.
    fn github_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.state.skills;
        let mut list = div()
            .id("github")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll();
        if let Some(repository) = &s.repository {
            let link = format!("https://github.com/{repository}");
            list = list
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(title(repository.clone()))
                        .child(button(
                            "github-open",
                            "Ver en GitHub",
                            false,
                            true,
                            cx.listener(move |this, _, _, _| {
                                this.dispatch(Action::OpenUrl(link.clone()))
                            }),
                        ))
                        .child(button(
                            "github-back",
                            "Volver",
                            false,
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.state.skills.repository = None;
                                this.state.skills.status.clear();
                                cx.notify();
                            }),
                        )),
                )
                .children(s.remote.iter().enumerate().map(|(i, name)| {
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .pl_3()
                        .pr_1()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(theme::RAISED))
                        .child(title(name.clone()))
                        .child(button(
                            ElementId::NamedInteger("download".into(), i as u64),
                            "Descargar",
                            false,
                            !s.busy,
                            cx.listener(move |this, _, _, cx| {
                                this.save_skill(cx);
                                this.dispatch(Action::DownloadSkill(i));
                                this.skill_raw = false;
                                cx.notify();
                            }),
                        ))
                }));
        } else {
            list = list.children(s.repositories.iter().enumerate().map(|(i, repo)| {
                let name = repo.name.clone();
                row(ElementId::NamedInteger("repo".into(), i as u64), false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.state.skills.busy {
                            this.dispatch(Action::OpenSkillRepository(name.clone()));
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(title(repo.name.clone()))
                            .child(caption(format!("{} estrellas", repo.stars))),
                    )
                    .child(
                        caption(repo.description.clone())
                            .line_clamp(2)
                            .text_ellipsis(),
                    )
            }));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.skill_search.clone()))
                    .child(button(
                        "search",
                        "Buscar",
                        true,
                        !s.busy,
                        cx.listener(|this, _, _, cx| this.search_skills(cx)),
                    )),
            )
            .child(caption(
                "Escribe un tema (video, tiktok, gaming…) o pega el enlace de un repositorio",
            ))
            .child(list)
            .into_any_element()
    }

    /// The open skill as a page to read. It follows the fields, so what is being written,
    /// or what the AI proposes, is read here before saving it.
    fn skill_reader(&self, cx: &Context<Self>) -> AnyElement {
        let name = self.skill_name.read(cx).text();
        let description = self.skill_description.read(cx).text();
        let body = self.skill_body.read(cx).text();
        let id = self.skill_loaded.clone().unwrap_or_default();
        div()
            // Another skill starts at its top.
            .id(ElementId::Name(format!("skill-reader-{id}").into()))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .pr_3()
                    .pb_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(theme::MUTED))
                                    .child(description),
                            ),
                    )
                    .child(div().h(px(1.)).bg(rgb(theme::BORDER)))
                    .child(markdown("skill-body", without_title(&body, &name))),
            )
            .into_any_element()
    }

    /// The same skill as it is kept, to change it.
    fn skill_fields(&self) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(field("Nombre", self.skill_name.clone()))
            .child(field("Para qué sirve", self.skill_description.clone()))
            .child(caption(
                "Pasos que debe seguir la IA. «##» hace un título y «-» un punto de una lista",
            ))
            .child(div().flex_1().min_h_0().child(self.skill_body.clone()))
            .into_any_element()
    }

    fn skill_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(skill) = self.selected_skill() else {
            return pane()
                .child(empty(
                    "Ninguna skill abierta",
                    "Elige una de la lista para leerla o editarla",
                ))
                .into_any_element();
        };
        let changed = self.edited_skill(cx).is_some();
        let id = skill.id.clone();
        let source = skill.source.clone();
        column(860.)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().min_w(px(200.)).child(checkbox(
                        "skill-active",
                        "Usarla al crear clips",
                        skill.active,
                        true,
                        {
                            let view = cx.entity();
                            let id = id.clone();
                            move |on, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.save_skill(cx);
                                    this.dispatch(Action::SetSkillActive(id.clone(), on));
                                    cx.notify();
                                })
                            }
                        },
                    )))
                    .child(div().w(px(240.)).child(segmented(
                        "skill-view",
                        &VIEWS,
                        self.skill_raw as usize,
                        true,
                        {
                            let view = cx.entity();
                            move |i, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.skill_raw = i == 1;
                                    cx.notify();
                                })
                            }
                        },
                    )))
                    .when_some(source.clone(), |d, link| {
                        d.child(button(
                            "skill-source",
                            "Ver original",
                            false,
                            true,
                            cx.listener(move |this, _, _, _| {
                                this.dispatch(Action::OpenUrl(link.clone()))
                            }),
                        ))
                    }),
            )
            .when(source.is_some() && !skill.active, |d| {
                d.child(caption(
                    "La escribió otra persona: léela antes de activarla. La IA seguirá lo que dice.",
                ))
            })
            .child(if self.skill_raw {
                self.skill_fields()
            } else {
                self.skill_reader(cx)
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(button(
                        "save-skill",
                        "Guardar",
                        true,
                        changed,
                        cx.listener(|this, _, _, cx| {
                            this.skill_proposed = false;
                            this.save_skill(cx)
                        }),
                    ))
                    .child(if self.skill_proposed {
                        button(
                            "discard-proposal",
                            "Descartar propuesta",
                            false,
                            true,
                            cx.listener(|this, _, _, cx| {
                                this.save_skill(cx);
                                this.state.skills.status.clear();
                                cx.notify();
                            }),
                        )
                        .into_any_element()
                    } else {
                        button(
                            "improve-skill",
                            "Mejorar con IA",
                            false,
                            !self.state.skills.busy,
                            cx.listener(|this, _, _, cx| {
                                this.save_skill(cx);
                                let current = this.selected_skill().cloned();
                                if let Some(mut skill) = current {
                                    skill.body = this.skill_body.read(cx).text();
                                    this.dispatch(Action::ImproveSkill(skill));
                                    cx.notify();
                                }
                            }),
                        )
                        .into_any_element()
                    })
                    .child(div().flex_1())
                    .child(danger_button(
                        "delete-skill",
                        if self.skill_delete {
                            "Sí, eliminarla"
                        } else {
                            "Eliminar"
                        },
                        true,
                        cx.listener(move |this, _, _, cx| {
                            if this.skill_delete {
                                this.dispatch(Action::DeleteSkill(id.clone()));
                            }
                            this.skill_delete = !this.skill_delete;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    pub(crate) fn render_skills(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.load_skill(cx);
        let s = &self.state.skills;
        let view = cx.entity();
        let left = pane()
            .child(segmented(
                "skills-page",
                &PAGES,
                self.skills_page,
                true,
                move |page, _, cx| {
                    view.update(cx, |this, cx| {
                        this.skills_page = page;
                        cx.notify();
                    })
                },
            ))
            .when(!s.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(s.status.clone()),
                )
            })
            .child(if self.skills_page == 0 {
                self.my_skills(cx)
            } else {
                self.github_panel(cx)
            });
        let parts = [left.into_any_element(), self.skill_editor(cx)];
        self.panes(["Skills", "Leer y editar"], parts, Side::First, 0.4, cx)
    }
}
