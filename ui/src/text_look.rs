//! How the subtitles look, and the controls to change it. Used by "Crear clips" and
//! "Editar video".

use std::borrow::Cow;

use gpui::{
    AnyElement, App, Context, Div, ElementId, FontWeight, IntoElement, ParentElement,
    PathPromptOptions, SharedString, Styled, Window, div, prelude::*, px, rgb, uniform_list,
};

use crate::state::Action;
use crate::theme;
use crate::widgets::{Reachable, button, caption, checkbox, field, segmented, slider};
use crate::window::MainWindow;

/// How the text follows the voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// The whole line, without following.
    Still,
    /// The word being said changes colour.
    Color,
    /// The word being said has a box behind.
    Box,
    /// The words said so far stay coloured.
    Fill,
    /// One word at a time.
    Single,
}

impl Follow {
    pub const ALL: [Self; 5] = [
        Self::Still,
        Self::Color,
        Self::Box,
        Self::Fill,
        Self::Single,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Still)
    }
}

pub const FOLLOWS: [&str; 5] = ["Fijo", "Color", "Caja", "Relleno", "Una a una"];

/// What separates the text from the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextBorder {
    None,
    Thin,
    Thick,
    /// A dark strip behind the text.
    Strip,
}

impl TextBorder {
    pub const ALL: [Self; 4] = [Self::None, Self::Thin, Self::Thick, Self::Strip];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|b| *b == self).unwrap_or(1)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Thin)
    }
}

pub const TEXT_BORDERS: [&str; 4] = ["Sin borde", "Fino", "Grueso", "Fondo"];

#[derive(Debug, Clone, PartialEq)]
pub struct TextLook {
    /// Name of an installed letter, or of one the user added.
    pub font: String,
    /// 0xRRGGBB.
    pub color: u32,
    /// For the word being said.
    pub accent: u32,
    pub follow: Follow,
    pub border: TextBorder,
    pub uppercase: bool,
}

impl TextLook {
    /// White letters with a thin border.
    pub fn plain() -> Self {
        Self {
            font: "Arial".into(),
            color: 0xFFFFFF,
            accent: 0xFFE100,
            follow: Follow::Still,
            border: TextBorder::Thin,
            uppercase: false,
        }
    }

    /// Ready-made ones, with letters that come with Windows and macOS.
    pub fn designs() -> [(&'static str, Self); 7] {
        let look = |font: &str, color, accent, follow, border, uppercase| Self {
            font: font.into(),
            color,
            accent,
            follow,
            border,
            uppercase,
        };
        use {Follow as F, TextBorder as B};
        [
            (
                "Viral",
                look("Arial Black", 0xFFFFFF, 0xFFE100, F::Color, B::Thick, true),
            ),
            (
                "Caja",
                look("Arial Black", 0xFFFFFF, 0x7C3AED, F::Box, B::Thick, false),
            ),
            (
                "Impacto",
                look("Impact", 0xFFFFFF, 0xFF3B30, F::Single, B::Thick, true),
            ),
            (
                "Karaoke",
                look("Verdana", 0xFFFFFF, 0x22E06B, F::Fill, B::Thick, false),
            ),
            (
                "Neón",
                look("Trebuchet MS", 0xFFFFFF, 0x00E5FF, F::Color, B::Thin, true),
            ),
            (
                "Cine",
                look("Georgia", 0xFFFFFF, 0xFFD27A, F::Color, B::Strip, false),
            ),
            ("Clásico", Self::plain()),
        ]
    }
}

impl Default for TextLook {
    fn default() -> Self {
        let [(_, first), ..] = Self::designs();
        first
    }
}

/// Colours to pick at once; any other comes from the bar.
const COLORS: [u32; 10] = [
    0xFFFFFF, 0x000000, 0xFFE100, 0xFF8A00, 0xFF3B30, 0xFF2D95, 0x7C3AED, 0x2F80FF, 0x00E5FF,
    0x22E06B,
];
/// Words in the names of the ones made of symbols.
const NO_LETTERS: [&str; 8] = [
    "Symbol",
    "dings",
    "MDL2",
    "Icons",
    "Emoji",
    "Marlett",
    "Extra",
    "Specialty",
];
/// How many designs fit in a row.
const DESIGNS_ROW: usize = 4;

/// Text in that letter. The window knows "Arial Black" as the heaviest "Arial".
fn in_font(d: Div, font: &str) -> Div {
    match font.strip_suffix(" Black") {
        Some(family) => d
            .font_family(family.to_string())
            .font_weight(FontWeight::BLACK),
        None => d.font_family(font.to_string()),
    }
}

/// A bright colour from its place in the rainbow, 0 to 1.
fn rainbow(share: f32) -> u32 {
    let part = |shift: f32| {
        let x = (share.clamp(0.0, 1.0) * 6.0 + shift).rem_euclid(6.0);
        let level = ((x - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        (level * 255.0).round() as u32
    };
    part(0.0) << 16 | part(4.0) << 8 | part(2.0)
}

/// The place in the rainbow of a colour; greys are at the beginning.
fn hue(color: u32) -> f32 {
    let part = |shift: u32| (color >> shift & 0xFF) as f32;
    let (r, g, b) = (part(16), part(8), part(0));
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    if high == low {
        return 0.0;
    }
    let turn = high - low;
    let x = if high == r {
        (g - b) / turn
    } else if high == g {
        (b - r) / turn + 2.0
    } else {
        (r - g) / turn + 4.0
    };
    x.rem_euclid(6.0) / 6.0
}

/// Page the controls belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookOf {
    Clips,
    Editor,
}

impl MainWindow {
    fn look(&self, of: LookOf) -> &TextLook {
        match of {
            LookOf::Clips => &self.state.studio.look,
            LookOf::Editor => &self.state.editor.look,
        }
    }

    fn change_look(
        &mut self,
        of: LookOf,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TextLook),
    ) {
        match of {
            LookOf::Clips => {
                change(&mut self.state.studio.look);
                self.dispatch(Action::OptionsChanged);
            }
            LookOf::Editor => {
                change(&mut self.state.editor.look);
                self.dispatch(Action::EditorChanged);
            }
        }
        cx.notify();
    }

    /// Letters the user added are drawn in the window too.
    pub(crate) fn load_fonts(&mut self, cx: &mut Context<Self>) {
        if self.state.new_fonts.is_empty() {
            return;
        }
        let fonts = std::mem::take(&mut self.state.new_fonts);
        // One that cannot be drawn here still works on the video.
        let _ = cx
            .text_system()
            .add_fonts(fonts.into_iter().map(Cow::Owned).collect());
        self.font_names.clear();
    }

    fn open_fonts(&mut self, cx: &mut Context<Self>) {
        self.fonts_open = !self.fonts_open;
        if self.font_names.is_empty() {
            let mut names = cx.text_system().all_font_names();
            // Those with a mark are internal or for vertical writing; others have no letters.
            names.retain(|n| {
                !n.starts_with(['.', '@'])
                    && !n.trim().is_empty()
                    && !NO_LETTERS.iter().any(|word| n.contains(word))
            });
            // Windows lists "Arial Black" as part of "Arial".
            names.extend(TextLook::designs().map(|(_, look)| look.font));
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup();
            self.font_names = names.into_iter().map(SharedString::from).collect();
        }
        cx.notify();
    }

    fn pick_font(&mut self, of: LookOf, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Agregar".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    this.dispatch(Action::AddFont(path, of));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn designs(&self, of: LookOf, enabled: bool, cx: &mut Context<Self>) -> Div {
        let current = self.look(of).clone();
        let rows = TextLook::designs();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(rows.chunks(DESIGNS_ROW).enumerate().map(|(row, designs)| {
                div()
                    .flex()
                    .gap_1()
                    .children(designs.iter().enumerate().map(|(i, (name, look))| {
                        let active = *look == current;
                        let look = look.clone();
                        let sample = if look.uppercase {
                            name.to_uppercase()
                        } else {
                            name.to_string()
                        };
                        // The colour of the word being said, as on the video.
                        let word = in_font(div().font_weight(FontWeight::BOLD), &look.font)
                            .px_1()
                            .rounded_sm()
                            .whitespace_nowrap()
                            .map(|d| match look.follow {
                                Follow::Still => d.text_color(rgb(look.color)),
                                Follow::Box => d.bg(rgb(look.accent)).text_color(rgb(look.color)),
                                _ => d.text_color(rgb(look.accent)),
                            })
                            .child(sample);
                        div()
                            .id(ElementId::NamedInteger(
                                "design".into(),
                                (row * DESIGNS_ROW + i) as u64,
                            ))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_center()
                            .overflow_hidden()
                            .py_3()
                            .rounded_md()
                            .bg(rgb(theme::BACKGROUND))
                            .border_1()
                            .border_color(rgb(if active { theme::ACCENT } else { theme::BORDER }))
                            .text_sm()
                            .child(word)
                            .when(enabled, |d| {
                                d.reachable()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(theme::RAISED)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let look = look.clone();
                                        this.change_look(of, cx, |l| *l = look)
                                    }))
                            })
                    }))
            }))
    }

    fn colors(
        &self,
        of: LookOf,
        id: &'static str,
        current: u32,
        enabled: bool,
        change: fn(&mut TextLook, u32),
        cx: &mut Context<Self>,
    ) -> Div {
        let view = cx.entity();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .children(COLORS.iter().enumerate().map(|(i, color)| {
                        let color = *color;
                        div()
                            .id(ElementId::NamedInteger(id.into(), i as u64))
                            .flex_1()
                            .h(px(22.))
                            .rounded_sm()
                            .bg(rgb(color))
                            .border_2()
                            .border_color(rgb(if color == current {
                                theme::ACCENT
                            } else {
                                theme::BORDER
                            }))
                            .when(enabled, |d| {
                                d.reachable().cursor_pointer().on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.change_look(of, cx, |l| change(l, color))
                                    },
                                ))
                            })
                    })),
            )
            .when(enabled, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(caption("Otro tono"))
                        .child(div().flex_1().child(slider(
                            id,
                            hue(current),
                            move |share, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.change_look(of, cx, |l| change(l, rainbow(share)))
                                })
                            },
                        )))
                        .child(
                            div()
                                .size(px(18.))
                                .rounded_sm()
                                .bg(rgb(current))
                                .border_1()
                                .border_color(rgb(theme::BORDER)),
                        ),
                )
            })
    }

    fn font_list(&self, of: LookOf, cx: &mut Context<Self>) -> Div {
        let wanted = self.font_input.read(cx).text().trim().to_lowercase();
        let names: Vec<SharedString> = self
            .font_names
            .iter()
            .filter(|n| n.to_lowercase().contains(&wanted))
            .cloned()
            .collect();
        let current = self.look(of).font.clone();
        let view = cx.entity();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.font_input.clone())
            .child(if names.is_empty() {
                caption("No hay ninguna con ese nombre").into_any_element()
            } else {
                uniform_list("fonts", names.len(), move |range, _, _| {
                    range
                        .map(|i| {
                            let name = names[i].clone();
                            let view = view.clone();
                            div()
                                .id(ElementId::NamedInteger("font".into(), i as u64))
                                .w_full()
                                .h(px(30.))
                                .flex()
                                .items_center()
                                .px_2()
                                .rounded_sm()
                                .cursor_pointer()
                                .font_family(name.clone())
                                .when(name.as_ref() == current, |d| {
                                    d.text_color(rgb(theme::ACCENT))
                                })
                                .hover(|d| d.bg(rgb(theme::HOVER)))
                                .child(div().truncate().child(name.clone()))
                                .on_click(move |_, _, cx| {
                                    view.update(cx, |this, cx| {
                                        this.fonts_open = false;
                                        this.change_look(of, cx, |l| l.font = name.to_string())
                                    })
                                })
                        })
                        .collect()
                })
                .h(px(210.))
                .rounded_md()
                .bg(rgb(theme::BACKGROUND))
                .into_any_element()
            })
    }

    /// Everything about how the subtitles look.
    pub(crate) fn look_controls(
        &self,
        of: LookOf,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(field("Diseños", self.designs(of, enabled, cx)))
            .child(button(
                "look-open",
                if self.look_open {
                    "Ocultar opciones"
                } else {
                    "Cambiar letra, color y borde…"
                },
                false,
                true,
                cx.listener(|this, _, _, cx| {
                    this.look_open = !this.look_open;
                    cx.notify();
                }),
            ))
            .when(self.look_open, |d| {
                d.child(self.look_details(of, enabled, cx))
            })
            .into_any_element()
    }

    fn look_details(&self, of: LookOf, enabled: bool, cx: &mut Context<Self>) -> Div {
        let look = self.look(of).clone();
        let view = cx.entity();
        let choose = |change: fn(&mut TextLook, usize)| {
            let view = view.clone();
            move |i: usize, _: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| this.change_look(of, cx, |l| change(l, i)))
            }
        };
        let upper = view.clone();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(field(
                "Cómo sigue la voz",
                segmented(
                    "follow",
                    &FOLLOWS,
                    look.follow.index(),
                    enabled,
                    choose(|l, i| l.follow = Follow::from_index(i)),
                ),
            ))
            .child(field(
                "Tipografía",
                div()
                    .flex()
                    .gap_2()
                    .child(in_font(div().flex_1().min_w_0(), &look.font).child(button(
                        "font-open",
                        look.font.clone(),
                        false,
                        enabled,
                        cx.listener(|this, _, _, cx| this.open_fonts(cx)),
                    )))
                    .child(button(
                        "font-add",
                        "Usar la mía…",
                        false,
                        enabled,
                        cx.listener(move |this, _, _, cx| this.pick_font(of, cx)),
                    )),
            ))
            .when(self.fonts_open && enabled, |d| {
                d.child(self.font_list(of, cx))
            })
            .child(field(
                "Color del texto",
                self.colors(
                    of,
                    "text-color",
                    look.color,
                    enabled,
                    |l, c| l.color = c,
                    cx,
                ),
            ))
            .when(look.follow != Follow::Still, |d| {
                d.child(field(
                    if look.follow == Follow::Single {
                        "Color de las palabras que destacan"
                    } else {
                        "Color de la palabra que se dice"
                    },
                    self.colors(
                        of,
                        "accent-color",
                        look.accent,
                        enabled,
                        |l, c| l.accent = c,
                        cx,
                    ),
                ))
            })
            .child(field(
                "Borde",
                segmented(
                    "text-border",
                    &TEXT_BORDERS,
                    look.border.index(),
                    enabled,
                    choose(|l, i| l.border = TextBorder::from_index(i)),
                ),
            ))
            .child(checkbox(
                "uppercase",
                "Todo en MAYÚSCULAS",
                look.uppercase,
                enabled,
                move |on, _, cx| {
                    upper.update(cx, |this, cx| {
                        this.change_look(of, cx, |l| l.uppercase = on)
                    })
                },
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_gives_a_colour_and_finds_it_again() {
        assert_eq!(rainbow(0.0), 0xFF0000);
        assert_eq!(rainbow(1.0 / 3.0), 0x00FF00);
        assert_eq!(rainbow(2.0 / 3.0), 0x0000FF);
        for share in [0.1, 0.35, 0.6, 0.9] {
            assert!((hue(rainbow(share)) - share).abs() < 0.01, "{share}");
        }
        assert_eq!(hue(0xFFFFFF), 0.0);
    }

    #[test]
    fn choices_and_their_names_match() {
        assert_eq!(FOLLOWS.len(), Follow::ALL.len());
        assert_eq!(TEXT_BORDERS.len(), TextBorder::ALL.len());
        assert_eq!(TextLook::default(), TextLook::designs()[0].1);
    }
}
