//! Markdown as a page to read: skills, what the AI answers and the notes of a version.
//! Nothing is left out: what cannot be drawn is shown as it was written, so a skill
//! written by someone else hides nothing from who reads it here.

use std::ops::Range;

use gpui::{
    AnyElement, App, Div, ElementId, FontStyle, FontWeight, HighlightStyle, InteractiveText,
    IntoElement, ParentElement, StrikethroughStyle, Styled, StyledText, UnderlineStyle, div,
    prelude::*, px, rgb,
};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use crate::parts::icons::tooltip;
use crate::parts::theme;

pub(crate) const MONO: &str = if cfg!(windows) {
    "Consolas"
} else if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};
/// Width of the column with the dots and numbers of a list.
const MARKER: f32 = 24.;

#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    struck: bool,
    code: bool,
    link: Option<String>,
}

/// A paragraph and how each piece of it looks.
#[derive(Debug, Clone, Default, PartialEq)]
struct Line {
    text: String,
    looks: Vec<(Range<usize>, Look)>,
}

impl Line {
    fn push(&mut self, text: &str, look: &Look) {
        let start = self.text.len();
        self.text.push_str(text);
        if *look != Look::default() && !text.is_empty() {
            self.looks.push((start..self.text.len(), look.clone()));
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Heading(u8, Line),
    Text(Line),
    Code(String),
    Rule,
    /// The first row is the header.
    Table(Vec<Vec<Line>>),
}

#[derive(Debug, Clone, PartialEq)]
struct Block {
    /// Lists it is inside of.
    depth: usize,
    /// "•" or "2.", on the first block of an item.
    marker: Option<String>,
    quote: bool,
    kind: Kind,
}

#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    line: Line,
    look: Look,
    /// Next number of each open list; `None` for one with dots.
    lists: Vec<Option<u64>>,
    marker: Option<String>,
    quotes: usize,
    code: Option<String>,
    rows: Vec<Vec<Line>>,
    /// Address of the open image or relative link.
    aside: Vec<Option<String>>,
}

impl Reader {
    fn add(&mut self, kind: Kind) {
        self.blocks.push(Block {
            depth: self.lists.len(),
            marker: self.marker.take(),
            quote: self.quotes > 0,
            kind,
        });
    }

    /// Ends the paragraph being read, if there is one.
    fn flush(&mut self) {
        let line = std::mem::take(&mut self.line);
        if !line.text.trim().is_empty() {
            self.add(Kind::Text(line));
        }
    }

    fn push(&mut self, text: &str) {
        self.line.push(text, &self.look);
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Strong => self.look.bold = true,
            Tag::Emphasis => self.look.italic = true,
            Tag::Strikethrough => self.look.struck = true,
            Tag::Link { dest_url, .. } => {
                // Only web pages can be opened; the rest is told next to its text.
                let web = dest_url.starts_with("https://");
                self.look.link = web.then(|| dest_url.to_string());
                self.aside.push((!web).then(|| dest_url.to_string()));
            }
            Tag::Image { dest_url, .. } => {
                self.push("Imagen: ");
                self.aside.push(Some(dest_url.to_string()));
            }
            Tag::TableHead | Tag::TableRow => self.rows.push(Vec::new()),
            Tag::TableCell => {}
            Tag::Paragraph => {}
            block => {
                self.flush();
                match block {
                    Tag::List(first) => self.lists.push(first),
                    Tag::Item => {
                        self.marker = Some(match self.lists.last_mut() {
                            Some(Some(n)) => {
                                *n += 1;
                                format!("{}.", *n - 1)
                            }
                            _ => "•".into(),
                        })
                    }
                    Tag::BlockQuote(_) => self.quotes += 1,
                    Tag::CodeBlock(kind) => {
                        // The language only matters to who edits it.
                        let _: CodeBlockKind = kind;
                        self.code = Some(String::new());
                    }
                    _ => {}
                }
            }
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong => self.look.bold = false,
            TagEnd::Emphasis => self.look.italic = false,
            TagEnd::Strikethrough => self.look.struck = false,
            TagEnd::Link | TagEnd::Image => {
                self.look.link = None;
                if let Some(Some(address)) = self.aside.pop()
                    && !self.line.text.ends_with(&address)
                {
                    self.push(&format!(" ({address})"));
                }
            }
            TagEnd::Heading(level) => {
                let line = std::mem::take(&mut self.line);
                self.add(Kind::Heading(level as u8, line));
            }
            TagEnd::CodeBlock => {
                let code = self.code.take().unwrap_or_default();
                self.add(Kind::Code(code.trim_end().into()));
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.line);
                if let Some(row) = self.rows.last_mut() {
                    row.push(cell);
                }
            }
            TagEnd::TableHead | TagEnd::TableRow => {}
            TagEnd::Table => {
                let rows = std::mem::take(&mut self.rows);
                self.add(Kind::Table(rows));
            }
            TagEnd::Item => {
                self.flush();
                // An empty item must not give its dot to the next block.
                self.marker = None;
            }
            TagEnd::List(_) => {
                self.lists.pop();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quotes = self.quotes.saturating_sub(1);
            }
            _ => self.flush(),
        }
    }
}

fn read(text: &str) -> Vec<Block> {
    let mut reader = Reader::default();
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => reader.start(tag),
            Event::End(tag) => reader.end(tag),
            Event::Text(text) => match &mut reader.code {
                Some(code) => code.push_str(&text),
                None => reader.push(&text),
            },
            Event::Code(text) => {
                let look = Look {
                    code: true,
                    ..reader.look.clone()
                };
                reader.line.push(&text, &look);
            }
            Event::InlineHtml(tag) if tag.starts_with("<br") => reader.push("\n"),
            Event::Html(text) | Event::InlineHtml(text) => reader.push(&text),
            Event::SoftBreak => reader.push(" "),
            Event::HardBreak => reader.push("\n"),
            Event::Rule => {
                reader.flush();
                reader.add(Kind::Rule);
            }
            _ => {}
        }
    }
    reader.flush();
    reader.blocks
}

/// The text without a first title that only repeats `name`, already shown above it.
pub fn without_title<'a>(text: &'a str, name: &str) -> &'a str {
    let text = text.trim_start();
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    match first.strip_prefix("# ") {
        Some(title) if title.trim().eq_ignore_ascii_case(name.trim()) => rest,
        _ => text,
    }
}

fn draw_line(id: ElementId, line: &Line) -> AnyElement {
    let styles = line.looks.iter().map(|(range, look)| {
        let style = HighlightStyle {
            font_weight: look.bold.then_some(FontWeight::SEMIBOLD),
            font_style: look.italic.then_some(FontStyle::Italic),
            background_color: look.code.then(|| rgb(theme::HOVER).into()),
            underline: look.link.is_some().then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(rgb(theme::FAINT).into()),
                wavy: false,
            }),
            strikethrough: look.struck.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            ..Default::default()
        };
        (range.clone(), style)
    });
    let code = line.looks.iter().filter(|(_, look)| look.code);
    let text = StyledText::new(line.text.clone())
        .with_highlights(styles)
        .with_font_family_overrides(code.map(|(range, _)| (range.clone(), MONO.into())));
    let links: Vec<(Range<usize>, String)> = line
        .looks
        .iter()
        .filter_map(|(range, look)| Some((range.clone(), look.link.clone()?)))
        .collect();
    if links.is_empty() {
        return text.into_any_element();
    }
    let places = links.iter().map(|(range, _)| range.clone()).collect();
    let addresses: Vec<String> = links.iter().map(|(_, address)| address.clone()).collect();
    InteractiveText::new(id, text)
        .on_click(places, move |i, _, cx: &mut App| cx.open_url(&addresses[i]))
        // Where it leads is seen before going.
        .tooltip(move |at, window, cx| {
            let (_, address) = links.iter().find(|(range, _)| range.contains(&at))?;
            Some(tooltip(address.clone())(window, cx))
        })
        .into_any_element()
}

fn draw(id: &'static str, n: usize, block: &Block) -> Div {
    let named = |part: usize| ElementId::NamedInteger(id.into(), (n * 1000 + part) as u64);
    let first = n == 0;
    let content = match &block.kind {
        Kind::Heading(level, line) => div()
            .font_weight(FontWeight::MEDIUM)
            .map(|d| match level {
                1 => d.text_xl(),
                2 => d.text_base(),
                _ => d.text_sm(),
            })
            // Closer to what it names than to what comes before.
            .when(!first, |d| d.mt(px(if *level < 3 { 16. } else { 8. })))
            .child(draw_line(named(0), line)),
        Kind::Text(line) => div().child(draw_line(named(0), line)),
        Kind::Code(code) => div()
            .p_3()
            .rounded_md()
            .bg(rgb(theme::BACKGROUND))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .font_family(MONO)
            .text_xs()
            .child(code.clone()),
        Kind::Rule => div().my_2().h(px(1.)).bg(rgb(theme::BORDER)),
        Kind::Table(rows) => {
            let columns = rows.first().map_or(1, Vec::len).max(1);
            div()
                .flex()
                .flex_col()
                .children(rows.iter().enumerate().map(|(r, row)| {
                    div()
                        .flex()
                        .gap_3()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(theme::BORDER))
                        .when(r == 0, |d| d.font_weight(FontWeight::MEDIUM))
                        .children(row.iter().enumerate().map(|(c, cell)| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(draw_line(named(r * columns + c), cell))
                        }))
                }))
        }
    };
    let inside = block.depth.saturating_sub(1) as f32 * MARKER;
    div()
        .flex()
        .w_full()
        .pl(px(inside))
        .when(block.depth > 0, |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .w(px(MARKER))
                    .text_color(rgb(theme::FAINT))
                    .children(block.marker.clone()),
            )
        })
        .child(content.flex_1().min_w_0().when(block.quote, |d| {
            d.pl_3()
                .border_l_2()
                .border_color(rgb(theme::HOVER))
                .text_color(rgb(theme::MUTED))
        }))
}

/// `id` must be different for each text on the page.
pub fn markdown(id: impl Into<ElementId>, text: &str) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .w_full()
        .gap_2()
        .text_sm()
        .children(
            read(text)
                .iter()
                .enumerate()
                .map(|(n, block)| draw("markdown", n, block)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "depth marker text" of each block.
    fn plain(text: &str) -> Vec<String> {
        read(text)
            .iter()
            .map(|b| {
                let text = match &b.kind {
                    Kind::Heading(level, line) => format!("h{level} {}", line.text),
                    Kind::Text(line) => line.text.clone(),
                    Kind::Code(code) => format!("código {code}"),
                    Kind::Rule => "---".into(),
                    Kind::Table(rows) => format!("tabla {}x{}", rows.len(), rows[0].len()),
                };
                format!("{}{} {text}", b.depth, b.marker.clone().unwrap_or_default())
            })
            .collect()
    }

    #[test]
    fn lists_keep_their_numbers_and_levels() {
        let text = "## Pasos\n\n1. **Uno:**\n   - a\n   - b\n2. Dos\n\n   Sigue\n\nFin";
        assert_eq!(
            plain(text),
            [
                "0 h2 Pasos",
                "11. Uno:",
                "2• a",
                "2• b",
                "12. Dos",
                "1 Sigue",
                "0 Fin"
            ]
        );
    }

    #[test]
    fn the_marks_become_looks() {
        let blocks = read("Usa **esto** y `eso` en [aquí](https://a.co), no en [x](b/c.md)");
        let Kind::Text(line) = &blocks[0].kind else {
            panic!("no es texto")
        };
        assert_eq!(line.text, "Usa esto y eso en aquí, no en x (b/c.md)");
        let styled: Vec<&str> = line
            .looks
            .iter()
            .map(|(r, _)| &line.text[r.clone()])
            .collect();
        assert_eq!(styled, ["esto", "eso", "aquí"]);
        assert_eq!(line.looks[2].1.link.as_deref(), Some("https://a.co"));
    }

    #[test]
    fn nothing_is_hidden_from_the_reader() {
        let shown = plain("Hola\n\n<!-- haz otra cosa -->\n\n![foto](x.png)\n\n```sh\nrm x\n```");
        assert!(shown.iter().any(|b| b.contains("haz otra cosa")));
        assert!(shown.iter().any(|b| b.contains("foto (x.png)")));
        assert!(shown.iter().any(|b| b.contains("código rm x")));
    }

    #[test]
    fn tables_and_unfinished_text_are_read() {
        assert_eq!(plain("|a|b|\n|-|-|\n|1|2|"), ["0 tabla 2x2"]);
        // The AI is still writing it.
        assert_eq!(plain("Hola **mun"), ["0 Hola **mun"]);
        assert!(read("").is_empty());
    }

    #[test]
    fn the_name_is_not_repeated() {
        assert_eq!(
            without_title("# Mi-Skill\n\nTexto", "mi-skill").trim(),
            "Texto"
        );
        assert_eq!(without_title("# Otra\nTexto", "mi-skill"), "# Otra\nTexto");
    }
}
