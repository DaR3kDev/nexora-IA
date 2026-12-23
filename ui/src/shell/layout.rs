//! How the pages adapt to the size of the window: one place for every limit.

use gpui::{
    AnyElement, Context, Div, IntoElement, ParentElement, Pixels, Size, Styled, div, prelude::*,
    px, rems, rgb,
};

use crate::parts::theme;
use crate::parts::widgets::segmented;
use crate::shell::window::MainWindow;

/// Smallest window the pages are made for.
pub const MIN_WINDOW: (f32, f32) = (520., 480.);
/// Below this width the navigation bar only shows icons.
const RAIL_BELOW: f32 = 1000.;
/// A page narrower than this shows one of its two parts at a time.
const SPLIT_FROM: f32 = 820.;
/// Limits of the narrower of the two parts.
const SIDE: (f32, f32) = (300., 480.);
/// From this size on everything is drawn larger: a big screen is looked at from further away.
const LARGE_FROM: (f32, f32) = (1900., 900.);
const LARGE: f32 = 1.125;
/// Room around the page, which lies on the window like a sheet on a table.
pub const EDGE: f32 = 8.;
/// Corners of the page, and what is left of them inside its border.
pub const CORNER: f32 = 12.;

/// Measures of the window being drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: f32,
    pub height: f32,
}

impl Screen {
    pub fn new(size: Size<Pixels>) -> Self {
        Self {
            width: size.width.into(),
            height: size.height.into(),
        }
    }

    /// How much larger than usual texts and controls are.
    pub fn scale(self) -> f32 {
        if self.width >= LARGE_FROM.0 && self.height >= LARGE_FROM.1 {
            LARGE
        } else {
            1.
        }
    }

    /// Width of the navigation bar.
    pub fn bar(self) -> f32 {
        if self.rail() {
            theme::RAIL_WIDTH
        } else {
            theme::SIDEBAR_WIDTH * self.scale()
        }
    }

    /// Width inside the wider part of a page, whose other part takes `share`.
    pub fn main(self, share: f32) -> f32 {
        let side = if self.split() { self.side(share) } else { 0. };
        self.page() - side - 2. * self.padding()
    }

    /// The navigation bar is reduced to icons.
    pub fn rail(self) -> bool {
        self.width < RAIL_BELOW
    }

    /// Too low for explanations that can be done without.
    pub fn short(self) -> bool {
        self.height < 600.
    }

    /// Space at each side of a page.
    pub fn padding(self) -> f32 {
        if self.width < 760. {
            16.
        } else {
            20. * self.scale()
        }
    }

    /// Width of the page, without the navigation bar.
    pub fn page(self) -> f32 {
        self.width - self.bar() - EDGE
    }

    /// There is room for two parts side by side.
    pub fn split(self) -> bool {
        self.page() >= SPLIT_FROM
    }

    /// Width of the narrower part, as a share of the page.
    pub fn side(self, share: f32) -> f32 {
        (self.page() * share).clamp(SIDE.0, SIDE.1 * self.scale())
    }
}

/// What is read or filled in keeps a comfortable width, in the middle of the room there is.
pub fn column(width: f32) -> Div {
    div()
        .size_full()
        .max_w(rems(width / 16.))
        .mx_auto()
        .flex()
        .flex_col()
        .gap_3()
}

/// Which of the two parts of a page is the narrower one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    First,
    Second,
}

impl MainWindow {
    /// The two parts of a page, docked with a hairline between them: side by side, or one at a time with a selector on top.
    /// `share` is the part of the width for the narrower one.
    pub(crate) fn panes(
        &self,
        names: [&'static str; 2],
        parts: [AnyElement; 2],
        side: Side,
        share: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.screen.split() {
            let shown = self.pane.min(1);
            let view = cx.entity();
            let part = parts.into_iter().nth(shown);
            return div()
                .size_full()
                .p(px(self.screen.padding()))
                .flex()
                .flex_col()
                .gap_3()
                .child(segmented("panes", &names, shown, true, move |i, _, cx| {
                    view.update(cx, |this, cx| {
                        this.pane = i;
                        cx.notify();
                    })
                }))
                .child(div().flex_1().min_h_0().children(part))
                .into_any_element();
        }
        let width = px(self.screen.side(share));
        let [first, second] = parts;
        let corner = px(CORNER - 1.);
        let place = |part: AnyElement, narrow: bool| {
            div()
                .h_full()
                .p(px(self.screen.padding()))
                .when(narrow, |d| {
                    let d = d
                        .flex_shrink_0()
                        .w(width)
                        .bg(rgb(theme::PANEL))
                        .border_color(rgb(theme::BORDER));
                    match side {
                        Side::First => d.border_r_1().rounded_bl(corner),
                        Side::Second => d.border_l_1().rounded_br(corner),
                    }
                })
                .when(!narrow, |d| d.flex_1().min_w_0())
                .child(part)
        };
        div()
            .size_full()
            .flex()
            .child(place(first, side == Side::First))
            .child(place(second, side == Side::Second))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_large_window_is_drawn_larger() {
        let at = |w: f32, h: f32| Screen::new(gpui::size(px(w), px(h)));
        assert_eq!(at(1280., 820.).scale(), 1.);
        assert_eq!(at(2540., 700.).scale(), 1.);
        let large = at(2540., 1380.);
        assert!(large.scale() > 1.);
        assert!(large.bar() > at(1280., 820.).bar());
        // Both parts and the room around the main one add up to the page.
        let whole = large.main(0.42) + large.side(0.42) + 2. * large.padding();
        assert!((whole - large.page()).abs() < 0.01);
    }

    #[test]
    fn the_layout_follows_the_window() {
        let at = |width| Screen {
            width,
            height: 760.,
        };
        assert!(at(1280.).split() && !at(1280.).rail());
        assert!(at(960.).split() && at(960.).rail());
        assert!(!at(700.).split() && at(700.).rail());
        // Making the window wider never takes the second part away.
        let mut was = false;
        for width in 520..2600 {
            let screen = at(width as f32);
            assert!(
                !was || screen.split() || screen.width == RAIL_BELOW,
                "{width}"
            );
            was = screen.split();
            if was {
                // The main part always keeps more room than a narrow window has.
                assert!(
                    screen.page() - screen.side(0.44) - 2. * screen.padding() >= 380.,
                    "{width}"
                );
            }
        }
        assert!(at(RAIL_BELOW).split() || at(RAIL_BELOW).page() > 700.);
    }
}
