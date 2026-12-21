//! Phase 2: the AI picks the best moments of each block of text. Whisper is gone by now.

use std::sync::atomic::AtomicBool;

use anyhow::Result;

use super::{Emitter, MAX_CLIPS_PER_BLOCK, MIN_CLIPS_PER_BLOCK};
use crate::ai::moments::{self, Durations, Moment, round2};
use crate::ai::whisper::Segment;
use crate::ai::{self, Backend, FindRequest};
use crate::infra::process::check;
use crate::system::profile::Profile;

pub struct Analysis<'a> {
    pub backend: &'a Backend<'a>,
    pub llm: &'a str,
    pub profile: &'a Profile,
    pub durations: Durations,
    /// Active skills and niche, as text for the question.
    pub guide: Option<&'a str>,
}

/// One question for the AI: a stretch of transcript that fits in its context.
struct Window<'a> {
    segments: &'a [Segment],
    start: f64,
    end: f64,
    max_clips: usize,
}

/// Every block of a video, split where its text does not fit in one question. The clips
/// of a block are shared among its windows, so more questions do not mean more clips.
fn plan(segments: &[Segment], block: f64, max_chars: usize) -> Vec<Window<'_>> {
    let id = |s: &Segment| (s.start / block) as usize;
    let mut out = Vec::new();
    for chunk in segments.chunk_by(|a, b| id(a) == id(b)) {
        let parts = moments::windows(chunk, max_chars);
        let max_clips = MAX_CLIPS_PER_BLOCK
            .div_ceil(parts.len().max(1))
            .max(MIN_CLIPS_PER_BLOCK);
        out.extend(parts.into_iter().map(|part| Window {
            segments: part,
            start: part[0].start,
            end: part.iter().map(|s| s.end).fold(part[0].end, f64::max),
            max_clips,
        }));
    }
    out
}

/// The moments of every video, in the order of `transcripts`.
pub fn run(
    a: &Analysis,
    transcripts: &[Vec<Segment>],
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Vec<Moment>>> {
    out.log(format!(
        "=== FASE 2/3: Buscando los mejores momentos con IA ({}) ===",
        a.llm
    ));
    let max_chars = a.backend.prompt_chars(a.profile);
    let plans: Vec<Vec<Window>> = transcripts
        .iter()
        .map(|segments| plan(segments, a.profile.block_secs, max_chars))
        .collect();
    let total: usize = plans.iter().map(Vec::len).sum();
    let log = |text: String| out.log(text);
    let mut all_moments = Vec::new();
    let mut analysed = 0;
    for (index, (segments, windows)) in transcripts.iter().zip(&plans).enumerate() {
        let mut moments = Vec::new();
        for (n, window) in windows.iter().enumerate() {
            check(cancel)?;
            out.progress(
                1,
                analysed,
                total,
                format!(
                    "IA: video {}/{} · parte {}/{}",
                    index + 1,
                    transcripts.len(),
                    n + 1,
                    windows.len()
                ),
            );
            let request = FindRequest {
                segments: window.segments,
                min_clips: MIN_CLIPS_PER_BLOCK,
                max_clips: window.max_clips,
                durations: a.durations,
                model: a.llm,
                profile: a.profile,
                guide: a.guide,
            };
            let found = ai::find_moments(a.backend, &request, &log, cancel)?;
            add_unique(
                &mut moments,
                found,
                (window.start, window.end),
                segments,
                a.durations,
            );
            analysed += 1;
        }
        moments.sort_by(|a, b| a.start.total_cmp(&b.start));
        out.log(format!(
            "   {} momento(s) en el video {}",
            moments.len(),
            index + 1
        ));
        all_moments.push(moments);
    }
    Ok(all_moments)
}

/// Keeps a moment inside its window, moves its cuts to whole sentences and drops the ones
/// that mostly repeat another.
fn add_unique(
    dest: &mut Vec<Moment>,
    found: Vec<Moment>,
    (window_start, window_end): (f64, f64),
    segments: &[Segment],
    durations: Durations,
) {
    for m in found {
        if m.end <= m.start {
            continue;
        }
        let start = m.start.min(window_end).max(window_start);
        let end = m.end.min(window_end).max(start);
        if end - start < 1.0 {
            continue;
        }
        let title = if m.title.trim().is_empty() {
            "Clip destacado".to_string()
        } else {
            m.title.trim().to_string()
        };
        let moment = Moment {
            start: round2(start),
            end: round2(end),
            title,
            notes: m.notes,
        };
        let moment = moments::snap(moment, segments, durations);
        let repeated = dest.iter().any(|d| {
            let overlap = moment.end.min(d.end) - moment.start.max(d.start);
            overlap >= 0.7 * (moment.end - moment.start).min(d.end - d.start)
        });
        if !repeated {
            dest.push(moment);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(start: f64, end: f64, title: &str) -> Moment {
        Moment {
            start,
            end,
            title: title.into(),
            notes: Default::default(),
        }
    }

    #[test]
    fn unique_moments_are_clamped_to_block() {
        let mut dest = Vec::new();
        add_unique(
            &mut dest,
            vec![
                m(590.0, 640.0, "A"),
                m(590.0, 640.0, "a"),
                m(700.0, 699.0, "mal"),
            ],
            (600.0, 1200.0),
            &[],
            Durations::with_max(90.0),
        );
        assert_eq!(dest, vec![m(600.0, 640.0, "A")]);
    }

    #[test]
    fn dense_speech_is_read_whole_without_more_clips() {
        // 20 minutes of continuous speech: about 13 000 characters per block.
        let segments: Vec<Segment> = (0..400)
            .map(|i| Segment {
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 3.0,
                text: "una frase normal con bastantes palabras seguidas".into(),
            })
            .collect();
        let windows = plan(&segments, 600.0, 7000);
        let read: usize = windows.iter().map(|w| w.segments.len()).sum();
        assert_eq!(read, segments.len());
        assert_eq!(windows.len(), 4);
        assert_eq!(windows.iter().map(|w| w.max_clips).sum::<usize>(), 4);
        // A model with a large context gets each block in one question.
        assert_eq!(plan(&segments, 600.0, 40_000).len(), 2);
    }
}
