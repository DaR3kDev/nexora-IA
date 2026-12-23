//! "IA" page: choose the AI (local Llama through Ollama/llama.cpp, or cloud services with a token).

use std::ops::Range;

use gpui::{
    Context, ElementId, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
    uniform_list,
};

use crate::parts::download::download_row;
use crate::parts::theme::{self, Tone};
use crate::parts::widgets::{
    Reachable, badge, button, caption, card, checkbox, danger_button, field, list_row, section,
};
use crate::shell::layout::{Side, column};
use crate::shell::window::MainWindow;
use crate::state::{Action, Fit, ModelItem, Price, ProviderItem, VersionItem};

pub(crate) mod usage;

/// Every row of a long list measures the same: only those on screen are drawn.
const ROW: f32 = 48.;

/// What a row of Ollama's catalog shows.
#[derive(Clone, Copy)]
enum Row {
    Family(usize),
    Version(usize),
    Searching,
}

fn rows_height(count: usize, most: f32) -> gpui::Pixels {
    px((count as f32 * ROW).min(most))
}

/// Name and detail, at the left of a row.
fn two_lines(name: &str, detail: String) -> impl IntoElement + use<> {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().text_sm().truncate().child(name.to_string()))
        .child(caption(detail).truncate())
}

/// Position of the local Ollama in the list of providers.
const OLLAMA: usize = 0;

fn group(title: &'static str) -> impl IntoElement {
    div()
        .px_1()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .child(title)
}

fn fit_badge(v: &VersionItem) -> Option<impl IntoElement> {
    if v.mlx && !cfg!(target_os = "macos") {
        return Some(badge("Solo para Mac", Tone::Neutral));
    }
    Some(match v.fit? {
        Fit::Gpu => badge("Va rápido en tu equipo", Tone::Ok),
        Fit::Slow => badge("Funciona, pero lento", Tone::Warn),
        Fit::No => badge("No cabe en tu equipo", Tone::Error),
    })
}

fn price_badge(price: Price) -> impl IntoElement {
    match price {
        Price::Free => badge("Gratis", Tone::Ok),
        Price::Paid => badge("De pago", Tone::Neutral),
    }
}

impl MainWindow {
    /// Loads the selected provider's values into the editor fields.
    pub(crate) fn load_provider_editor(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self
            .state
            .providers
            .items
            .get(self.state.providers.selected)
            .cloned()
        else {
            return;
        };
        self.key_input.update(cx, |i, cx| i.set_text("", cx));
        self.model_input.update(cx, |i, cx| i.set_text("", cx));
        self.models_open = false;
        self.url_input
            .update(cx, |i, cx| i.set_text(item.base_url.clone(), cx));
        self.editor_loaded_for = Some(self.state.providers.selected);
    }

    pub(crate) fn render_ai(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pad = px(self.screen.padding());
        let download = self.library_download(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(download.map(|d| div().flex_shrink_0().px(pad).pt(pad).child(d)))
            .child(div().flex_1().min_h_0().child(if self.ai_page == 0 {
                self.render_providers(cx).into_any_element()
            } else {
                self.render_usage(cx)
            }))
    }

    fn render_providers(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if self.editor_loaded_for != Some(self.state.providers.selected)
            && !self.state.providers.items.is_empty()
        {
            self.load_provider_editor(cx);
        }
        let p = &self.state.providers;
        let busy = p.busy;

        let row = |(i, item): (usize, &ProviderItem)| {
            let ready = !item.needs_key || !item.key_hint.is_empty();
            list_row(
                ElementId::NamedInteger("provider".into(), i as u64),
                i == p.selected,
            )
            .flex()
            .flex_col()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.state.providers.selected = i;
                this.pane = 1;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(item.name.clone()),
                    )
                    .when(i == p.active, |d| d.child(badge("En uso", Tone::Ok))),
            )
            .child(caption(if ready {
                item.cost.clone()
            } else {
                format!("{} · necesita token", item.cost)
            }))
        };
        // Where what you write goes is the first thing to know of an AI.
        let place = |name: &'static str, local: bool| {
            let rows = p.items.iter().enumerate();
            let rows: Vec<_> = rows.filter(|(_, i)| i.local == local).map(&row).collect();
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(caption(name).px_3().pb_1().text_color(rgb(theme::FAINT)))
                .children(rows)
        };
        let list = [place("En tu equipo", true), place("En la nube", false)];

        let item = p.items.get(p.selected).cloned();
        let editor = match item {
            None => section("IA").child(caption("Cargando…")),
            Some(item) => {
                let index = p.selected;
                let url_editable = item.url_editable;
                let mut s = section(item.name.clone())
                    .child(div().text_sm().child(item.description.clone()));
                if item.needs_key {
                    let hint = if item.key_hint.is_empty() {
                        "Aún no hay token guardado.".to_string()
                    } else {
                        format!(
                            "Token guardado de forma segura en el sistema: {}",
                            item.key_hint
                        )
                    };
                    s = s
                        .child(field(
                            "Token (API key): pégalo y pulsa Guardar",
                            self.key_input.clone(),
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w(px(180.)).child(caption(hint)))
                                .when(!item.key_url.is_empty(), |d| {
                                    let url = item.key_url.clone();
                                    d.child(button(
                                        "get-key",
                                        "Conseguir un token",
                                        false,
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.dispatch(Action::OpenUrl(url.clone()));
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when(!item.key_hint.is_empty(), |d| {
                                    d.child(button(
                                        "delete-key",
                                        if self.confirming == Some(("key", index)) {
                                            "Sí, borrar el token"
                                        } else {
                                            "Borrar token"
                                        },
                                        false,
                                        !busy,
                                        cx.listener(move |this, _, _, cx| {
                                            if this.confirmed(("key", index)) {
                                                this.dispatch(Action::DeleteKey(index));
                                            }
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        );
                }
                s = s.child(field("Modelo", self.render_model_select(index, &item, cx)));
                if item.url_editable {
                    s = s.child(field("Dirección del servicio", self.url_input.clone()));
                }
                s.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .pt_1()
                        .child(button(
                            "save-provider",
                            "Guardar",
                            false,
                            !busy,
                            cx.listener(move |this, _, window, cx| {
                                let key = this.key_input.read(cx).text();
                                let (model, saved_url) = this
                                    .state
                                    .providers
                                    .items
                                    .get(index)
                                    .map(|i| (i.model.clone(), i.base_url.clone()))
                                    .unwrap_or_default();
                                let base_url = if url_editable {
                                    this.url_input.read(cx).text()
                                } else {
                                    saved_url
                                };
                                this.key_input.update(cx, |i, cx| i.clear(window, cx));
                                let key = (!key.trim().is_empty()).then(|| key.trim().to_string());
                                this.dispatch(Action::SaveProvider {
                                    index,
                                    key,
                                    model,
                                    base_url,
                                });
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "test-provider",
                            "Probar conexión",
                            false,
                            !busy,
                            cx.listener(move |this, _, _, cx| {
                                this.dispatch(Action::TestProvider(index));
                                cx.notify();
                            }),
                        ))
                        .child(button(
                            "use-provider",
                            if index == p.active {
                                "En uso"
                            } else {
                                "Usar esta IA"
                            },
                            true,
                            !busy && index != p.active,
                            cx.listener(move |this, _, _, cx| {
                                this.dispatch(Action::UseProvider(index));
                                cx.notify();
                            }),
                        )),
                )
            }
        };

        let auto_help = p.auto_help;
        let right = div()
            .id("provider-detail")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .child(editor.flex_shrink_0())
            .when(!p.status.is_empty(), |d| {
                d.child(div().text_sm().child(p.status.clone()))
            })
            .child(checkbox("auto-help", "Si algo falla, que el asistente me explique qué pasó y cómo arreglarlo", auto_help, true, {
                let view = cx.entity();
                move |value, _, cx| {
                    view.update(cx, |this, cx| {
                        this.dispatch(Action::SetAutoHelp(value));
                        cx.notify();
                    })
                }
            }))
            .child(caption(
                "La IA elegida se usa en el asistente y para escoger los mejores momentos de tus videos. \
                 Los tokens se guardan en el almacén seguro del sistema (Administrador de credenciales, Llavero o Secret Service), nunca en archivos.",
            ));

        let left = div()
            .id("providers")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .children(list);
        self.panes(
            ["Lista", "Modelo y ajustes"],
            [
                left.into_any_element(),
                column(800.).child(right).into_any_element(),
            ],
            Side::First,
            0.34,
            cx,
        )
    }

    /// The chosen model with its price and, when open, the others to compare.
    fn render_model_select(
        &self,
        index: usize,
        item: &ProviderItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = if item.model.is_empty() {
            item.model_placeholder.clone()
        } else {
            item.model.clone()
        };
        let known = item.models.iter().find(|m| m.id == current);
        let price = known.map(|m| m.price).or(if item.local {
            Some(Price::Free)
        } else if item.url_editable {
            None
        } else {
            Some(Price::Paid)
        });
        let detail = match known {
            Some(m) => m.detail.clone(),
            None if item.id == "ollama" => {
                "No está instalado: descárgalo en «Equipo y modelos»".into()
            }
            None if item.id == "llamacpp" => "No hay ningún servidor abierto ahora mismo".into(),
            None if item.url_editable => "Mira el precio en la página del servicio".into(),
            None if item.models.is_empty() => "Buscando el precio…".into(),
            None => "No está en la lista de precios: puede que ya no exista".into(),
        };
        let open = self.models_open;
        let select = div()
            .id("model-select")
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .rounded_lg()
            .reachable()
            .cursor_pointer()
            .bg(rgb(theme::RAISED))
            .border_1()
            .border_color(rgb(if open { theme::ACCENT } else { theme::BORDER }))
            .hover(|s| s.bg(rgb(theme::HOVER)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.models_open = !this.models_open;
                if this.models_open {
                    this.model_input.update(cx, |i, cx| i.set_text("", cx));
                    this.dispatch(Action::RefreshModels);
                    if index == OLLAMA {
                        this.dispatch(Action::LibraryLoad);
                    }
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_sm().truncate().child(if current.is_empty() {
                        "Elige un modelo".to_string()
                    } else {
                        current.clone()
                    }))
                    .child(caption(detail).truncate()),
            )
            .children(price.map(price_badge))
            .child(caption(if open { "Cerrar" } else { "Cambiar" }));
        let mut out = div().flex().flex_col().gap_2().child(select);
        if item.free_quota {
            out = out.child(caption(
                "Este servicio tiene una cuota gratis limitada, no para todos los modelos. Al pasarla cobra estos precios.",
            ));
        }
        if !open {
            return out;
        }

        let typed = self.model_input.read(cx).text().trim().to_string();
        let wanted = typed.to_lowercase();
        let found: Vec<usize> = (0..item.models.len())
            .filter(|&i| item.models[i].id.to_lowercase().contains(&wanted))
            .collect();
        let count = found.len();
        let exact = found.iter().any(|&i| item.models[i].id == typed);
        let (models, recommended) = (item.models.clone(), item.model_placeholder.clone());
        let list = div()
            .flex()
            .flex_col()
            .gap_2()
            .when(count > 0, |d| {
                d.child(
                    uniform_list(
                        "model-list",
                        count,
                        cx.processor(move |_, range: Range<usize>, _, cx| {
                            range
                                .map(|n| {
                                    let m = &models[found[n]];
                                    model_row(index, n, m, m.id == current, m.id == recommended, cx)
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .h(rows_height(count, 340.)),
                )
            })
            .when(index != OLLAMA && item.models.len() > 1, |d| {
                d.child(caption(format!("{count} de {} modelos", item.models.len())))
            })
            .when(!typed.is_empty() && !exact && index != OLLAMA, |d| {
                let model = typed.clone();
                d.child(button(
                    "use-typed",
                    format!("Usar «{typed}»"),
                    false,
                    true,
                    cx.listener(move |this, _, _, cx| this.choose_model(index, model.clone(), cx)),
                ))
            })
            .when(count == 0 && index == OLLAMA, |d| {
                d.child(caption("Ninguno instalado con ese nombre"))
            })
            .when(count == 0 && typed.is_empty() && index != OLLAMA, |d| {
                d.child(caption(if item.local {
                    "No se encontró ningún modelo. Abre el programa que los sirve y vuelve a intentarlo."
                } else {
                    "No hay lista de modelos: escribe el nombre arriba."
                }))
            });
        out.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded_lg()
                .bg(rgb(theme::BACKGROUND))
                .border_1()
                .border_color(rgb(theme::BORDER))
                .child(self.model_input.clone())
                .when(index == OLLAMA, |d| d.child(group("Instalados en tu equipo")))
                .child(list)
                .when(index == OLLAMA, |d| d.child(self.render_library(&wanted, cx)))
                .when(self.state.providers.prices_failed, |d| {
                    d.child(caption(
                        "No se pudieron actualizar los precios (¿hay internet?).",
                    ))
                })
                .when(!item.local && !item.url_editable, |d| {
                    d.child(caption(
                        "Precios aproximados de models.dev, sin impuestos. Confírmalos en la página del servicio.",
                    ))
                }),
        )
    }

    /// The model being downloaded, whatever is open on the page.
    fn library_download(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let pull = self.state.library.pull.as_ref()?;
        Some(card().flex_shrink_0().child(download_row(pull)).child(
            div().flex().justify_end().child(danger_button(
                "library-cancel",
                "Cancelar",
                true,
                cx.listener(|this, _, _, cx| {
                    this.dispatch(Action::LibraryCancel);
                    cx.notify();
                }),
            )),
        ))
    }

    /// Models to download: a click on one shows its versions.
    fn render_library(&self, wanted: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let l = &self.state.library;
        let mut out = div().flex().flex_col().gap_2().pt_1().child(group(
            "Catálogo de Ollama: gratis, se descargan y corren en tu equipo",
        ));
        if !l.error.is_empty() {
            out = out.child(
                div()
                    .text_sm()
                    .text_color(rgb(theme::ERROR))
                    .child(l.error.clone()),
            );
        }

        let mut rows = Vec::new();
        let mut shown = 0;
        for (i, f) in l.families.iter().enumerate() {
            if !f.name.contains(wanted) && !f.about.to_lowercase().contains(wanted) {
                continue;
            }
            shown += 1;
            rows.push(Row::Family(i));
            if l.open.as_ref() == Some(&f.name) {
                if l.versions.is_empty() {
                    rows.push(Row::Searching);
                }
                rows.extend((0..l.versions.len()).map(Row::Version));
            }
        }
        let count = match (l.loading, shown) {
            (true, n) => format!("Leyendo el catálogo… {n} modelos"),
            (false, 0) => "No hay modelos con ese nombre".into(),
            (false, 1) => "1 modelo".into(),
            (false, n) => format!("{n} modelos"),
        };
        let height = rows_height(rows.len(), 440.);
        out.child(caption(count)).child(
            uniform_list(
                "library",
                rows.len(),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    range
                        .map(|n| this.library_row(rows[n], cx))
                        .collect::<Vec<_>>()
                }),
            )
            .h(height),
        )
    }

    fn library_row(&self, row: Row, cx: &mut Context<Self>) -> gpui::AnyElement {
        let l = &self.state.library;
        let line = div()
            .h(px(ROW))
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .pr_3();
        // The list may have changed since the rows were counted.
        match row {
            Row::Searching => line.pl_6().child(caption("Buscando versiones…")),
            Row::Family(i) => {
                let Some(family) = l.families.get(i) else {
                    return line.into_any_element();
                };
                let open = l.open.as_ref() == Some(&family.name);
                let name = family.name.clone();
                return line
                    .id(ElementId::NamedInteger("family".into(), i as u64))
                    .pl_3()
                    .rounded_md()
                    .cursor_pointer()
                    .when(open, |d| d.bg(rgb(theme::RAISED)))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dispatch(Action::LibraryOpen(name.clone()));
                        cx.notify();
                    }))
                    .child(two_lines(&family.name, family.about.clone()))
                    .when(!family.tools, |d| d.child(no_tools_badge()))
                    .child(price_badge(Price::Free))
                    .child(caption(if open { "Ocultar" } else { "Ver versiones" }))
                    .into_any_element();
            }
            Row::Version(k) => {
                let Some(v) = l.versions.get(k) else {
                    return line.into_any_element();
                };
                let installed = self
                    .state
                    .providers
                    .items
                    .get(OLLAMA)
                    .is_some_and(|item| item.models.iter().any(|m| m.id == v.id));
                let usable = v.fit != Some(Fit::No) && (!v.mlx || cfg!(target_os = "macos"));
                let (id, size) = (v.id.clone(), v.gigabytes);
                let detail = format!(
                    "{} GB · contexto {}",
                    format!("{:.1}", v.gigabytes).replace('.', ","),
                    v.context
                );
                line.pl_6()
                    .child(two_lines(&v.id, detail))
                    .children(fit_badge(v))
                    .child(button(
                        ElementId::NamedInteger("version".into(), k as u64),
                        if installed { "Usar" } else { "Descargar" },
                        false,
                        installed || (usable && l.pull.is_none()),
                        cx.listener(move |this, _, _, cx| {
                            if installed {
                                this.choose_model(OLLAMA, id.clone(), cx);
                            } else {
                                this.dispatch(Action::LibraryPull(id.clone(), size));
                                cx.notify();
                            }
                        }),
                    ))
            }
        }
        .into_any_element()
    }

    /// Saves the model of a provider and closes the list.
    fn choose_model(&mut self, index: usize, model: String, cx: &mut Context<Self>) {
        let Some(item) = self.state.providers.items.get(index) else {
            return;
        };
        let base_url = item.base_url.clone();
        self.models_open = false;
        self.dispatch(Action::SaveProvider {
            index,
            key: None,
            model,
            base_url,
        });
        cx.notify();
    }
}

fn no_tools_badge() -> impl IntoElement {
    badge("Solo clips, sin asistente", Tone::Neutral)
}

fn model_row(
    index: usize,
    n: usize,
    m: &ModelItem,
    current: bool,
    recommended: bool,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement + use<> {
    let id = m.id.clone();
    div()
        .id(ElementId::NamedInteger("model".into(), n as u64))
        .h(px(ROW))
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .rounded_md()
        .cursor_pointer()
        .when(current, |d| d.bg(rgb(theme::RAISED)))
        .hover(|s| s.bg(rgb(theme::HOVER)))
        .on_click(cx.listener(move |this, _, _, cx| this.choose_model(index, id.clone(), cx)))
        .child(two_lines(&m.id, m.detail.clone()))
        .when(recommended, |d| d.child(badge("Recomendado", Tone::Accent)))
        .when(m.cheapest, |d| d.child(badge("El más barato", Tone::Ok)))
        .when(!m.tools, |d| d.child(no_tools_badge()))
        .child(price_badge(m.price))
}
