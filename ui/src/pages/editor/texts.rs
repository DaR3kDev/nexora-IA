//! The subtitles of the clip: the list, the line being corrected and how they look.

use std::time::Instant;

use gpui::{
    AnyElement, Context, ElementId, Entity, IntoElement, ParentElement, Styled, div, prelude::*,
    px, rgb,
};

use super::{clock, set};
use crate::parts::icons::icon;
use crate::parts::text_look::LookOf;
use crate::parts::theme;
use crate::parts::widgets::{button, caption, checkbox, section, segmented};
use crate::shell::window::MainWindow;
use crate::state::{CueItem, TEXT_POSITIONS, TEXT_SIZES};

impl MainWindow {
    /// Index of the subtitle line being corrected.
    pub(super) fn selected_cue(&self) -> Option<usize> {
        let editor = &self.state.editor;
        self.cue_selected
            .filter(|(version, i)| *version == editor.cues_version && *i < editor.cues.len())
            .map(|(_, index)| index)
    }

    /// Text typed in the subtitle field goes straight to the selected line.
    pub(crate) fn cue_typed(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(index) = self.selected_cue()
            && self.state.editor.cues[index].text != text
        {
            self.edit(cx, |e| {
                e.cues[index].text = text;
                e.cues_edited = true;
                e.playing = false;
            });
        }
    }

    pub(super) fn select_cue(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(cue) = self.state.editor.cues.get(index).cloned() else {
            return;
        };
        self.cue_selected = Some((self.state.editor.cues_version, index));
        self.cue_input
            .update(cx, |input, cx| input.set_text(cue.text.clone(), cx));
        self.edit(cx, |e| {
            e.playing = false;
            e.position = ((cue.start + cue.end) / 2.0 - e.start).clamp(0.0, e.length());
        });
    }

    pub(super) fn add_cue(&mut self, cx: &mut Context<Self>) {
        let editor = &mut self.state.editor;
        let before = editor.decided();
        let last = (editor.end - 0.5).max(editor.start);
        let start = (editor.start + editor.position).min(last);
        let index = editor.cues.partition_point(|c| c.start <= start);
        editor.cues.insert(
            index,
            CueItem {
                start,
                end: (start + 2.5).min(editor.end),
                text: "Escribe aquí".into(),
                words: Vec::new(),
            },
        );
        editor.cues_edited = true;
        editor.undo.pause();
        editor.undo.changed(before, Instant::now());
        self.select_cue(index, cx);
    }

    pub(super) fn remove_cue(&mut self, index: usize, cx: &mut Context<Self>) {
        self.cue_selected = None;
        self.edit(cx, |e| {
            if index < e.cues.len() {
                e.cues.remove(index);
                e.cues_edited = true;
            }
        });
    }

    pub(super) fn cue_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.state.editor;
        let selected = self.selected_cue();
        let now = e.start + e.position;
        div()
            .id("cues")
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(170.))
            .overflow_y_scroll()
            .children(
                e.cues
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| (e.start..e.end).contains(&((c.start + c.end) / 2.0)))
                    .map(|(i, cue)| {
                        let spoken = (cue.start..cue.end).contains(&now);
                        let (background, border) = if selected == Some(i) {
                            (theme::RAISED, theme::ACCENT)
                        } else {
                            (theme::PANEL, theme::BORDER)
                        };
                        div()
                            .id(ElementId::NamedInteger("cue".into(), i as u64))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .cursor_pointer()
                            .bg(rgb(background))
                            .border_1()
                            .border_color(rgb(border))
                            .hover(|s| s.bg(rgb(theme::HOVER)))
                            .on_click(cx.listener(move |this, _, _, cx| this.select_cue(i, cx)))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(44.))
                                    .text_xs()
                                    .text_color(rgb(if spoken {
                                        theme::ACCENT
                                    } else {
                                        theme::FAINT
                                    }))
                                    .child(clock(cue.start - e.start)),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(cue.text.clone()))
                            .child(
                                div()
                                    .id(ElementId::NamedInteger("cue-remove".into(), i as u64))
                                    .flex_shrink_0()
                                    .p_0p5()
                                    .rounded_sm()
                                    .hover(|d| d.bg(rgb(theme::ERROR_SOFT)))
                                    .child(icon("close").text_color(rgb(theme::MUTED)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.remove_cue(i, cx)
                                    })),
                            )
                    }),
            )
            .into_any_element()
    }

    pub(super) fn text_section(&self, view: &Entity<Self>, cx: &mut Context<Self>) -> gpui::Div {
        let e = &self.state.editor;
        let panel = section("Subtítulos y textos").child(checkbox(
            "edit-subtitles",
            "Mostrar en el video",
            e.subtitles,
            true,
            set(view, |e, on| e.subtitles = on),
        ));
        if !e.subtitles {
            return panel;
        }
        panel
            .child(segmented(
                "text-size",
                &TEXT_SIZES,
                e.text_size,
                true,
                set(view, |e, i| e.text_size = i),
            ))
            .child(segmented(
                "text-position",
                &TEXT_POSITIONS,
                e.text_position,
                true,
                set(view, |e, i| e.text_position = i),
            ))
            .child(self.look_controls(LookOf::Editor, true, cx))
            .child(if e.cues.is_empty() {
                caption("Este video no tiene texto todavía. Agrega el que quieras.")
                    .into_any_element()
            } else {
                self.cue_list(cx)
            })
            .when(self.selected_cue().is_some(), |d| {
                d.child(caption("Corrige la línea elegida:"))
                    .child(self.cue_input.clone())
            })
            .child(button(
                "add-cue",
                "Agregar texto en este punto",
                false,
                true,
                cx.listener(|this, _, _, cx| this.add_cue(cx)),
            ))
    }
}
