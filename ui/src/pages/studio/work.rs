//! The job while it runs: its three steps over the sound of the video, and the log.

use std::collections::VecDeque;
use std::time::Instant;

use gpui::{
    AnyElement, ClipboardItem, Context, Div, FontWeight, IntoElement, ParentElement, Styled, div,
    prelude::*, px, relative, rems, rgb,
};

use crate::parts::icons::icon;
use crate::parts::markdown::MONO;
use crate::parts::theme;
use crate::parts::widgets::{block, caption, small_button};
use crate::shell::window::MainWindow;
use crate::state::{ClipResult, Toast};

/// Lines kept on the screen; all of them go to the log file.
const LOG_LINES: usize = 500;
/// Phrases kept on the screen; the whole text goes to the report.
const PHRASES: usize = 30;
/// Columns of the drawing of the sound.
const COLUMNS: usize = 120;
const SOUND_HEIGHT: f32 = 72.;

const STEPS: [&str; 3] = [
    "Escuchar el video",
    "Elegir los momentos",
    "Cortar los clips",
];

/// What the page shows of the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkTab {
    Clips,
    Steps,
    Log,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Info,
    /// A part of the job begins.
    Step,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogLine {
    /// Seconds since the job began.
    pub at: u64,
    pub kind: LineKind,
    pub text: String,
}

/// A moment the AI found in a video.
#[derive(Debug, Clone)]
pub struct Spotted {
    pub start: f64,
    pub end: f64,
    pub title: String,
    pub score: Option<u8>,
    /// Becomes a clip.
    pub kept: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Listened {
    pub name: String,
    pub secs: f64,
    /// Height of each column, from 0 to 1; what is not known yet is missing.
    columns: Vec<f32>,
    /// How far it was heard, in seconds.
    pub heard: f64,
    pub moments: Vec<Spotted>,
}

/// What the page tells about the job, besides its progress.
#[derive(Debug, Clone, Default)]
pub struct Work {
    started: Option<Instant>,
    /// Step in progress; 3 when all are done.
    pub step: usize,
    pub failed: bool,
    pub videos: Vec<Listened>,
    /// The video it is working on.
    pub video: usize,
    phrases: VecDeque<(f64, String)>,
    log: VecDeque<LogLine>,
}

impl Work {
    pub fn begin(&mut self) {
        *self = Self {
            started: Some(Instant::now()),
            ..Self::default()
        };
    }

    pub fn is_empty(&self) -> bool {
        self.started.is_none()
    }

    pub fn log(&mut self, kind: LineKind, text: impl Into<String>) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(LogLine {
            at: self.started.map_or(0, |s| s.elapsed().as_secs()),
            kind,
            text: text.into(),
        });
    }

    /// The sound of a video so far, one number (dB) per second.
    pub fn sound(&mut self, video: usize, name: String, secs: f64, levels: &[f32]) {
        let seen = self.at(video);
        seen.name = name;
        seen.secs = secs;
        seen.columns = columns(levels, secs);
        self.video = video;
    }

    /// A phrase of the current video. When a stretch is heard again, it replaces the first try.
    pub fn heard(&mut self, start: f64, end: f64, text: String) {
        let now = self.video;
        self.at(now).heard = end;
        self.phrases.retain(|(at, _)| *at < start);
        if text.is_empty() {
            return;
        }
        if self.phrases.len() == PHRASES {
            self.phrases.pop_front();
        }
        self.phrases.push_back((start, text));
    }

    pub fn spotted(&mut self, video: usize, moments: Vec<Spotted>) {
        self.at(video).moments = moments;
    }

    fn at(&mut self, video: usize) -> &mut Listened {
        if self.videos.len() <= video {
            self.videos.resize_with(video + 1, Listened::default);
        }
        &mut self.videos[video]
    }

    fn as_text(&self) -> String {
        let lines = self.log.iter();
        lines
            .map(|l| format!("{}  {}\n", clock(l.at as f64), l.text))
            .collect()
    }
}

/// The loudest second of each column, between the quietest and the loudest of the video.
fn columns(levels: &[f32], secs: f64) -> Vec<f32> {
    let voice = levels.iter().copied().filter(|l| *l > -70.);
    let low = voice.clone().fold(f32::INFINITY, f32::min);
    let high = voice.fold(f32::NEG_INFINITY, f32::max);
    let total = (secs.ceil() as usize).max(1);
    let known = (levels.len() * COLUMNS).div_ceil(total).min(COLUMNS);
    (0..known)
        .map(|i| {
            let from = (i * total / COLUMNS).min(levels.len().saturating_sub(1));
            let to = ((i + 1) * total / COLUMNS).clamp(from + 1, levels.len().max(from + 1));
            let loudest = levels
                .get(from..to)
                .unwrap_or_default()
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max);
            if high - low < 1. {
                0.5
            } else {
                ((loudest - low) / (high - low)).clamp(0., 1.)
            }
        })
        .collect()
}

/// "4:05" or "1:02:05".
pub fn clock(secs: f64) -> String {
    let secs = secs.max(0.) as u64;
    let (hours, minutes) = (secs / 3600, secs / 60 % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{:02}", secs % 60)
    } else {
        format!("{minutes}:{:02}", secs % 60)
    }
}

/// A time in a column of its own.
fn time(text: String) -> Div {
    div()
        .flex_shrink_0()
        .w(px(56.))
        .font_family(MONO)
        .text_xs()
        .text_color(rgb(theme::FAINT))
        .child(text)
}

/// The sound of the whole video: bright what was already heard, and the moments between cut
/// marks.
fn sound(video: &Listened) -> Div {
    let share = |secs: f64| (secs / video.secs.max(1.)).clamp(0., 1.) as f32;
    let heard = (share(video.heard) * COLUMNS as f32).round() as usize;
    let kept: Vec<_> = video.moments.iter().filter(|m| m.kept).collect();
    let bars = (0..COLUMNS).map(|i| {
        let height = video.columns.get(i).map_or(2., |c| 4. + c * c * 56.);
        let middle = (i as f64 + 0.5) / COLUMNS as f64 * video.secs;
        let chosen = kept.iter().any(|m| (m.start..m.end).contains(&middle));
        let color = match (i < heard, chosen) {
            (_, true) => theme::TEXT,
            (true, false) if kept.is_empty() => theme::MUTED,
            (true, false) => theme::FAINT,
            (false, false) => theme::HOVER,
        };
        div().flex_1().h(px(height)).rounded_full().bg(rgb(color))
    });
    let cuts = kept.iter().map(|m| {
        let mark = || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(4.))
                .border_t_2()
                .border_b_2()
                .border_color(rgb(theme::ACCENT))
        };
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(relative(share(m.start)))
            .w(relative(share(m.end) - share(m.start)))
            .min_w(px(8.))
            .child(mark().left_0().border_l_2())
            .child(mark().right_0().border_r_2())
    });
    let listening = video.heard > 0. && share(video.heard) < 0.995 && kept.is_empty();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .relative()
                .h(px(SOUND_HEIGHT))
                .flex()
                .items_center()
                .gap(px(2.))
                .overflow_hidden()
                .children(bars)
                .children(cuts)
                .when(listening, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(share(video.heard)))
                            .w(px(2.))
                            .bg(rgb(theme::ACCENT)),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .gap_3()
                .text_xs()
                .text_color(rgb(theme::FAINT))
                .child(div().font_family(MONO).child("0:00"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_center()
                        .truncate()
                        .child(video.name.clone()),
                )
                .child(div().font_family(MONO).child(clock(video.secs))),
        )
}

/// What was said, the last on top.
fn phrases(work: &Work) -> Div {
    let last = work.phrases.len().saturating_sub(1);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(
            work.phrases
                .iter()
                .enumerate()
                .rev()
                .map(|(i, (at, text))| {
                    div()
                        .flex()
                        .items_start()
                        .line_height(px(20.))
                        .child(time(clock(*at)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(rgb(if i == last { theme::TEXT } else { theme::FAINT }))
                                .child(text.clone()),
                        )
                }),
        )
}

/// Moments of the video, in order of time.
fn moment_rows(moments: &[Spotted]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(moments.iter().map(|m| {
            // Without a score the AI has not compared them yet.
            let color = if m.kept { theme::TEXT } else { theme::FAINT };
            div()
                .flex()
                .items_start()
                .line_height(px(20.))
                .child(time(clock(m.start)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(rgb(color))
                        .child(m.title.clone()),
                )
                .when_some(m.score, |d, score| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .pl_3()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(rgb(color))
                            .child(format!("{score}/100")),
                    )
                })
        }))
}

fn clip_rows(clips: &[ClipResult]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(clips.iter().map(|clip| {
            div()
                .flex()
                .items_start()
                .line_height(px(20.))
                .child(time(clock(clip.secs as f64)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(clip.title.clone()),
                )
        }))
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl MainWindow {
    /// The three steps, with what is happening inside the one in progress.
    pub(crate) fn work_steps(&self) -> AnyElement {
        let studio = &self.state.studio;
        let work = &studio.work;
        let moments: Vec<_> = work.videos.iter().flat_map(|v| &v.moments).collect();
        let kept = moments.iter().filter(|m| m.kept).count();
        let secs: f64 = work.videos.iter().map(|v| v.secs).sum();
        let summary = [
            (secs > 0.).then(|| format!("{} de video", clock(secs))),
            (!moments.is_empty()).then(|| {
                if work.step > 1 {
                    count(kept, "elegido", "elegidos")
                } else {
                    count(moments.len(), "encontrado", "encontrados")
                }
            }),
            (work.step >= 2 && kept > 0).then(|| format!("{} de {kept}", studio.results.len())),
        ];
        let current = work.videos.get(work.video);
        let stopped = !studio.running && work.step < STEPS.len();
        let steps = STEPS.into_iter().zip(summary).enumerate();
        let steps = steps.map(|(i, (name, summary))| {
            let done = i < work.step;
            let active = i == work.step;
            let sign = if done {
                icon("check")
                    .size(px(16.))
                    .text_color(rgb(theme::OK))
                    .into_any_element()
            } else if active && work.failed {
                icon("close")
                    .size(px(16.))
                    .text_color(rgb(theme::ERROR))
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(rgb(if active && !stopped {
                        theme::ACCENT
                    } else {
                        theme::FAINT
                    }))
                    .child((i + 1).to_string())
                    .into_any_element()
            };
            let detail = (active && !stopped)
                .then(|| match i {
                    0 if !work.phrases.is_empty() => Some(phrases(work)),
                    // The model takes a while to open.
                    0 if !work.videos.is_empty() => Some(caption(
                        "Abriendo Whisper; aquí verás lo que se va diciendo",
                    )),
                    1 => Some(match current.filter(|v| !v.moments.is_empty()) {
                        Some(video) => moment_rows(&video.moments),
                        None => caption("La IA está leyendo todo lo que se dijo"),
                    }),
                    2 if !studio.results.is_empty() => Some(clip_rows(&studio.results)),
                    _ => None,
                })
                .flatten();
            div()
                .flex()
                .flex_col()
                .gap_3()
                .py_3()
                .when(i > 0, |d| d.border_t_1().border_color(rgb(theme::BORDER)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .size(px(20.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(sign),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .when(active, |d| d.font_weight(FontWeight::MEDIUM))
                                .when(!active, |d| d.text_color(rgb(theme::MUTED)))
                                .child(name),
                        )
                        .children(summary.map(caption)),
                )
                .children(detail.map(|d| d.pl(px(32.))))
        });
        div()
            .id("work-steps")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .children(current.filter(|v| v.secs > 0.).map(sound))
            .child(div().max_w(rems(60.)).flex().flex_col().children(steps))
            .into_any_element()
    }

    /// Every message of the job, to know what happened or to ask for help with it.
    pub(crate) fn work_log(&self, cx: &mut Context<Self>) -> AnyElement {
        let lines = self.state.studio.work.log.iter().map(|line| {
            let color = match line.kind {
                LineKind::Info => theme::MUTED,
                LineKind::Step => theme::TEXT,
                LineKind::Warning => theme::WARN,
                LineKind::Error => theme::ERROR,
            };
            div()
                .flex()
                .when(line.kind == LineKind::Step, |d| {
                    d.pt_2().font_weight(FontWeight::MEDIUM)
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(64.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(theme::FAINT))
                        .child(clock(line.at as f64)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(color))
                        .child(line.text.clone()),
                )
        });
        block()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("work-log")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.log_scroll)
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(theme::SIDEBAR))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .font_family(MONO)
                    .text_xs()
                    .line_height(px(20.))
                    .children(lines),
            )
            .child(div().flex().child(small_button(
                "copy-log",
                "Copiar registro",
                cx.listener(|this, _, _, cx| {
                    let text = this.state.studio.work.as_text();
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    this.state.toast(Toast::done("Registro copiado"));
                    cx.notify();
                }),
            )))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_drawn_as_far_as_it_is_known() {
        // Half of the video: silence, and then someone speaks.
        let mut levels = vec![-60.; 50];
        levels.extend([-20.; 50]);
        let half = columns(&levels, 200.);
        assert_eq!(half.len(), COLUMNS / 2);
        assert_eq!((half[0], half[COLUMNS / 2 - 1]), (0., 1.));
        assert!(columns(&[], 200.).is_empty());
        // Shorter than the drawing: some seconds take several columns.
        assert_eq!(columns(&[-30., -20.], 2.).len(), COLUMNS);
    }

    #[test]
    fn a_stretch_heard_again_is_not_repeated() {
        let mut work = Work::default();
        work.heard(0., 3., "uno".into());
        work.heard(3., 6., "dos".into());
        work.heard(3., 6., "dos, mejor".into());
        let said: Vec<_> = work.phrases.iter().map(|p| p.1.as_str()).collect();
        assert_eq!(said, ["uno", "dos, mejor"]);
        assert_eq!(work.videos[0].heard, 6.);
    }

    #[test]
    fn times_are_short() {
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3725.), "1:02:05");
    }
}
