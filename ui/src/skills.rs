//! "Skills" page: the guides the AI follows, their editor and the search on GitHub.

use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, rgb,
};

use crate::state::{Action, SkillItem};
use crate::theme::{self, Tone};
use crate::widgets::{badge, button, caption, card, checkbox, danger_button, segmented};
use crate::window::MainWindow;

const PAGES: [&str; 2] = ["Mis skills", "Buscar en GitHub"];

/// A list row that can be clicked.
fn row(id: ElementId, active: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap_1()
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
        .hover(|s| s.border_color(rgb(theme::ACCENT)))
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
    pub(crate) fn save_skill(&mut self, cx: &mut Context<Self>) {
        if let Some(skill) = self.edited_skill(cx) {
            self.dispatch(Action::SaveSkill(skill));
            cx.notify();
        }
    }

    /// Puts the selected skill in the fields.
    fn load_skill(&mut self, cx: &mut Context<Self>) {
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
                        .child(caption(skill.description.clone()).line_clamp(2))
                    })),
            )
            .child(button(
                "new-skill",
                "Crear una skill",
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.save_skill(cx);
                    this.dispatch(Action::NewSkill);
                    cx.notify();
                }),
            ))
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
                            .child(caption(format!("★ {}", repo.stars))),
                    )
                    .child(caption(repo.description.clone()).line_clamp(2))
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
                "Escribe un tema (video, tiktok, gaming…) o pega el enlace de un repositorio.",
            ))
            .child(list)
            .into_any_element()
    }

    fn skill_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(skill) = self.selected_skill() else {
            return card()
                .flex_1()
                .h_full()
                .justify_center()
                .items_center()
                .child(caption("Elige una skill para verla y editarla."))
                .into_any_element();
        };
        let changed = self.edited_skill(cx).is_some();
        let id = skill.id.clone();
        let source = skill.source.clone();
        card()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().child(checkbox(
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
            .child(caption("Nombre"))
            .child(self.skill_name.clone())
            .child(caption("Para qué sirve"))
            .child(self.skill_description.clone())
            .child(caption("Paso a paso que debe seguir la IA"))
            .child(div().flex_1().min_h_0().child(self.skill_body.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button(
                        "save-skill",
                        "Guardar",
                        true,
                        changed,
                        cx.listener(|this, _, _, cx| this.save_skill(cx)),
                    ))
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
        let left = card()
            .flex_shrink_0()
            .w(px(400.))
            .h_full()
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
                        .text_color(rgb(if s.failed { theme::ERROR } else { theme::MUTED }))
                        .child(s.status.clone()),
                )
            })
            .child(if self.skills_page == 0 {
                self.my_skills(cx)
            } else {
                self.github_panel(cx)
            });
        div()
            .size_full()
            .flex()
            .gap_4()
            .child(left)
            .child(self.skill_editor(cx))
            .into_any_element()
    }
}
