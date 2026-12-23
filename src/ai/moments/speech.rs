//! Fitting the AI's work to the speech: windows of text the model can read whole, and
//! cuts that start and end with a sentence.

use super::{Durations, Moment, format_line, round2};
use crate::ai::whisper::Segment;

/// How far a cut may move to reach a better place.
const MAX_SHIFT: f64 = 8.0;
/// Cost, in seconds, of cutting between two segments of the same sentence.
const MID_SENTENCE: f64 = 6.0;
/// A silence this long separates ideas even without punctuation.
const PAUSE: f64 = 0.8;

/// Splits a block into consecutive windows whose text fits in `max_chars`, of similar
/// size, so that no part of the transcript is left unread.
pub fn windows(segments: &[Segment], max_chars: usize) -> Vec<&[Segment]> {
    let size = |s: &Segment| format_line(s).map_or(0, |line| line.len() + 1);
    let total: usize = segments.iter().map(size).sum();
    if total == 0 {
        return Vec::new();
    }
    let target = total.div_ceil(total.div_ceil(max_chars.max(1)));
    let mut out = Vec::new();
    let (mut from, mut used) = (0, 0);
    for (i, segment) in segments.iter().enumerate() {
        let len = size(segment);
        if i > from && (used >= target || used + len > max_chars) {
            out.push(&segments[from..i]);
            (from, used) = (i, 0);
        }
        used += len;
    }
    out.push(&segments[from..]);
    out
}

/// Whether an idea ends between segment `i` and the next one.
fn ends_idea(segments: &[Segment], i: usize) -> bool {
    let text = segments[i]
        .text
        .trim_end_matches(['"', '\'', '»', '”', ')', ' ']);
    text.ends_with(['.', '!', '?', '…'])
        || segments
            .get(i + 1)
            .is_none_or(|next| next.start - segments[i].end >= PAUSE)
}

/// Moves a moment's limits to the nearest sentence limits, keeping its length within the
/// job's maximum. Without speech nearby, the moment is returned unchanged.
pub fn snap(moment: Moment, segments: &[Segment], d: Durations) -> Moment {
    let cost = |time: f64, wanted: f64, clean: bool| {
        (time - wanted).abs() + if clean { 0.0 } else { MID_SENTENCE }
    };
    let start = segments
        .iter()
        .enumerate()
        .filter(|(_, s)| (s.start - moment.start).abs() <= MAX_SHIFT)
        .map(|(i, s)| {
            let clean = i == 0 || ends_idea(segments, i - 1);
            (s.start, cost(s.start, moment.start, clean))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(moment.start, |(time, _)| time);

    // With a short maximum (15 s) the minimum equals it, which would leave no room.
    let shortest = d.min.min(d.max * 0.6);
    let fits = |end: f64| (shortest..=d.max).contains(&(end - start));
    let end = segments
        .iter()
        .enumerate()
        .filter(|(_, s)| (s.end - moment.end).abs() <= MAX_SHIFT && fits(s.end))
        .map(|(i, s)| (s.end, cost(s.end, moment.end, ends_idea(segments, i))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(moment.end, |(time, _)| time);

    if end - start < 1.0 {
        return moment;
    }
    Moment {
        start: round2(start),
        end: round2(end.min(start + d.max)),
        ..moment
    }
}

/// Whether a moment is mostly the game talking: nobody follows a streamer for that.
pub fn is_game(moment: &Moment, segments: &[Segment]) -> bool {
    const SHARE: f64 = 0.4;
    let talk = |game: bool| -> f64 {
        segments
            .iter()
            .filter(|s| s.game == game)
            .map(|s| (s.end.min(moment.end) - s.start.max(moment.start)).max(0.0))
            .sum()
    };
    let game = talk(true);
    game > 0.0 && game >= SHARE * (game + talk(false))
}

/// Letters of what was said right before a stretch.
const BEFORE: usize = 700;

/// The last words before `start`, without times so that they are not picked.
pub fn before(segments: &[Segment], start: f64) -> String {
    let mut parts = Vec::new();
    let mut used = 0;
    for s in segments.iter().rev().filter(|s| s.end <= start && !s.game) {
        // After a long silence it is another scene.
        if used + s.text.len() > BEFORE || start - s.end > 120.0 {
            break;
        }
        used += s.text.len();
        parts.push(s.text.trim());
    }
    parts.reverse();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_came_before_ends_where_the_stretch_begins() {
        let talk: Vec<Segment> = (0..200)
            .map(|i| {
                seg(
                    i as f64 * 3.0,
                    i as f64 * 3.0 + 3.0,
                    &format!("frase número {i}"),
                )
            })
            .collect();
        let text = before(&talk, 300.0);
        assert!(text.ends_with("frase número 99"));
        assert!(text.len() <= BEFORE + 40 && !text.contains("número 100"));
        assert_eq!(before(&talk, 0.0), "");
        assert_eq!(before(&talk[..10], 900.0), "");
    }

    #[test]
    fn a_cutscene_is_not_a_moment() {
        let mut talk: Vec<Segment> = (0..10)
            .map(|i| seg(i as f64 * 3.0, i as f64 * 3.0 + 3.0, "algo"))
            .collect();
        assert!(!is_game(&moment(0.0, 30.0), &talk));
        talk[4..].iter_mut().for_each(|s| s.game = true);
        assert!(is_game(&moment(0.0, 30.0), &talk));
        // A reaction with a line of the game in it is fine.
        assert!(!is_game(&moment(0.0, 15.0), &talk));
        assert_eq!(windows(&talk[4..], 1000).len(), 0);
    }

    const D: Durations = Durations {
        min: 20.0,
        max: 90.0,
        default: 45.0,
    };

    fn seg(start: f64, end: f64, text: &str) -> Segment {
        Segment {
            start,
            end,
            text: text.into(),
            ..Default::default()
        }
    }

    fn moment(start: f64, end: f64) -> Moment {
        Moment {
            start,
            end,
            title: "t".into(),
            score: None,
            notes: Default::default(),
        }
    }

    #[test]
    fn windows_cover_all_the_text() {
        let segments: Vec<Segment> = (0..200)
            .map(|i| {
                seg(
                    i as f64 * 3.0,
                    i as f64 * 3.0 + 3.0,
                    "unas cuantas palabras más",
                )
            })
            .collect();
        let parts = windows(&segments, 3000);
        assert!(parts.len() > 1);
        assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), 200);
        for part in &parts {
            let text = super::super::format_segments(part, 3000);
            assert_eq!(text.lines().count(), part.len());
        }
        // Similar sizes: no tiny leftover at the end.
        assert!(parts.last().unwrap().len() * 2 > parts[0].len());
        assert_eq!(windows(&segments, 1_000_000).len(), 1);
        assert!(windows(&[], 3000).is_empty());
    }

    #[test]
    fn cuts_move_to_whole_sentences() {
        let segments = [
            seg(0.0, 4.0, "Antes de esto."),
            seg(4.0, 8.0, "Esta es la historia"),
            seg(8.0, 20.0, "que te quería contar."),
            seg(20.0, 28.0, "Y así fue como"),
            seg(28.0, 33.0, "terminó todo."),
            seg(33.0, 40.0, "Otra cosa distinta."),
        ];
        // Asked in the middle of two sentences.
        let m = snap(moment(6.5, 30.0), &segments, D);
        assert_eq!((m.start, m.end), (4.0, 33.0));
    }

    #[test]
    fn a_pause_also_separates_ideas() {
        let segments = [
            seg(0.0, 5.0, "sin puntuación"),
            seg(7.0, 30.0, "otra idea"),
            seg(30.1, 34.0, "que sigue"),
        ];
        let m = snap(moment(6.0, 33.0), &segments, D);
        assert_eq!((m.start, m.end), (7.0, 34.0));
    }

    #[test]
    fn the_maximum_length_is_respected() {
        let segments: Vec<Segment> = (0..20)
            .map(|i| seg(i as f64 * 4.0, i as f64 * 4.0 + 4.0, "Una frase."))
            .collect();
        for max in [15.0, 30.0, 60.0] {
            let d = Durations::with_max(max);
            let m = snap(moment(5.0, 5.0 + max), &segments, d);
            assert!(m.end - m.start <= max, "{max}: {m:?}");
            assert!(m.end - m.start >= max * 0.6, "{max}: {m:?}");
        }
    }

    #[test]
    fn without_speech_nearby_nothing_changes() {
        let segments = [seg(0.0, 3.0, "Hola.")];
        assert_eq!(
            snap(moment(100.0, 140.0), &segments, D),
            moment(100.0, 140.0)
        );
    }
}
