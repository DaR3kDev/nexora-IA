//! What is being downloaded or installed: how much there is, how fast it goes and how
//! long it will take. Every page shows it the same way.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{Div, FontWeight, ParentElement, Styled, div, prelude::*, px, relative, rgb};

use crate::parts::icons::icon;
use crate::parts::theme;
use crate::parts::widgets::{caption, heading};

/// The speed is the one of the last seconds, so it follows the connection.
const WINDOW: Duration = Duration::from_secs(12);
/// Before this, a speed would jump too much to be of use.
const ENOUGH: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Waiting,
    Working,
    Done,
    /// It failed, or the user has to finish it: the note says which.
    Stopped,
}

#[derive(Debug, Clone, Default)]
pub struct Download {
    pub name: String,
    pub stage: Stage,
    /// What it is doing while there is no size to show, or why it stopped.
    pub note: String,
    done_mb: f64,
    total_mb: f64,
    share: Option<f32>,
    /// The size is an estimate.
    about: bool,
    /// When, and the part done then: from 0 to 1, or megabytes if the size is unknown.
    past: VecDeque<(Instant, f64)>,
}

impl Download {
    pub fn waiting(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn working(name: impl Into<String>, note: impl Into<String>) -> Self {
        let mut new = Self::waiting(name);
        new.start(note);
        new
    }

    pub fn start(&mut self, note: impl Into<String>) {
        self.stage = Stage::Working;
        self.note = note.into();
    }

    pub fn finish(&mut self) {
        self.stage = Stage::Done;
    }

    pub fn stop(&mut self, why: impl Into<String>) {
        self.stage = Stage::Stopped;
        self.note = why.into();
    }

    /// Megabytes (1024 × 1024) done and in total; 0 in total if it is not known.
    pub fn measure(&mut self, done: u64, total: u64) {
        self.measure_at(Instant::now(), done, total);
    }

    fn measure_at(&mut self, now: Instant, done: u64, total: u64) {
        // Sizes are shown as shops and disks count them.
        let decimal = |mb: u64| mb as f64 * 1.048_576;
        let (done, total) = (decimal(done), decimal(total));
        // After the model itself come small files: they would take the bar back to 0.
        if total < self.total_mb {
            return;
        }
        if total > self.total_mb {
            self.past.clear();
        }
        self.done_mb = done;
        self.total_mb = total;
        self.share = (total > 0.).then(|| (done / total).min(1.) as f32);
        self.remember(now, self.share.map_or(done, f64::from));
    }

    /// For what is made of pieces: the part done and about how much it is, in megabytes
    /// (0 if it is not known).
    pub fn measure_share(&mut self, share: f32, total_mb: f64) {
        self.measure_share_at(Instant::now(), share, total_mb);
    }

    fn measure_share_at(&mut self, now: Instant, share: f32, total_mb: f64) {
        self.about = true;
        self.share = Some(share.clamp(0., 1.));
        self.total_mb = total_mb;
        self.done_mb = total_mb * f64::from(share);
        self.remember(now, f64::from(share));
    }

    fn remember(&mut self, now: Instant, part: f64) {
        self.past.push_back((now, part));
        while self.past.len() > 2 && now.duration_since(self.past[0].0) > WINDOW {
            self.past.pop_front();
        }
    }

    pub fn share(&self) -> Option<f32> {
        self.share
    }

    pub fn percent(&self) -> Option<String> {
        // 100 % is only said when nothing is left.
        self.share.map(|s| format!("{} %", (s * 100.) as u32))
    }

    /// Part done each second.
    fn pace(&self) -> Option<f64> {
        let (first, last) = (self.past.front()?, self.past.back()?);
        let time = last.0.duration_since(first.0);
        let pace = (last.1 - first.1) / time.as_secs_f64();
        (time >= ENOUGH && pace > 0.).then_some(pace)
    }

    /// "812 MB de 1,6 GB".
    pub fn amount(&self) -> String {
        match (self.total_mb > 0., self.about) {
            (true, false) => format!("{} de {}", size(self.done_mb), size(self.total_mb)),
            (true, true) => format!("{} de unos {}", size(self.done_mb), size(self.total_mb)),
            (false, _) if self.done_mb > 0. => size(self.done_mb),
            (false, _) => self.note.clone(),
        }
    }

    /// "24 MB/s".
    pub fn speed(&self) -> Option<String> {
        let pace = self.pace()?;
        let mb = match self.share {
            Some(_) if self.total_mb > 0. => pace * self.total_mb,
            Some(_) => return None,
            None => pace,
        };
        Some(if mb < 10. {
            format!("{mb:.1} MB/s").replace('.', ",")
        } else {
            format!("{mb:.0} MB/s")
        })
    }

    /// "Quedan unos 3 min".
    pub fn left(&self) -> Option<String> {
        let share = f64::from(self.share?);
        if share >= 1. {
            return Some("Terminando…".into());
        }
        let secs = (1. - share) / self.pace()?;
        let minutes = (secs / 60.).ceil() as u64;
        Some(match minutes {
            0 | 1 => "Queda menos de un minuto".into(),
            m if m < 60 => format!("Quedan unos {m} min"),
            m => format!("Quedan unas {} h {} min", m / 60, m % 60),
        })
    }
}

fn size(mb: f64) -> String {
    if mb < 1000. {
        format!("{mb:.0} MB")
    } else {
        format!("{:.1} GB", mb / 1000.).replace('.', ",")
    }
}

/// The part done, thicker than the one of a job: here it is what one looks at.
fn bar(share: f32) -> Div {
    div()
        .w_full()
        .h(px(8.))
        .rounded_full()
        .bg(rgb(theme::HOVER))
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(theme::ACCENT))
                .w(relative(share)),
        )
}

/// One download. The one at work is drawn large; the rest are a line each.
pub fn download_row(d: &Download) -> Div {
    let (drawing, color, state) = match d.stage {
        Stage::Waiting => ("clock", theme::FAINT, "En espera"),
        Stage::Working => ("update", theme::ACCENT, ""),
        Stage::Done => ("done", theme::OK, "Listo"),
        Stage::Stopped => ("need", theme::WARN, ""),
    };
    let working = d.stage == Stage::Working;
    let name = heading(d.name.clone())
        .truncate()
        .when(d.stage == Stage::Waiting, |d| {
            d.text_color(rgb(theme::MUTED))
        });
    div()
        .flex()
        .items_start()
        .gap_3()
        .child(
            icon(drawing)
                .mt(px(if working { 6. } else { 1. }))
                .text_color(rgb(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_1().min_w_0().child(name))
                        .when(!working && !state.is_empty(), |d| d.child(caption(state)))
                        .when_some(d.percent().filter(|_| working), |d, percent| {
                            d.child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(percent),
                            )
                        }),
                )
                .when_some(d.share().filter(|_| working), |div, share| {
                    div.child(bar(share))
                })
                .when(working, |row| {
                    let pace: Vec<String> = [d.speed(), d.left()].into_iter().flatten().collect();
                    row.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_between()
                            .gap_x_3()
                            .child(caption(d.amount()))
                            .when(!pace.is_empty(), |d| d.child(caption(pace.join(" · ")))),
                    )
                })
                .when(d.stage == Stage::Stopped, |row| {
                    row.child(caption(d.note.clone()))
                }),
        )
}

/// The same in the navigation bar, to follow it from any page.
pub fn download_brief(d: &Download) -> Div {
    let state: Vec<String> = [d.percent(), d.left()].into_iter().flatten().collect();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icon("update").text_color(rgb(theme::ACCENT)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(d.name.clone()),
                ),
        )
        .when_some(d.share(), |div, share| div.child(bar(share).h(px(4.))))
        .child(caption(if state.is_empty() {
            d.amount()
        } else {
            state.join(" · ")
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn it_tells_the_amount_the_speed_and_what_is_left() {
        let start = Instant::now();
        let mut d = Download::working("Modelo", "Conectando…");
        assert_eq!(d.amount(), "Conectando…");
        d.measure_at(start, 0, 2000);
        assert_eq!((d.speed(), d.left()), (None, None));
        d.measure_at(after(start, 10), 200, 2000);
        assert_eq!(d.amount(), "210 MB de 2,1 GB");
        assert_eq!(d.percent().as_deref(), Some("10 %"));
        assert_eq!(d.speed().as_deref(), Some("21 MB/s"));
        assert_eq!(d.left().as_deref(), Some("Quedan unos 2 min"));
        d.measure_at(after(start, 90), 2000, 2000);
        assert_eq!(d.percent().as_deref(), Some("100 %"));
        assert_eq!(d.left().as_deref(), Some("Terminando…"));
    }

    #[test]
    fn the_small_files_of_a_model_do_not_take_it_back() {
        let mut d = Download::working("Modelo", "");
        d.measure(4000, 4000);
        d.measure(0, 0);
        d.measure(1, 2);
        assert_eq!(d.percent().as_deref(), Some("100 %"));
    }

    #[test]
    fn a_resumed_download_does_not_count_what_was_there() {
        let start = Instant::now();
        let mut d = Download::working("Modelo", "");
        d.measure_at(start, 1000, 2000);
        d.measure_at(after(start, 10), 1100, 2000);
        assert_eq!(d.speed().as_deref(), Some("10 MB/s"));
    }

    #[test]
    fn without_a_size_it_still_says_something() {
        let start = Instant::now();
        let mut d = Download::working("Algo", "");
        d.measure_at(start, 5, 0);
        d.measure_at(after(start, 5), 15, 0);
        assert_eq!(d.amount(), "16 MB");
        assert_eq!(d.speed().as_deref(), Some("2,1 MB/s"));
        assert_eq!((d.percent(), d.left()), (None, None));
        // A stream whose length is not known.
        let mut d = Download::working("Directo", "Preparando…");
        d.measure_share_at(start, 0.1, 0.);
        d.measure_share_at(after(start, 6), 0.2, 0.);
        assert_eq!(d.speed(), None);
        assert_eq!(d.left().as_deref(), Some("Queda menos de un minuto"));
    }
}
