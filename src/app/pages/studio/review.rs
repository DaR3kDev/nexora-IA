//! The user looks at the moments the AI found before they are cut: the job waits here.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use nexora_ui::{Candidate, PreviewFrame, ReviewState, TextLook, Toast, Ui};

use crate::ai::moments::Moment;
use crate::ai::moments::taste::{self, Example, Verdict};
use crate::ai::whisper::Segment;
use crate::app::pages::skills::show_learned;
use crate::app::session::UiMutexExt;
use crate::infra::process::check;
use crate::infra::{diagnostics, home};
use crate::video::clip::compose::Composition;
use crate::video::clip::editor::{self, Layout};
use crate::video::clip::player::{self, Player};
use crate::video::clip::recipe::spoken_in;
use crate::video::media;
use crate::video::pipeline::{Job, Proposal};
use crate::video::subtitles::{self, Style};

/// Twice the size it is drawn at, for dense screens.
const SCREEN: (u32, u32) = (1136, 640);
/// How far each end can be moved, in seconds.
const AROUND: f64 = 60.0;

struct Video {
    path: PathBuf,
    frame: (u32, u32),
    has_audio: bool,
    segments: Vec<Segment>,
}

/// The job that is waiting for an answer.
struct Waiting {
    videos: Vec<Video>,
    layout: Layout,
    /// `None` without subtitles.
    look: Option<TextLook>,
    player: Player,
    /// Last picture asked for: ticking a box does not need another.
    shown: Option<(usize, f64, f64, f64, bool)>,
    answer: Sender<Vec<Candidate>>,
}

static WAITING: Mutex<Option<Waiting>> = Mutex::new(None);

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What is said around a moment, so that the text follows its ends as they move.
fn lines(segments: &[Segment], from: f64, to: f64) -> Vec<(f64, f64, String)> {
    segments
        .iter()
        .filter(|s| s.end > from && s.start < to)
        .map(|s| (s.start, s.end, s.text.trim().to_string()))
        .collect()
}

fn candidate(video: usize, v: &Video, length: f64, m: &Moment, keep: bool) -> Candidate {
    let from = (m.start - AROUND).max(0.0);
    let to = (m.end + AROUND).min(length).max(m.end);
    Candidate {
        video,
        source: name(&v.path),
        title: m.title.clone(),
        start: m.start,
        end: m.end,
        from,
        to,
        score: m.score,
        note: m.notes.summary(),
        keep,
        lines: lines(&v.segments, from, to),
    }
}

/// What the changes of the user say about what they like: the moments they took out and the
/// ones they brought back. Those left as they were say nothing.
fn learned(
    moments: &[(usize, Moment, bool)],
    items: &[Candidate],
    videos: &[PathBuf],
    niche: &str,
    transcripts: &[Vec<Segment>],
) -> Vec<Example> {
    moments
        .iter()
        .zip(items)
        .filter(|((_, _, kept), item)| *kept != item.keep)
        .map(|((video, m, _), item)| Example {
            // There is no clip yet, or there will never be.
            clip: format!("{}#{:.0}", videos[*video].display(), m.start).into(),
            title: m.title.clone(),
            text: spoken_in(&transcripts[*video], m.start, m.end),
            niche: niche.to_string(),
            verdict: if item.keep {
                Verdict::Chosen
            } else {
                Verdict::Removed
            },
        })
        .collect()
}

/// The moments the user kept, with what was changed.
fn decided(moments: Vec<(usize, Moment, bool)>, items: Vec<Candidate>) -> Vec<(usize, Moment)> {
    moments
        .into_iter()
        .zip(items)
        .filter(|(_, item)| item.keep && item.end > item.start)
        .map(|((video, moment, _), item)| {
            let title = match item.title.trim() {
                "" => moment.title.clone(),
                title => title.to_string(),
            };
            let moment = Moment {
                start: item.start,
                end: item.end,
                title,
                ..moment
            };
            (video, moment)
        })
        .collect()
}

fn new_player(ui: &Ui) -> Player {
    let ui = ui.clone();
    // A busy window gets fewer frames instead of a queue of them in memory.
    let waiting = Arc::new(AtomicBool::new(false));
    let to_view = |f: player::Frame| PreviewFrame {
        width: f.width,
        height: f.height,
        bgra: f.bgra,
    };
    Player::new(move |event| match event {
        player::Event::Still(frame) => {
            let frame = to_view(frame);
            ui.update(move |st| st.studio.review.frame = Some(frame));
        }
        player::Event::Playing(frame, time) => {
            if waiting.swap(true, Ordering::Relaxed) {
                return;
            }
            let (frame, waiting) = (to_view(frame), waiting.clone());
            ui.update(move |st| {
                waiting.store(false, Ordering::Relaxed);
                let review = &mut st.studio.review;
                if review.playing {
                    review.position = time;
                    review.frame = Some(frame);
                }
            });
        }
        player::Event::Ended => ui.update(|st| {
            st.studio.review.playing = false;
            st.studio.review.position = 0.0;
        }),
        player::Event::Failed(message) => ui.update(move |st| {
            st.studio.review.playing = false;
            st.toast(Toast::failed("No se pudo reproducir").text(message));
        }),
    })
}

/// The clip as it will be cut.
fn composition(w: &Waiting, item: &Candidate) -> Option<Composition> {
    let v = w.videos.get(item.video)?;
    let look = w.look.clone().unwrap_or_default();
    let cues = if w.look.is_some() {
        let style = Style::new(w.layout, v.frame).following(look.follow);
        let near: Vec<Segment> = v
            .segments
            .iter()
            .filter(|s| s.end > item.from && s.start < item.to)
            .cloned()
            .collect();
        let mut cues = subtitles::cues(&near, style);
        cues.retain(|c| c.is_inside(item.start, item.end));
        cues
    } else {
        Vec::new()
    };
    Some(Composition {
        source: v.path.clone(),
        frame: v.frame,
        has_audio: v.has_audio,
        start: editor::clip_start(item.start),
        end: item.end + editor::MARGIN,
        layout: w.layout,
        quality: Default::default(),
        screen: SCREEN,
        cues,
        text_size: 1,
        text_position: 0,
        look,
        voice: 1.0,
        music: None,
        picture: None,
    })
}

/// Shows or plays the chosen moment after a change in the view.
pub fn refresh(review: &ReviewState) {
    let mut guard = WAITING.guard();
    let Some(w) = guard.as_mut() else { return };
    let Some(item) = review.items.get(review.selected) else {
        return;
    };
    let now = (
        review.selected,
        item.start,
        item.end,
        review.position,
        review.playing,
    );
    if w.shown == Some(now) {
        return;
    }
    w.shown = Some(now);
    let Some(composition) = composition(w, item) else {
        return;
    };
    if review.playing {
        w.player.play(composition, review.position);
    } else {
        w.player.show(composition, review.position);
    }
}

/// The user finished: the job goes on with what they kept.
pub fn finish(review: &ReviewState) {
    if let Some(w) = WAITING.guard().take() {
        let _ = w.answer.send(review.items.clone());
    }
}

/// Shows the moments and waits for the user, however long it takes. Runs in the job's
/// thread, with no model in memory.
pub fn ask(job: &Job, p: Proposal, ui: &Ui, cancel: &AtomicBool) -> Result<Vec<(usize, Moment)>> {
    let mut videos = Vec::new();
    let mut lengths = Vec::new();
    for (path, segments) in job.videos.iter().zip(p.transcripts) {
        videos.push(Video {
            path: path.clone(),
            frame: media::frame_size(path)?,
            has_audio: media::has_audio(path),
            segments: segments.clone(),
        });
        lengths.push(media::duration_secs(path)?);
    }
    let items: Vec<Candidate> = p
        .moments
        .iter()
        .map(|(video, m, keep)| candidate(*video, &videos[*video], lengths[*video], m, *keep))
        .collect();
    let selected = items.iter().position(|i| i.keep).unwrap_or(0);
    let (answer, answered) = mpsc::channel();
    let look = (job.subtitles && media::can_draw_subtitles()).then(|| job.look.clone());
    *WAITING.guard() = Some(Waiting {
        videos,
        layout: p.layout,
        look,
        player: new_player(ui),
        shown: None,
        answer,
    });
    ui.update(move |st| {
        st.studio.review = ReviewState {
            id: st.studio.review.id + 1,
            items,
            selected,
            ..Default::default()
        };
        refresh(&st.studio.review);
    });
    let result = loop {
        if let Err(e) = check(Some(cancel)) {
            break Err(e);
        }
        match answered.recv_timeout(Duration::from_millis(200)) {
            Ok(items) => break Ok(items),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Err(anyhow::anyhow!("sin respuesta")),
        }
    };
    // Also stops what was playing.
    WAITING.guard().take();
    ui.update(|st| {
        st.studio.review = ReviewState {
            id: st.studio.review.id,
            ..Default::default()
        }
    });
    let items = result?;
    let new = learned(&p.moments, &items, &job.videos, &job.niche, p.transcripts);
    let chosen = decided(p.moments, items);
    if chosen.is_empty() {
        bail!("No elegiste ningún momento.");
    }
    if !new.is_empty() {
        match taste::add(&home::taste_file(), new) {
            Ok(all) => show_learned(ui, &all),
            Err(e) => diagnostics::write(&format!("no se guardó lo aprendido: {e:#}")),
        }
    }
    Ok(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_user_kept_is_cut_with_their_changes() {
        let video = Video {
            path: "directo.mp4".into(),
            frame: (1920, 1080),
            has_audio: true,
            segments: vec![Segment {
                start: 95.0,
                end: 99.0,
                text: " Hola. ".into(),
                ..Default::default()
            }],
        };
        let moment = |start: f64, title: &str| Moment {
            start,
            end: start + 20.0,
            title: title.into(),
            score: Some(70),
            notes: Default::default(),
        };
        let moments = vec![
            (0, moment(30.0, "Uno"), true),
            (0, moment(100.0, "Dos"), false),
            (0, moment(150.0, "Tres"), true),
        ];
        let mut items: Vec<Candidate> = moments
            .iter()
            .map(|(v, m, keep)| candidate(*v, &video, 180.0, m, *keep))
            .collect();
        assert_eq!((items[0].from, items[2].to), (0.0, 180.0));
        assert_eq!(items[1].lines, [(95.0, 99.0, "Hola.".to_string())]);
        items[0].keep = false;
        items[1].keep = true;
        items[1].start = 95.0;
        items[1].title = "  Saludo ".into();
        items[2].title = " ".into();
        // The one taken out and the one brought back; the third stays as the AI left it.
        let segments = std::slice::from_ref(&video.segments);
        let new = learned(&moments, &items, &["directo.mp4".into()], "GTA", segments);
        let verdicts: Vec<Verdict> = new.iter().map(|e| e.verdict).collect();
        assert_eq!(verdicts, [Verdict::Removed, Verdict::Chosen]);
        assert_eq!(new[1].clip, Path::new("directo.mp4#100"));
        let chosen = decided(moments, items);
        let titles: Vec<&str> = chosen.iter().map(|(_, m)| m.title.as_str()).collect();
        assert_eq!(titles, ["Saludo", "Tres"]);
        assert_eq!((chosen[0].1.start, chosen[0].1.end), (95.0, 120.0));
        assert_eq!(chosen[0].1.score, Some(70));
    }
}
