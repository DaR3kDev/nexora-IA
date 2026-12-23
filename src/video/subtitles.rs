//! Subtitles drawn on the clips, from the transcript Whisper already made.
//!
//! Each clip gets a small ASS file that FFmpeg (libass) renders in the same pass as the
//! cut. Long sentences are split into short lines. When Whisper did not say when each word
//! is spoken, its time is its share of the sentence's characters.

pub mod look;

use nexora_ui::{Follow, TextBorder, TextLook};

use crate::ai::whisper::Segment;
use crate::video::clip::editor::Layout;

/// Size and position of the text for a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub width: u32,
    pub height: u32,
    font_size: u32,
    /// Distance from the bottom edge.
    margin: u32,
    /// Characters shown at once.
    max_chars: usize,
    /// ASS alignment: 2 bottom, 5 middle, 8 top.
    alignment: u8,
}

impl Style {
    /// `size`: 0 small, 1 normal, 2 large. `position`: 0 usual place, 1 middle, 2 top.
    pub fn adjusted(mut self, size: usize, position: usize) -> Self {
        let factor = [0.75, 1.0, 1.35][size.min(2)];
        self.font_size = (self.font_size as f64 * factor).round().max(1.0) as u32;
        match position {
            1 => self.alignment = 5,
            2 => {
                self.alignment = 8;
                self.margin = self.height / 10;
            }
            _ => {}
        }
        self
    }

    /// Text that follows the voice is larger and has fewer words at once.
    pub fn following(mut self, follow: Follow) -> Self {
        if follow != Follow::Still {
            self.max_chars = if self.height > self.width { 20 } else { 28 };
            let factor = if follow == Follow::Single { 1.7 } else { 1.12 };
            self.font_size = (self.font_size as f64 * factor).round() as u32;
        }
        self
    }

    /// `source` is the size of the original video, used when the layout keeps it.
    pub fn new(layout: Layout, source: (u32, u32)) -> Self {
        let (width, height) = match layout {
            Layout::Original => source,
            Layout::Landscape => (1920, 1080),
            Layout::Vertical | Layout::Split { .. } => (1080, 1920),
        };
        let part = |size: u32, share: f64| (size as f64 * share).round().max(1.0) as u32;
        if height > width {
            Self {
                width,
                height,
                font_size: part(width, 0.08),
                margin: if matches!(layout, Layout::Split { .. }) {
                    // On the seam, so neither the camera nor the game is covered.
                    part(height, 0.465)
                } else {
                    // Above the buttons and text of TikTok, Reels and Shorts.
                    part(height, 0.22)
                },
                max_chars: 32,
                alignment: 2,
            }
        } else {
            Self {
                width,
                height,
                font_size: part(height, 0.065),
                margin: part(height, 0.07),
                max_chars: 42,
                alignment: 2,
            }
        }
    }
}

/// One line of text on screen, in video time.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// When each word begins; not used if the words are others.
    pub words: Vec<f64>,
}

impl Cue {
    /// The words with the time from which each one is said.
    fn spoken(&self) -> Vec<(f64, &str)> {
        let words: Vec<&str> = self.text.split_whitespace().collect();
        let starts = if self.words.len() == words.len() {
            self.words.clone()
        } else {
            shares(&words, self.start, self.end)
        };
        starts.into_iter().zip(words).collect()
    }

    /// Whether most of it falls inside the clip: the margin around a clip may touch a
    /// neighbouring sentence, which must not flash on screen.
    pub fn is_inside(&self, start: f64, end: f64) -> bool {
        (start..end).contains(&((self.start + self.end) / 2.0))
    }
}

/// Groups the words by punctuation, so that a line does not end in the middle of a
/// phrase: "me olió la mochila, | me robó", not "me olió la mochila, me | robó".
fn phrases<'a>(words: &[&'a str], max_chars: usize) -> Vec<Vec<&'a str>> {
    let mut out: Vec<Vec<&str>> = vec![Vec::new()];
    let mut used = 0;
    for word in words {
        let current = out.last_mut().expect("never empty");
        current.push(word);
        used += word.chars().count() + 1;
        if word.ends_with([',', ';', ':', '.', '!', '?', '…']) && used * 2 >= max_chars {
            out.push(Vec::new());
            used = 0;
        }
    }
    out.retain(|p| !p.is_empty());
    out
}

fn size(word: &str) -> usize {
    word.chars().count() + 1
}

/// When each word begins if all the letters take the same.
fn shares(words: &[&str], start: f64, end: f64) -> Vec<f64> {
    let total: usize = words.iter().map(|w| size(w)).sum();
    let mut seen = 0;
    words
        .iter()
        .map(|w| {
            let at = start + (end - start) * seen as f64 / total as f64;
            seen += size(w);
            at
        })
        .collect()
}

/// Seconds a line stays after its last word began, if nobody speaks.
const LINGER: f64 = 1.5;

/// Splits a sentence into short lines, each with its time.
fn split(segment: &Segment, max_chars: usize) -> Vec<Cue> {
    let words: Vec<&str> = segment.text.split_whitespace().collect();
    if words.is_empty() || segment.end <= segment.start {
        return Vec::new();
    }
    let known = segment.words.len() == words.len();
    let starts = if known {
        segment.words.clone()
    } else {
        shares(&words, segment.start, segment.end)
    };
    let mut lines: Vec<Vec<&str>> = Vec::new();
    for phrase in phrases(&words, max_chars) {
        // Lines of similar length: no single word left alone.
        let chars: usize = phrase.iter().map(|w| size(w)).sum();
        let target = chars.div_ceil(chars.div_ceil(max_chars + 1));
        let mut used = usize::MAX;
        for word in phrase {
            let len = size(word);
            if used >= target || used + len > max_chars + 1 {
                lines.push(Vec::new());
                used = 0;
            }
            if let Some(line) = lines.last_mut() {
                line.push(word);
            }
            used += len;
        }
    }
    let mut first = 0;
    lines
        .into_iter()
        .map(|line| {
            let said = &starts[first..first + line.len()];
            first += line.len();
            let last = said[said.len() - 1];
            let next = starts.get(first).copied();
            let end = match next {
                Some(next) if known => next.min(last + LINGER),
                Some(next) => next,
                None if known => segment.end.clamp(last + 0.3, last + LINGER),
                None => segment.end,
            };
            Cue {
                start: said[0],
                end,
                text: line.join(" "),
                words: said.to_vec(),
            }
        })
        .collect()
}

/// "h:mm:ss.cc"
fn timestamp(seconds: f64) -> String {
    let cs = (seconds.max(0.0) * 100.0).round() as u64;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        cs / 6000 % 60,
        cs / 100 % 60,
        cs % 100
    )
}

/// `{}` and `\` are commands in ASS.
fn escape(text: &str) -> String {
    text.replace('\\', "/").replace('{', "(").replace('}', ")")
}

/// The lines of text for a transcript in this style.
pub fn cues(segments: &[Segment], style: Style) -> Vec<Cue> {
    segments
        .iter()
        .flat_map(|s| split(s, style.max_chars))
        .collect()
}

/// The ASS file of a clip, or `None` if nobody speaks in it. `(start, end)` is the moment
/// in the video; `clip_start` is the video time of the clip's first frame.
pub fn ass(
    segments: &[Segment],
    (start, end): (f64, f64),
    clip_start: f64,
    style: Style,
    look: &TextLook,
) -> Option<String> {
    let style = style.following(look.follow);
    let mut cues = cues(segments, style);
    cues.retain(|c| c.is_inside(start, end));
    (!cues.is_empty()).then(|| render(&cues, clip_start, style, look))
}

/// ASS writes colours backwards: blue, green, red.
fn color(rgb: u32) -> String {
    format!(
        "{:02X}{:02X}{:02X}",
        rgb & 0xFF,
        rgb >> 8 & 0xFF,
        rgb >> 16 & 0xFF
    )
}

/// From 0 (black) to 1 (white), as the eye sees it.
fn light(rgb: u32) -> f64 {
    let part = |shift: u32| (rgb >> shift & 0xFF) as f64 / 255.0;
    0.3 * part(16) + 0.59 * part(8) + 0.11 * part(0)
}

/// `rgb` if it can be read on `back`, or else black or white.
fn readable(rgb: u32, back: u32) -> u32 {
    if (light(rgb) - light(back)).abs() > 0.35 {
        rgb
    } else if light(back) > 0.5 {
        0x000000
    } else {
        0xFFFFFF
    }
}

/// The events of one line: `(start, end, text with its marks)`.
fn events(cue: &Cue, clip_start: f64, style: Style, look: &TextLook) -> Vec<(f64, f64, String)> {
    let written = |text: &str| {
        let text = escape(text);
        if look.uppercase {
            text.to_uppercase()
        } else {
            text
        }
    };
    let words = cue.spoken();
    if look.follow == Follow::Still || words.is_empty() {
        return vec![(cue.start, cue.end, written(&cue.text))];
    }
    let accent = format!("{{\\1c&H{}&}}", color(look.accent));
    let normal = format!("{{\\1c&H{}&}}", color(look.color));
    (0..words.len())
        .map(|now| {
            let start = if now == 0 { cue.start } else { words[now].0 };
            let end = words.get(now + 1).map_or(cue.end, |next| next.0);
            let text = if look.follow == Follow::Single {
                single(words[now].1, start >= clip_start, style, look, &written)
            } else {
                let marked = words.iter().enumerate().map(|(i, (_, word))| {
                    let word = written(word);
                    match look.follow {
                        Follow::Box if i == now => format!("{{\\rDicha}}{word}{{\\r}}"),
                        Follow::Color if i == now => format!("{accent}{word}{normal}"),
                        Follow::Fill if i <= now => format!("{accent}{word}{normal}"),
                        _ => word,
                    }
                });
                marked.collect::<Vec<_>>().join(" ")
            };
            (start, end, text)
        })
        .collect()
}

/// A word alone: it grows as it appears and long ones, which usually matter, stand out.
fn single(
    word: &str,
    appears: bool,
    style: Style,
    look: &TextLook,
    written: &dyn Fn(&str) -> String,
) -> String {
    let letters = word.chars().filter(|c| c.is_alphanumeric()).count();
    // It cannot be split in two lines: one that does not fit is made smaller.
    let fits = style.width as f64 * 0.86 / (style.font_size as f64 * 0.62);
    let scale = (100.0 * fits / word.chars().count() as f64).min(100.0);
    let mut marks = String::new();
    if letters >= 7 || word.ends_with('!') {
        marks.push_str(&format!("\\1c&H{}&", color(look.accent)));
    }
    if appears {
        marks.push_str(&format!(
            "\\fscx{small:.0}\\fscy{small:.0}\\t(0,90,\\fscx{scale:.0}\\fscy{scale:.0})",
            small = scale * 0.8
        ));
    } else {
        marks.push_str(&format!("\\fscx{scale:.0}\\fscy{scale:.0}"));
    }
    format!("{{{marks}}}{}", written(word))
}

/// The ASS file for these lines; `clip_start` is the video time of the first frame.
pub fn render(cues: &[Cue], clip_start: f64, style: Style, look: &TextLook) -> String {
    let Style {
        width,
        height,
        font_size,
        margin,
        alignment,
        ..
    } = style;
    let side = width / 14;
    let part = |share: f64| (font_size as f64 / share).max(1.0);
    // 1 is a border and 4 a strip behind the whole line, which uses the shadow's colour.
    let (kind, outline, shadow) = match look.border {
        TextBorder::None => (1, 0.0, 0.0),
        TextBorder::Thin => (1, part(18.0), 1.0),
        TextBorder::Thick => (1, part(9.0), part(28.0)),
        TextBorder::Strip => (4, 0.0, part(6.0)),
    };
    let font = look.font.replace([',', '\n', '\r'], " ");
    let letters = |name: &str, text: u32, border: u32, kind: u8, outline: f64, shadow: f64| {
        format!(
            "Style: {name},{font},{font_size},&H00{text},&H00{text},&H00{border},&H60000000,-1,0,0,0,100,100,0,0,{kind},{outline:.1},{shadow:.1},{alignment},{side},{side},{margin},1\n",
            text = color(text),
            border = color(border),
        )
    };
    let edge = if light(look.color) < 0.3 { 0xFFFFFF } else { 0 };
    let normal = letters("Default", look.color, edge, kind, outline, shadow);
    let said = letters(
        "Dicha",
        readable(look.color, look.accent),
        look.accent,
        3,
        part(8.0),
        0.0,
    );
    let mut out = format!(
        "[Script Info]\n\
         ScriptType: v4.00+\n\
         PlayResX: {width}\n\
         PlayResY: {height}\n\
         WrapStyle: 0\n\
         ScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         {normal}{said}\n\
         [Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );
    for cue in cues {
        for (start, end, text) in events(cue, clip_start, style, look) {
            if end > clip_start && end > start {
                out.push_str(&format!(
                    "Dialogue: 0,{},{},Default,,0,0,0,,{text}\n",
                    timestamp(start - clip_start),
                    timestamp(end - clip_start),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start: f64, end: f64, text: &str) -> Segment {
        Segment {
            start,
            end,
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn long_sentences_become_short_lines_without_losing_words() {
        let text = "El oso se acercó, me olió la mochila, me robó el bocadillo y se fue corriendo.";
        let cues = split(&seg(10.0, 14.0, text), 32);
        let lines: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            lines,
            [
                "El oso se acercó,",
                "me olió la mochila,",
                "me robó el bocadillo",
                "y se fue corriendo."
            ]
        );
        assert!(
            cues.iter().all(|c| c.text.chars().count() <= 32),
            "{cues:?}"
        );
        let joined: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined.join(" "), text);
        assert_eq!((cues[0].start, cues[3].end), (10.0, 14.0));
        assert!(cues.windows(2).all(|w| w[0].end == w[1].start));
    }

    #[test]
    fn times_are_relative_to_the_clip_and_neighbours_are_left_out() {
        let segments = [
            seg(8.0, 9.9, "Frase anterior."),
            seg(10.0, 12.0, "Hola {a} todos."),
            seg(12.1, 14.0, "Frase siguiente."),
        ];
        let style = Style::new(Layout::Vertical, (1280, 720));
        let text = ass(&segments, (10.0, 12.0), 9.5, style, &TextLook::plain()).unwrap();
        assert!(text.contains("PlayResX: 1080\nPlayResY: 1920\n"));
        assert!(
            text.contains("Dialogue: 0,0:00:00.50,0:00:02.50,Default,,0,0,0,,Hola (a) todos.\n")
        );
        assert_eq!(text.matches("Dialogue:").count(), 1);
        assert!(ass(&segments, (100.0, 120.0), 99.5, style, &TextLook::plain()).is_none());
    }

    #[test]
    fn each_word_lights_up_when_it_is_said() {
        let mut said = seg(6.0, 12.4, "No tengo {radio}");
        said.words = vec![10.5, 10.9, 11.2];
        let style = Style::new(Layout::Vertical, (1280, 720));
        let look = |follow| TextLook {
            follow,
            accent: 0xFF8000,
            uppercase: true,
            ..TextLook::plain()
        };
        let draw = |follow| {
            ass(
                std::slice::from_ref(&said),
                (5.0, 15.0),
                5.0,
                style,
                &look(follow),
            )
            .unwrap()
        };
        let text = draw(Follow::Color);
        // Not from 6.0, when Whisper opened the sentence in silence.
        assert!(text.contains(
            "Dialogue: 0,0:00:05.50,0:00:05.90,Default,,0,0,0,,{\\1c&H0080FF&}NO{\\1c&HFFFFFF&} TENGO (RADIO)\n"
        ));
        assert_eq!(text.matches("Dialogue:").count(), 3);
        assert!(draw(Follow::Box).contains("NO {\\rDicha}TENGO{\\r} (RADIO)\n"));
        assert!(draw(Follow::Single).contains("}TENGO\n"));
        // Corrected by hand with another number of words: the time is shared out.
        let mut cue = split(&said, 32).remove(0);
        cue.text = "No tengo".into();
        assert_eq!(cue.spoken().len(), 2);
        assert!(cue.spoken()[1].0 > cue.start);
    }

    #[test]
    fn the_text_can_always_be_read() {
        assert_eq!(readable(0xFFFFFF, 0xFFE100), 0x000000);
        assert_eq!(readable(0xFFFFFF, 0x7C3AED), 0xFFFFFF);
        assert_eq!(readable(0x111111, 0x000080), 0xFFFFFF);
    }

    #[test]
    fn the_original_layout_uses_the_size_of_the_video() {
        let style = Style::new(Layout::Original, (1280, 720));
        assert_eq!((style.width, style.height), (1280, 720));
        let tall = Style::new(Layout::Original, (720, 1280));
        assert!(tall.max_chars < style.max_chars);
        assert_eq!(timestamp(3725.5), "1:02:05.50");
    }
}
