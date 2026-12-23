//! Small shared controls (gpui has no widget set of its own).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, FontWeight, IntoElement, MouseButton, ParentElement,
    Pixels, SharedString, Stateful, Styled, Window, canvas, div, prelude::*, px, relative, rgb,
    transparent_black,
};

use crate::parts::icons::{icon, tooltip};
use crate::parts::theme::{self, Tone};

/// For what can be clicked and has a border: Tab reaches it, Enter or Space press it, and
/// its border tells where the keyboard is.
pub trait Reachable: InteractiveElement {
    fn reachable(self) -> Self {
        self.tab_index(0)
            .focus_visible(|s| s.border_color(rgb(theme::TEXT)))
    }
}

impl Reachable for Stateful<Div> {}

/// Colours of a button: background, under the pointer, border and text.
type Colors = (u32, u32, u32, u32);

fn button_base(
    id: ElementId,
    label: SharedString,
    key: Option<&'static str>,
    colors: Colors,
    weight: FontWeight,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    // A disabled button loses its colour, so it never looks like the one to press.
    let (bg, hover, border, text) = if enabled {
        colors
    } else {
        (theme::PANEL, theme::PANEL, theme::BORDER, theme::FAINT)
    };
    let base = div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .justify_center()
        .items_center()
        .h(gpui::rems(theme::CONTROL_HEIGHT / 16.))
        .px_4()
        .rounded_md()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_sm()
        .font_weight(weight)
        .text_color(rgb(text))
        .whitespace_nowrap()
        .gap_2()
        .child(label)
        .when_some(key.filter(|_| enabled), |d, key| {
            d.child(key_cap(key, text))
        });
    if enabled {
        base.reachable()
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(hover)))
            .on_click(on_click)
    } else {
        base
    }
}

/// A key to press, drawn as the one on the keyboard.
pub fn key_cap(key: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex_shrink_0()
        .px_1p5()
        .rounded_sm()
        .border_1()
        .border_color(rgb(color).opacity(0.35))
        .text_xs()
        .font_weight(FontWeight::NORMAL)
        .text_color(rgb(color).opacity(0.75))
        .whitespace_nowrap()
        .child(key.into())
}

/// A button: `primary` is the filled light one (one per area). A disabled button is
/// dimmed and has no click handler.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button_with_key(id, label, None, primary, enabled, on_click)
}

/// A button that shows the key that does the same.
pub fn button_with_key(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    key: Option<&'static str>,
    primary: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (colors, weight) = if primary {
        (
            (
                theme::PRIMARY,
                theme::PRIMARY_HOVER,
                theme::PRIMARY,
                theme::ON_PRIMARY,
            ),
            FontWeight::MEDIUM,
        )
    } else {
        (
            (theme::RAISED, theme::HOVER, theme::HOVER, theme::TEXT),
            FontWeight::NORMAL,
        )
    };
    button_base(
        id.into(),
        label.into(),
        key,
        colors,
        weight,
        enabled,
        on_click,
    )
}

/// A button without a box, for what is seldom needed.
pub fn quiet_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .h(gpui::rems(theme::CONTROL_HEIGHT / 16.))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(transparent_black())
        .reachable()
        .text_sm()
        .text_color(rgb(theme::MUTED))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
        .on_click(on_click)
        .child(label.into())
}

/// A red button for stopping or deleting.
pub fn danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let colors = (theme::PANEL, theme::ERROR_SOFT, theme::HOVER, theme::ERROR);
    button_base(
        id.into(),
        label.into(),
        None,
        colors,
        FontWeight::NORMAL,
        enabled,
        on_click,
    )
}

/// The brand: a moment between two cut marks.
pub fn mark(size: f32) -> impl IntoElement {
    icon("mark").size(px(size)).text_color(rgb(theme::ACCENT))
}

/// Cut marks at the corners of an area where videos are dropped (it must be `relative`).
pub fn cut_marks() -> [Div; 4] {
    marks(theme::FAINT)
}

pub fn marks(color: u32) -> [Div; 4] {
    let corner = || div().absolute().size(px(16.)).border_color(rgb(color));
    [
        corner().top_0().left_0().border_t_2().border_l_2(),
        corner().top_0().right_0().border_t_2().border_r_2(),
        corner().bottom_0().left_0().border_b_2().border_l_2(),
        corner().bottom_0().right_0().border_b_2().border_r_2(),
    ]
}

/// What an empty area is for, in its middle.
pub fn empty(title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .justify_center()
        .items_center()
        .gap_1()
        .p_4()
        .text_center()
        .child(div().text_sm().child(title.into()))
        .child(caption(text).max_w(px(360.)))
}

/// A control under its name.
pub fn field(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .child(caption(label))
        .child(control)
}

/// A row of mutually exclusive options.
pub fn segmented(
    id: &'static str,
    options: &[&'static str],
    selected: usize,
    enabled: bool,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    div()
        .flex()
        .flex_wrap()
        .gap_1()
        .p_1()
        .rounded_lg()
        .bg(rgb(theme::BACKGROUND))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .children(options.iter().enumerate().map(|(i, label)| {
            let on_select = on_select.clone();
            let active = i == selected;
            let item = div()
                .id(ElementId::NamedInteger(id.into(), i as u64))
                .flex_1()
                .flex()
                .justify_center()
                .px_1p5()
                .py_1()
                .rounded_sm()
                .border_1()
                .border_color(transparent_black())
                .text_sm()
                .whitespace_nowrap()
                .when(active, |d| {
                    d.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT))
                })
                .when(!active, |d| d.text_color(rgb(theme::MUTED)))
                .child(*label);
            if enabled && !active {
                item.reachable()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::RAISED)).text_color(rgb(theme::TEXT)))
                    .on_click(move |_, window, cx| on_select(i, window, cx))
            } else if !enabled {
                item.opacity(0.45)
            } else {
                item
            }
        }))
}

/// A switch-like checkbox with a label.
pub fn checkbox(
    id: &'static str,
    label: &'static str,
    checked: bool,
    enabled: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let track = div()
        .flex_shrink_0()
        .w(px(36.))
        .h(px(20.))
        .p(px(2.))
        .rounded_full()
        .flex()
        .when(checked, |d| d.justify_end())
        .bg(rgb(if checked { theme::ACCENT } else { theme::HOVER }))
        .child(div().size(px(16.)).rounded_full().bg(rgb(theme::TEXT)));
    let row = div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .rounded_md()
        .border_1()
        .border_color(transparent_black())
        .text_sm()
        .child(track)
        .child(div().flex_1().min_w_0().child(label));
    if enabled {
        row.reachable()
            .cursor_pointer()
            .on_click(move |_, window, cx| on_toggle(!checked, window, cx))
    } else {
        row.opacity(0.45)
    }
}

/// Things one under another.
pub fn block() -> Div {
    div().flex().flex_col().gap_3()
}

/// The content of one of the two parts of a page, as tall as it.
pub fn pane() -> Div {
    block().size_full()
}

/// Blocks with a hairline between them.
pub fn divided(blocks: impl IntoIterator<Item = Div>) -> Vec<Div> {
    let line = |(i, block): (usize, Div)| {
        block.flex_shrink_0().when(i > 0, |d| {
            d.pt_5().border_t_1().border_color(rgb(theme::BORDER))
        })
    };
    blocks.into_iter().enumerate().map(line).collect()
}

/// The chosen one of a list: a cut mark on its edge.
pub fn cut_edge() -> Div {
    div()
        .absolute()
        .left_0()
        .top_2()
        .bottom_2()
        .w(px(5.))
        .border_l_2()
        .border_t_2()
        .border_b_2()
        .border_color(rgb(theme::ACCENT))
}

/// A row to choose from a list.
pub fn list_row(id: impl Into<ElementId>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(transparent_black())
        .reachable()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::RAISED)))
        .when(active, |d| d.bg(rgb(theme::RAISED)).child(cut_edge()))
}

/// A small button for what is done to each thing of a list.
pub fn small_button(
    id: impl Into<ElementId>,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .items_center()
        .h(px(28.))
        .px_2()
        .rounded_md()
        .bg(rgb(theme::RAISED))
        .border_1()
        .border_color(rgb(theme::HOVER))
        .reachable()
        .text_xs()
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::HOVER)))
        .on_click(on_click)
        .child(label)
}

/// The same without words; they appear next to the pointer.
pub fn icon_button(
    id: impl Into<ElementId>,
    drawing: &'static str,
    hint: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_shrink_0()
        .size(px(28.))
        .flex()
        .justify_center()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(transparent_black())
        .reachable()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::HOVER)))
        .on_click(on_click)
        .tooltip(tooltip(hint))
        .child(icon(drawing).size(px(16.)).text_color(rgb(theme::MUTED)))
}

/// What Nexora does with a video: from all that is said, the moments worth keeping.
pub fn moments() -> Div {
    const PARTS: [(usize, bool); 5] = [(9, false), (8, true), (12, false), (11, true), (6, false)];
    let mut n = 0;
    let parts = PARTS.map(|(bars, kept)| {
        let first = n;
        n += bars;
        let bars = (first..n).map(move |i| {
            let height = 8. + ((i * 7 + i * i * 3) % 13) as f32 * if kept { 2.6 } else { 1.4 };
            let color = if kept { theme::MUTED } else { theme::HOVER };
            div().w(px(3.)).h(px(height)).rounded_full().bg(rgb(color))
        });
        let mark = || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(6.))
                .border_t_2()
                .border_b_2()
                .border_color(rgb(theme::ACCENT))
        };
        div()
            .relative()
            .h_full()
            .flex()
            .items_center()
            .gap(px(3.))
            .children(bars)
            .when(kept, |d| {
                d.px_3()
                    .child(mark().left_0().border_l_2())
                    .child(mark().right_0().border_r_2())
            })
    });
    div().h(px(56.)).flex().gap_2().children(parts)
}

/// A card apart from what is around it.
pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_xl()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER))
}

/// The name of a card or of a part of it.
pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// A block with a title.
pub fn section(title: impl Into<SharedString>) -> Div {
    block().child(heading(title))
}

/// A block for one numbered step ("1  Videos").
pub fn step(number: u8, title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Div {
    block().child(
        div()
            .flex()
            .gap_3()
            .child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(rgb(theme::FAINT))
                    .child(number.to_string()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(heading(title))
                    .child(caption(hint)),
            ),
    )
}

pub fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(rgb(theme::MUTED))
        .child(text.into())
}

/// A short state ("Listo", "Falta", "Gratis"): a dot when its colour says something.
pub fn badge(text: impl Into<SharedString>, tone: Tone) -> impl IntoElement {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .text_xs()
        .text_color(rgb(if matches!(tone, Tone::Warn | Tone::Error) {
            tone.color()
        } else {
            theme::MUTED
        }))
        .whitespace_nowrap()
        .when(tone != Tone::Neutral, |d| d.child(dot(tone)))
        .child(text.into())
}

/// A coloured dot (drawn, so it never turns into an emoji).
pub fn dot(tone: Tone) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .size(px(6.))
        .rounded_full()
        .bg(rgb(tone.color()))
}

/// A message box: a title and an explanation.
pub fn banner(tone: Tone, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .rounded_xl()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .child(div().pt(px(8.)).child(dot(tone)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .min_w_0()
                .child(heading(title))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(text.into()),
                ),
        )
}

pub fn progress_bar(fraction: f32) -> impl IntoElement {
    div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(rgb(theme::HOVER))
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(theme::ACCENT))
                .w(relative(fraction.clamp(0.0, 1.0))),
        )
}

/// A bar to pick a value from 0 to 1 by clicking or dragging.
pub fn slider(
    id: &'static str,
    value: f32,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let value = value.clamp(0.0, 1.0);
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let measured = bounds.clone();
    let pick = Rc::new(move |x: Pixels, window: &mut Window, cx: &mut App| {
        let area = bounds.get();
        if area.size.width > px(0.) {
            let share = (x - area.origin.x) / area.size.width;
            on_change(share.clamp(0.0, 1.0), window, cx);
        }
    });
    let drag = pick.clone();
    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(24.))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            pick(e.position.x, window, cx)
        })
        .on_mouse_move(move |e, window, cx| {
            if e.dragging() {
                drag(e.position.x, window, cx)
            }
        })
        .child(
            canvas(move |area, _, _| measured.set(area), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(progress_bar(value))
        .child(
            div()
                .absolute()
                .left(relative(value))
                .ml(px(-8.))
                .size(px(16.))
                .rounded_full()
                .bg(rgb(theme::TEXT)),
        )
}
