//! Icons of the app, drawn as lines and kept inside the program.

use std::borrow::Cow;

use gpui::{AnyView, App, AppContext, AssetSource, Context, IntoElement, Render, SharedString};
use gpui::{ParentElement, Result, Styled, Svg, Window, div, px, rgb, svg};

use crate::parts::theme;

/// Name and drawing, on a 24 × 24 square.
const ICONS: [(&str, &str); 20] = [
    (
        "assistant",
        "<path d='M20 4H4v13h4v4l5-4h7z'/><path d='M8 9h8M8 12.5h5'/>",
    ),
    (
        "clips",
        "<circle cx='6' cy='6' r='3'/><circle cx='6' cy='18' r='3'/><path d='M20 4 8.4 15.8M8.4 8.2 20 20'/>",
    ),
    (
        "library",
        "<rect x='3' y='8' width='18' height='12' rx='2'/><path d='M5.5 4.5h13M10.5 11.3v5.4l4.4-2.7z'/>",
    ),
    ("folder", "<path d='M3 5.5h6l2.2 2.8H21v10.2H3z'/>"),
    (
        "kick",
        "<circle cx='12' cy='12' r='2.5'/><path d='M7.5 7.5a6.4 6.4 0 0 0 0 9M16.5 7.5a6.4 6.4 0 0 1 0 9M4.6 4.6a10.5 10.5 0 0 0 0 14.8M19.4 4.6a10.5 10.5 0 0 1 0 14.8'/>",
    ),
    (
        "edit",
        "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M10 8.5v7l5.5-3.5z'/>",
    ),
    (
        "social",
        "<circle cx='18' cy='5' r='3'/><circle cx='6' cy='12' r='3'/><circle cx='18' cy='19' r='3'/><path d='m8.7 13.5 6.6 4M15.3 6.5l-6.6 4'/>",
    ),
    (
        "skills",
        "<path d='M12 6.5C10 5 7 4.5 3 4.5v14c4 0 7 .5 9 2 2-1.5 5-2 9-2v-14c-4 0-7 .5-9 2zM12 6.5v14'/>",
    ),
    (
        "ai",
        "<rect x='6' y='6' width='12' height='12' rx='2'/><path d='M10 10h4v4h-4zM9 2.5V6M15 2.5V6M9 18v3.5M15 18v3.5M2.5 9H6M2.5 15H6M18 9h3.5M18 15h3.5'/>",
    ),
    (
        "setup",
        "<rect x='3' y='4' width='18' height='12' rx='2'/><path d='M8 20.5h8M12 16v4.5'/>",
    ),
    ("update", "<path d='M12 3.5v12M7 11l5 5 5-5M4 20.5h16'/>"),
    ("check", "<path d='M5.5 12.5l4.5 4.5 8.5-9.5'/>"),
    ("close", "<path d='M7 7l10 10M17 7 7 17'/>"),
    (
        "clock",
        "<circle cx='12' cy='12' r='9'/><path d='M12 7v5.2l3.4 2'/>",
    ),
    (
        "done",
        "<circle cx='12' cy='12' r='9'/><path d='m8 12.3 2.8 2.8L16 9.6'/>",
    ),
    (
        "info",
        "<circle cx='12' cy='12' r='9'/><path d='M12 11v5.5M12 7.6v.1'/>",
    ),
    (
        "need",
        "<path d='M12 4 2.8 19.5h18.4zM12 10v4.5M12 16.9v.1'/>",
    ),
    (
        "failed",
        "<circle cx='12' cy='12' r='9'/><path d='m9 9 6 6M15 9l-6 6'/>",
    ),
    ("play", "<path d='M8 5.5v13l10.5-6.5z'/>"),
    // The brand: a moment between two cut marks.
    (
        "mark",
        "<path stroke-width='2.4' d='M8 3.5H3.5v17H8M16 3.5h4.5v17H16'/><path fill='black' d='M9.8 8.4v7.2l5.6-3.6z'/>",
    ),
];

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let found = ICONS.iter().find(|(name, _)| *name == path);
        Ok(found.map(|(_, drawing)| {
            format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' \
                 fill='none' stroke='black' stroke-width='1.5' stroke-linecap='round' \
                 stroke-linejoin='round'>{drawing}</svg>"
            )
            .into_bytes()
            .into()
        }))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(name, _)| (*name).into()).collect())
    }
}

/// An icon; it takes the colour given with `text_color`.
pub fn icon(name: &'static str) -> Svg {
    svg().path(name).size(px(18.)).flex_shrink_0()
}

struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(theme::RAISED))
            .border_1()
            .border_color(rgb(theme::HOVER))
            .text_xs()
            .text_color(rgb(theme::TEXT))
            .child(self.0.clone())
    }
}

/// For `.tooltip(…)`: a short text next to the pointer.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}
