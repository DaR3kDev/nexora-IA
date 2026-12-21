//! Subtitles drawn on the clips, from the transcript Whisper already made.
//!
//! Each clip gets a small ASS file that FFmpeg (libass) renders in the same pass as the
//! cut. Long sentences are split into short lines; the time of each one is its share of
//! the sentence's characters.

use crate::ai::whisper::Segment;
use crate::video::editor::Layout;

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
}

impl Cue {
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

/// Splits a sentence into short lines, each with its share of the time.
fn split(segment: &Segment, max_chars: usize) -> Vec<Cue> {
    let words: Vec<&str> = segment.text.split_whitespace().collect();
    let size = |w: &str| w.chars().count() + 1;
    let total: usize = words.iter().map(|w| size(w)).sum();
    let length = segment.end - segment.start;
    if total == 0 || length <= 0.0 {
        return Vec::new();
    }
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
    let mut seen = 0;
    let time = |chars: usize| segment.start + length * chars as f64 / total as f64;
    lines
        .into_iter()
        .map(|line| {
            let from = seen;
            seen += line.iter().map(|w| size(w)).sum::<usize>();
            Cue {
                start: time(from),
                end: if seen == total {
                    segment.end
                } else {
                    time(seen)
                },
                text: line.join(" "),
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
) -> Option<String> {
    let mut cues = cues(segments, style);
    cues.retain(|c| c.is_inside(start, end));
    (!cues.is_empty()).then(|| render(&cues, clip_start, style))
}

/// The ASS file for these lines; `clip_start` is the video time of the first frame.
pub fn render(cues: &[Cue], clip_start: f64, style: Style) -> String {
    let Style {
        width,
        height,
        font_size,
        margin,
        alignment,
        ..
    } = style;
    let side = width / 14;
    let outline = (font_size as f64 / 18.0).max(1.0);
    let mut out = format!(
        "[Script Info]\n\
         ScriptType: v4.00+\n\
         PlayResX: {width}\n\
         PlayResY: {height}\n\
         WrapStyle: 0\n\
         ScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,Arial,{font_size},&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,{outline:.1},1,{alignment},{side},{side},{margin},1\n\n\
         [Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );
    for cue in cues.iter().filter(|c| c.end > clip_start) {
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            timestamp(cue.start - clip_start),
            timestamp(cue.end - clip_start),
            escape(&cue.text)
        ));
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
        let text = ass(&segments, (10.0, 12.0), 9.5, style).unwrap();
        assert!(text.contains("PlayResX: 1080\nPlayResY: 1920\n"));
        assert!(
            text.contains("Dialogue: 0,0:00:00.50,0:00:02.50,Default,,0,0,0,,Hola (a) todos.\n")
        );
        assert_eq!(text.matches("Dialogue:").count(), 1);
        assert!(ass(&segments, (100.0, 120.0), 99.5, style).is_none());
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
