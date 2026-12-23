//! The multi-line mode of [`TextInput`]: wrapped lines, scrolling and up/down movement.

use gpui::{AvailableSpace, FocusHandle, Font, Hsla, WrappedLine, white};

use super::*;

const LINE_HEIGHT: Pixels = px(21.);
const TEXT_SIZE: Pixels = px(13.5);

/// A paragraph on screen.
pub(super) struct Paragraph {
    /// Byte where it starts in the text.
    start: usize,
    /// Distance from the top of the text.
    top: Pixels,
    line: WrappedLine,
}

/// The text as it was last drawn.
pub(super) struct AreaLayout {
    paragraphs: Vec<Paragraph>,
    bounds: Bounds<Pixels>,
}

fn shape(
    text: &SharedString,
    font: Font,
    color: Hsla,
    width: Pixels,
    window: &Window,
) -> Vec<Paragraph> {
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = window
        .text_system()
        .shape_text(text.clone(), TEXT_SIZE, &[run], Some(width), None)
        .unwrap_or_default();
    let (mut start, mut top) = (0, px(0.));
    lines
        .into_iter()
        .map(|line| {
            let paragraph = Paragraph { start, top, line };
            // The line break itself is one byte.
            start += paragraph.line.len() + 1;
            top += paragraph.line.size(LINE_HEIGHT).height;
            paragraph
        })
        .collect()
}

fn height(paragraphs: &[Paragraph]) -> Pixels {
    paragraphs
        .last()
        .map_or(LINE_HEIGHT, |p| p.top + p.line.size(LINE_HEIGHT).height)
}

/// Where a byte of the text is, from the top left of the text.
fn position(paragraphs: &[Paragraph], index: usize) -> Point<Pixels> {
    let Some(p) = paragraphs.iter().rev().find(|p| p.start <= index) else {
        return point(px(0.), px(0.));
    };
    let inside = p
        .line
        .position_for_index((index - p.start).min(p.line.len()), LINE_HEIGHT)
        .unwrap_or_default();
    point(inside.x, inside.y + p.top)
}

impl AreaLayout {
    /// The byte closest to a point of the window.
    pub(super) fn index_for(&self, at: Point<Pixels>) -> usize {
        let inside = at - self.bounds.origin;
        let Some(p) = self
            .paragraphs
            .iter()
            .rev()
            .find(|p| p.top <= inside.y.max(px(0.)))
        else {
            return 0;
        };
        let last_row = p.line.size(LINE_HEIGHT).height - LINE_HEIGHT / 2.;
        let place = point(
            inside.x.max(px(0.)),
            (inside.y - p.top).clamp(px(0.), last_row),
        );
        let (Ok(i) | Err(i)) = p.line.closest_index_for_position(place, LINE_HEIGHT);
        p.start + i
    }

    /// The byte one row above or below.
    pub(super) fn vertical(&self, index: usize, down: bool) -> usize {
        let at = position(&self.paragraphs, index);
        let y = at.y + LINE_HEIGHT * if down { 1.5 } else { -0.5 };
        if y < px(0.) {
            return 0;
        }
        if y > height(&self.paragraphs) {
            return self.paragraphs.last().map_or(0, |p| p.start + p.line.len());
        }
        self.index_for(self.bounds.origin + point(at.x, y))
    }

    /// Place of the cursor in the window, for the system's keyboard helpers.
    pub(super) fn cursor(&self, index: usize) -> Bounds<Pixels> {
        let at = self.bounds.origin + position(&self.paragraphs, index);
        Bounds::new(at, size(px(2.), LINE_HEIGHT))
    }
}

pub(super) struct AreaElement {
    pub(super) input: Entity<TextInput>,
}

impl Element for AreaElement {
    type RequestLayoutState = ();
    type PrepaintState = Vec<Paragraph>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let text = self.input.read(cx).content.clone();
        let font = window.text_style().font();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.min_size.height = relative(1.).into();
        style.flex_shrink = 0.;
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(400.),
            });
            let lines = shape(&text, font.clone(), white(), width, window);
            size(width, height(&lines))
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Paragraph> {
        let style = window.text_style();
        let input = self.input.read(cx);
        let (text, color) = if input.content.is_empty() {
            (input.placeholder.clone(), hsla(0., 0., 1., 0.35))
        } else {
            (input.content.clone(), style.color)
        };
        let paragraphs = shape(&text, style.font(), color, bounds.size.width, window);

        // Keep the cursor in sight after typing or moving.
        if input.follow_cursor {
            let scroll = input.scroll.clone();
            let view = scroll.bounds();
            let top = bounds.top() + position(&paragraphs, input.cursor_offset()).y;
            let move_by = if top < view.top() {
                view.top() - top
            } else if top + LINE_HEIGHT > view.bottom() {
                view.bottom() - top - LINE_HEIGHT
            } else {
                px(0.)
            };
            if move_by != px(0.) && view.size.height > LINE_HEIGHT {
                let offset = scroll.offset();
                scroll.set_offset(point(offset.x, offset.y + move_by));
                window.request_animation_frame();
            }
            self.input
                .update(cx, |input, _| input.follow_cursor = false);
        }
        paragraphs
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        paragraphs: &mut Vec<Paragraph>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.input.read(cx);
        let focus: FocusHandle = input.focus_handle.clone();
        let (selected, cursor) = (input.selected_range.clone(), input.cursor_offset());
        let empty = input.content.is_empty();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        if !selected.is_empty() && !empty {
            let from = position(paragraphs, selected.start);
            let to = position(paragraphs, selected.end);
            let mut y = from.y;
            while y <= to.y {
                let left = if y == from.y { from.x } else { px(0.) };
                let right = if y == to.y { to.x } else { bounds.size.width };
                window.paint_quad(fill(
                    Bounds::from_corners(
                        bounds.origin + point(left, y),
                        bounds.origin + point(right, y + LINE_HEIGHT),
                    ),
                    rgba(0x7c5cff55),
                ));
                y += LINE_HEIGHT;
            }
        }
        for p in paragraphs.iter() {
            let _ = p.line.paint(
                bounds.origin + point(px(0.), p.top),
                LINE_HEIGHT,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if focus.is_focused(window) && selected.is_empty() {
            let at = if empty {
                point(px(0.), px(0.))
            } else {
                position(paragraphs, cursor)
            };
            window.paint_quad(fill(
                Bounds::new(bounds.origin + at, size(px(2.), LINE_HEIGHT)),
                rgb(theme::ACCENT),
            ));
        }
        let paragraphs = if empty {
            Vec::new()
        } else {
            std::mem::take(paragraphs)
        };
        self.input.update(cx, |input, _| {
            input.area = Some(AreaLayout { paragraphs, bounds });
        });
    }
}
