//! The part of a stream to bring: its times, how much it weighs and where it is.

use crate::parts::theme;
use crate::parts::widgets::caption;
use crate::state::KickState;
use gpui::{Div, ParentElement, Styled, div, px, relative, rgb};

pub(super) fn length(secs: f64) -> String {
    let minutes = (secs / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

/// "1:30:00", "45:10" or minutes, as the logic reads it.
pub(super) fn seconds(text: &str) -> Option<f64> {
    text.trim()
        .split(':')
        .try_fold((0.0, 0), |(total, n), part| {
            let value = part.trim().parse::<u32>().ok()? as f64;
            Some((total * 60.0 + value, n + 1))
        })
        .map(|(total, n)| if n == 1 { total * 60.0 } else { total })
}

/// "1:30:00", as it is written in the fields.
pub(super) fn clock(secs: f64) -> String {
    let secs = secs.round() as u64;
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

/// The part of a stream that will be downloaded, in seconds.
pub(super) struct Stretch {
    pub(super) from: f64,
    pub(super) to: f64,
    /// 0 = unknown.
    pub(super) whole: f64,
}

/// What is written in the fields, or what is wrong with it.
pub(super) fn stretch(k: &KickState, from: &str, to: &str) -> Result<Stretch, &'static str> {
    let whole = k
        .selected
        .and_then(|i| k.items.get(i))
        .map_or(0.0, |i| i.secs);
    let time = |text: &str, empty: f64| {
        if text.trim().is_empty() {
            Some(empty)
        } else {
            seconds(text)
        }
    };
    let (Some(from), Some(to)) = (time(from, 0.0), time(to, whole)) else {
        return Err("Escribe los tiempos así: 1:30:00");
    };
    let to = if whole > 0.0 { to.min(whole) } else { to };
    if to <= from && (whole > 0.0 || to > 0.0) {
        return Err("El final tiene que ir después del comienzo");
    }
    Ok(Stretch { from, to, whole })
}

/// "1 h 00 min, hasta 1,6 GB".
pub(super) fn estimate(k: &KickState, s: &Stretch) -> String {
    if s.to <= s.from {
        return "Hasta el final del directo".into();
    }
    let rate = k.qualities.get(k.quality).map_or(0, |q| q.1) as f64;
    let gigabytes = rate * (s.to - s.from) / 1e9;
    format!(
        "{}, hasta {} GB",
        length(s.to - s.from),
        format!("{gigabytes:.1}").replace('.', ",")
    )
}

/// The whole stream as a strip, with the chosen part between two cut marks.
pub(super) fn strip(s: &Stretch) -> Option<Div> {
    (s.whole > 0.0).then(|| {
        let share = |secs: f64| relative((secs / s.whole) as f32);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .relative()
                    .h(px(24.))
                    .rounded_sm()
                    .bg(rgb(theme::RAISED))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(share(s.from))
                            .w(share(s.to - s.from))
                            // A few minutes of a long stream are still seen.
                            .min_w(px(4.))
                            .bg(rgb(theme::HOVER))
                            .border_l_2()
                            .border_r_2()
                            .border_color(rgb(theme::ACCENT)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(caption(clock(0.0)))
                    .child(caption(clock(s.whole))),
            )
    })
}

#[test]
fn estimates_the_download() {
    let k = KickState {
        items: vec![crate::state::KickItem {
            title: String::new(),
            secs: 7200.0,
            ..Default::default()
        }],
        selected: Some(0),
        qualities: vec![("720p60".into(), 436_000)],
        ..Default::default()
    };
    let estimate = |from: &str, to: &str| match stretch(&k, from, to) {
        Ok(s) => self::estimate(&k, &s),
        Err(why) => why.into(),
    };
    assert_eq!(estimate("", ""), "2 h 00 min, hasta 3,1 GB");
    assert_eq!(estimate("30", "1:00:00"), "30 min, hasta 0,8 GB");
    assert!(estimate("x", "").contains("1:30:00"));
    assert!(estimate("90", "10:00").contains("después"));
}
