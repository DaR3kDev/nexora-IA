//! Drawing where the camera is on a picture of the user's own video.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Entity, IntoElement, MouseButton, ParentElement, Pixels, Point,
    Styled, Window, canvas, div, prelude::*, px, relative, rgb,
};

use crate::parts::theme;
use crate::parts::widgets::caption;
use crate::shell::window::MainWindow;
use crate::state::Sample;

/// A place in the video, in shares of its width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for CameraBox {
    fn default() -> Self {
        Self {
            x: 0.72,
            y: 0.0,
            w: 0.28,
            h: 0.35,
        }
    }
}

impl CameraBox {
    /// The smallest side: less is a slip of the hand, and a blurry clip.
    const LEAST: f32 = 0.05;

    /// The same place, moved or resized if it does not fit in the video.
    pub fn inside(self) -> Self {
        let w = self.w.clamp(Self::LEAST, 1.0);
        let h = self.h.clamp(Self::LEAST, 1.0);
        Self {
            x: self.x.clamp(0.0, 1.0 - w),
            y: self.y.clamp(0.0, 1.0 - h),
            w,
            h,
        }
    }

    /// Between two opposite corners, in any order.
    fn between(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs(),
            h: (a.1 - b.1).abs(),
        }
        .inside()
    }
}

/// The video with the camera marked; dragging over it marks another place.
pub(crate) fn camera_picker(
    id: &'static str,
    video: Option<&Sample>,
    camera: CameraBox,
    enabled: bool,
    view: &Entity<MainWindow>,
    on_change: impl Fn(&mut MainWindow, CameraBox, &mut gpui::Context<MainWindow>) + 'static,
) -> AnyElement {
    const SIZE: (f32, f32) = (360., 240.);
    let Some(video) = video else {
        return caption("Agrega un video para marcar en él tu cámara").into_any_element();
    };
    let (width, height) = video.fit(SIZE);
    let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let measured = area.clone();
    let share = move |at: Point<Pixels>| {
        let area = area.get();
        let part = |at: Pixels, from: Pixels, size: Pixels| {
            ((at - from) / size.max(px(1.))).clamp(0.0, 1.0)
        };
        (
            part(at.x, area.origin.x, area.size.width),
            part(at.y, area.origin.y, area.size.height),
        )
    };
    let (begin, share) = (share.clone(), share);
    let (pressed, moved) = (view.clone(), view.clone());
    let picture = div()
        .id(id)
        .relative()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .child(video.picture.draw().w(px(width)).h(px(height)))
        .child(
            canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                .absolute()
                .inset_0()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(relative(camera.x))
                .top(relative(camera.y))
                .w(relative(camera.w))
                .h(relative(camera.h))
                .border_2()
                .border_color(rgb(theme::ACCENT)),
        )
        .when(enabled, |d| {
            d.cursor_crosshair()
                .on_mouse_down(MouseButton::Left, move |e, _: &mut Window, cx: &mut App| {
                    let at = begin(e.position);
                    pressed.update(cx, |this, _| this.camera_corner = Some(at));
                })
                .on_mouse_move(move |e, _, cx| {
                    let to = share(e.position);
                    let dragging = e.dragging();
                    moved.update(cx, |this, cx| match this.camera_corner {
                        Some(from) if dragging => {
                            // A click that trembles does not lose the place.
                            let far = (from.0 - to.0).abs().max((from.1 - to.1).abs());
                            if far >= 0.02 {
                                on_change(this, CameraBox::between(from, to), cx);
                            }
                        }
                        _ => this.camera_corner = None,
                    });
                })
        });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .justify_center()
                .p_2()
                .rounded_lg()
                .bg(rgb(theme::BACKGROUND))
                .child(picture),
        )
        .child(caption(
            "Arrastra de una esquina a otra de tu cámara para marcarla",
        ))
        .into_any_element()
}

#[test]
fn a_place_is_drawn_from_any_corner_and_stays_inside() {
    let place = CameraBox::between((0.25, 0.5), (0.75, 0.75));
    assert_eq!(place, CameraBox::between((0.75, 0.75), (0.25, 0.5)));
    assert_eq!((place.x, place.y, place.w, place.h), (0.25, 0.5, 0.5, 0.25));
    let tiny = CameraBox::between((1.0, 1.0), (1.0, 1.0));
    assert!(tiny.w > 0.0 && tiny.x + tiny.w <= 1.0 && tiny.y + tiny.h <= 1.0);
}
