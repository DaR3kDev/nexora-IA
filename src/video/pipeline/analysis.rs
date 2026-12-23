//! Phase 2: the AI picks the best moments of each block of text. Whisper is gone by now.

use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nexora_ui::Spotted;

use super::{Emitter, Event, MAX_CLIPS_PER_BLOCK, MIN_CLIPS_PER_BLOCK};
use crate::ai::llm::answers;
use crate::ai::moments::rating::{self, Keep};
use crate::ai::moments::{self, Durations, Moment, round2, speech};
use crate::ai::whisper::Segment;
use crate::ai::{self, Backend, FindRequest};
use crate::infra::home;
use crate::infra::process::check;
use crate::system::profile::Profile;
use crate::video::audio::loudness::Track;

pub struct Analysis<'a> {
    pub backend: &'a Backend<'a>,
    pub llm: &'a str,
    pub profile: &'a Profile,
    pub durations: Durations,
    /// Active skills and niche, as text for the question.
    pub guide: Option<&'a str>,
    /// The same without what the user thought of other clips, which is asked apart.
    pub asked: Option<&'a str>,
    /// Clips that were useful to the user, and clips that were not.
    pub taste: Option<(String, String)>,
    pub niche: &'a str,
    pub keep: Keep,
    /// Loudness of each video.
    pub tracks: &'a [Option<Track>],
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

/// Moments of one video.
pub struct Found {
    /// The ones worth a clip.
    pub kept: Vec<Moment>,
    pub rest: Vec<Moment>,
}

/// The moments of every video, in the order of `transcripts`.
pub fn run(
    a: &Analysis,
    transcripts: &[Vec<Segment>],
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Found>> {
    out.step(format!("Elegir los momentos · {}", a.llm));
    let max_chars = a.backend.prompt_chars(a.profile);
    let plans: Vec<Vec<Window>> = transcripts
        .iter()
        .map(|segments| plan(segments, a.profile.block_secs, max_chars))
        .collect();
    // One more step per video: comparing its moments.
    let total: usize = plans.iter().map(|p| p.len() + 1).sum();
    let log = |text: String| out.log(text);
    let mut all_moments = Vec::new();
    let mut analysed = 0;
    for (index, (segments, windows)) in transcripts.iter().zip(&plans).enumerate() {
        let track = a.tracks.get(index).and_then(Option::as_ref);
        let request = ai::RateRequest {
            segments,
            niche: a.niche,
            guide: a.asked,
            model: a.llm,
            profile: a.profile,
        };
        let which = if transcripts.len() > 1 {
            format!(" del video {}", index + 1)
        } else {
            String::new()
        };
        (out.emit)(Event::Video(index));
        let mut moments = Vec::new();
        for (n, window) in windows.iter().enumerate() {
            check(cancel)?;
            out.progress(
                1,
                analysed,
                total,
                format!(
                    "Buscando momentos{which}: parte {} de {}",
                    n + 1,
                    windows.len()
                ),
            );
            let peaks = track.map_or(Vec::new(), |t| t.peaks(window.start, window.end));
            let before = speech::before(segments, window.start);
            let request = FindRequest {
                segments: window.segments,
                min_clips: MIN_CLIPS_PER_BLOCK,
                max_clips: window.max_clips,
                durations: a.durations,
                model: a.llm,
                profile: a.profile,
                guide: a.guide,
                before: &before,
                peaks: &peaks,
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
            // None is chosen yet.
            (out.emit)(Event::Spotted {
                video: index,
                moments: spotted(&[], &moments),
            });
        }
        moments.sort_by(|a, b| a.start.total_cmp(&b.start));
        out.progress(
            1,
            analysed,
            total,
            format!("Comparando los {} momentos{which}", moments.len()),
        );
        let found = best(a, &request, moments, track, out, cancel)?;
        analysed += 1;
        (out.emit)(Event::Spotted {
            video: index,
            moments: spotted(&found.kept, &found.rest),
        });
        out.log(format!(
            "Momentos elegidos{which}: {} de {}",
            found.kept.len(),
            found.kept.len() + found.rest.len()
        ));
        all_moments.push(found);
    }
    answers::prune(&home::answers_dir());
    Ok(all_moments)
}

/// The moments as they are shown, in order of time.
pub fn spotted(kept: &[Moment], rest: &[Moment]) -> Vec<Spotted> {
    let show = |m: &Moment, kept: bool| Spotted {
        start: m.start,
        end: m.end,
        title: m.title.clone(),
        score: m.score,
        kept,
    };
    let mut all: Vec<_> = kept.iter().map(|m| show(m, true)).collect();
    all.extend(rest.iter().map(|m| show(m, false)));
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    all
}

/// Rates the moments of a video and leaves the ones that become clips.
fn best(
    a: &Analysis,
    request: &ai::RateRequest,
    mut moments: Vec<Moment>,
    track: Option<&Track>,
    out: &Emitter,
    cancel: Option<&AtomicBool>,
) -> Result<Found> {
    let log = |text: String| out.log(text);
    let scores = ai::rate_moments(a.backend, request, &moments, &log, cancel)?;
    for (moment, score) in moments.iter_mut().zip(scores) {
        let loudness = track.and_then(|t| t.score(moment.start, moment.end));
        moment.score = rating::combine(score, loudness);
    }
    if let Some((good, bad)) = &a.taste {
        let taste = ai::rate_taste(a.backend, request, &moments, (good, bad), &log, cancel)?;
        for (moment, taste) in moments.iter_mut().zip(taste) {
            moment.score = rating::with_taste(moment.score, taste);
        }
    }
    if !moments.is_empty() && moments.iter().all(|m| m.score.is_none()) {
        out.log("La IA no puntuó los momentos: se usan todos.");
    }
    let secs = request.segments.last().map_or(0.0, |s| s.end);
    let (kept, rest) = rating::choose(moments, a.keep, secs);
    for (moment, what) in kept
        .iter()
        .map(|m| (m, "Elegido"))
        .chain(rest.iter().map(|m| (m, "Descartado")))
    {
        if let Some(score) = moment.score {
            out.log(format!("{what} ({score}/100): {}", moment.title));
        }
    }
    Ok(Found { kept, rest })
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
            score: None,
            notes: m.notes,
        };
        let moment = moments::snap(moment, segments, durations);
        let repeated = dest.iter().any(|d| {
            let overlap = moment.end.min(d.end) - moment.start.max(d.start);
            overlap >= 0.7 * (moment.end - moment.start).min(d.end - d.start)
        });
        if !repeated && !speech::is_game(&moment, segments) {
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
            score: None,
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
                ..Default::default()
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
