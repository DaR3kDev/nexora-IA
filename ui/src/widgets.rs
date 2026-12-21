//! Small shared controls (gpui has no widget set of its own).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, FontWeight, IntoElement, MouseButton, ParentElement,
    Pixels, SharedString, Styled, Window, canvas, div, prelude::*, px, relative, rgb,
};

use crate::theme::{self, Tone};

fn button_base(
    id: ElementId,
    label: SharedString,
    (bg, hover, border, text): (u32, u32, u32, u32),
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let base = div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .justify_center()
        .items_center()
        .h(px(theme::CONTROL_HEIGHT))
        .px_4()
        .rounded_md()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(text))
        .whitespace_nowrap()
        .child(label);
    if enabled {
        base.cursor_pointer()
            .hover(move |s| s.bg(rgb(hover)))
            .on_click(on_click)
    } else {
        base.opacity(0.4)
    }
}

/// A button: `primary` is the filled accent one (one per area). A disabled button is
/// dimmed and has no click handler.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let colors = if primary {
        (theme::ACCENT, theme::ACCENT_HOVER, theme::ACCENT, 0xffffff)
    } else {
        (theme::RAISED, theme::HOVER, theme::BORDER, theme::TEXT)
    };
    button_base(id.into(), label.into(), colors, enabled, on_click)
}

/// A red-outlined button for stopping or deleting.
pub fn danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let colors = (theme::ERROR_SOFT, 0x4a1f22, 0x5a2427, theme::ERROR);
    button_base(id.into(), label.into(), colors, enabled, on_click)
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
                .px_3()
                .py_1p5()
                .rounded_md()
                .text_sm()
                .whitespace_nowrap()
                .when(active, |d| {
                    d.bg(rgb(theme::ACCENT))
                        .text_color(rgb(0xffffff))
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!active, |d| d.text_color(rgb(theme::MUTED)))
                .child(*label);
            if enabled && !active {
                item.cursor_pointer()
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
        .w(px(34.))
        .h(px(20.))
        .p(px(2.))
        .rounded_full()
        .flex()
        .when(checked, |d| d.justify_end())
        .bg(rgb(if checked { theme::ACCENT } else { theme::HOVER }))
        .child(div().size(px(16.)).rounded_full().bg(rgb(0xffffff)));
    let row = div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .child(track)
        .child(label);
    if enabled {
        row.cursor_pointer()
            .on_click(move |_, window, cx| on_toggle(!checked, window, cx))
    } else {
        row.opacity(0.45)
    }
}

/// A plain card.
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

/// A card with a title.
pub fn section(title: impl Into<SharedString>) -> Div {
    card().child(
        div()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .child(title.into()),
    )
}

/// A card for one numbered step ("1 · Videos").
pub fn step(number: u8, title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Div {
    card().child(
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_shrink_0()
                    .size(px(24.))
                    .rounded_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .bg(rgb(theme::ACCENT_SOFT))
                    .text_color(rgb(theme::ACCENT_HOVER))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .child(number.to_string()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.into()),
                    )
                    .child(caption(hint)),
            ),
    )
}

/// Title and one-line explanation at the top of a page.
pub fn page_header(title: &'static str, subtitle: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(subtitle),
        )
}

pub fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(rgb(theme::MUTED))
        .child(text.into())
}

/// A small coloured pill ("Listo", "Falta", "Local").
pub fn badge(text: impl Into<SharedString>, tone: Tone) -> impl IntoElement {
    let (fg, bg) = tone.colors();
    div()
        .flex_shrink_0()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(text.into())
}

/// A coloured dot (drawn, so it never turns into an emoji).
pub fn dot(tone: Tone) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .size(px(8.))
        .rounded_full()
        .bg(rgb(tone.colors().0))
}

/// A tinted message box: a title and an explanation.
pub fn banner(tone: Tone, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    let (fg, bg) = tone.colors();
    div()
        .flex()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .rounded_lg()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .child(div().pt(px(6.)).child(dot(tone)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(fg))
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::TEXT))
                        .child(text.into()),
                ),
        )
}

pub fn progress_bar(fraction: f32) -> impl IntoElement {
    div()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(rgb(theme::RAISED))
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
        .h(px(22.))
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
                .ml(px(-7.))
                .size(px(14.))
                .rounded_full()
                .bg(rgb(0xffffff)),
        )
}
