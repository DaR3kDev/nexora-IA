//! Streamers the user follows: when one finishes a stream, Nexora downloads it and makes
//! its clips in the background, one at a time and never on top of the user's own job.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use nexora_ui::{Action, Bindings, Download, KICK_HOURS, KickStreamer, Toast, Ui};

use super::{folder, megabytes, name, profile, work};
use crate::app::pages::providers::usage::short;
use crate::app::pages::studio::{self, Background, Finish};
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings::{self, KickSettings, Streamer};
use crate::infra::process::{check, is_cancelled};
use crate::infra::{awake, diagnostics, notify};
use crate::video::clip::editor::Camera;
use crate::video::kick::{self, Link, Recording};

const EVERY: Duration = Duration::from_secs(10 * 60);
/// The computer is still being analysed when the app opens.
const FIRST: Duration = Duration::from_secs(30);
/// After a long time closed, only the latest streams of each channel.
const MOST: usize = 3;
const ATTEMPTS: u32 = 3;
const QUALITIES: [&str; 3] = ["1080", "720", "480"];

/// Streams later than the last one dealt with, the oldest first.
fn fresh(streamer: &Streamer, list: Vec<Recording>) -> Vec<Recording> {
    let mut new: Vec<Recording> = list
        .into_iter()
        .filter(|r| r.started > streamer.last)
        .collect();
    new.sort_by(|a, b| b.started.cmp(&a.started));
    new.truncate(MOST);
    new.reverse();
    new
}

fn change(session: &Shared, ui: &Ui, f: impl FnOnce(&mut KickSettings)) {
    let mut s = session.guard();
    f(&mut s.settings.kick);
    if let Err(e) = settings::save(&s.settings) {
        diagnostics::write(&format!("no se pudieron guardar los ajustes: {e:#}"));
    }
    show(&s.settings.kick, ui);
}

fn show(settings: &KickSettings, ui: &Ui) {
    let k = settings.clone();
    ui.update(move |st| {
        st.kick.streamers = k
            .streamers
            .into_iter()
            .map(|s| KickStreamer {
                last: kick::local_day(&s.last).map(short).unwrap_or_default(),
                camera: s.camera.is_some(),
                channel: s.channel,
            })
            .collect();
        st.kick.auto = k.auto;
        st.kick.auto_quality = k.quality;
        st.kick.auto_hours = k.hours;
        st.kick.auto_delete = k.delete;
    });
}

fn say(ui: &Ui, text: String) {
    ui.update(move |st| st.kick.auto_status = text);
}

/// The one kept for this streamer.
fn camera(settings: &KickSettings, channel: &str) -> Option<Camera> {
    let streamer = settings.streamers.iter().find(|s| s.channel == channel)?;
    streamer
        .camera
        .map(|(index, drawn)| Camera::new(index, drawn))
}

/// Always the same file for a stream: if it is there, it was downloaded whole before the
/// app was closed or the clips failed.
fn file(session: &Shared, recording: &Recording) -> PathBuf {
    let id = recording.id.rsplit('-').next().unwrap_or_default();
    folder(session).join(format!("{}_{id}.mp4", name(recording)))
}

fn download(
    settings: &KickSettings,
    ui: &Ui,
    recording: &Recording,
    video: &std::path::Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let _awake = awake::keep();
    let wanted = QUALITIES[settings.quality.min(2)];
    let qualities = kick::qualities(&recording.id)?;
    let quality = qualities
        .iter()
        .find(|q| q.name.starts_with(wanted))
        .or(qualities.first())
        .context("Kick no dio ninguna calidad de este video")?;
    let to = match KICK_HOURS.get(settings.hours) {
        Some((_, Some(hours))) => *hours as f64 * 3600.0,
        _ => f64::MAX,
    };
    let channel = &recording.channel;
    say(ui, format!("Descargando el nuevo directo de {channel}"));
    let download = Download::working(recording.title.clone(), "Preparando la descarga…");
    ui.update(move |st| st.kick.auto_download = Some(download));
    let size = megabytes(quality, recording, 0.0, to);
    let last = std::cell::Cell::new(-1);
    let progress = |share: f32| {
        let step = (share * 1000.0) as i32;
        if last.replace(step) != step {
            ui.update(move |st| {
                if let Some(d) = &mut st.kick.auto_download {
                    d.measure_share(share, size);
                }
            });
        }
    };
    let result = kick::save(quality, 0.0, to, video, &progress, cancel);
    ui.update(|st| st.kick.auto_download = None);
    result
}

/// Downloads one stream, unless it already was, and waits until its clips are made.
fn process(session: &Shared, ui: &Ui, recording: &Recording, cancel: &AtomicBool) -> Result<()> {
    let settings = session.guard().settings.kick.clone();
    let channel = &recording.channel;
    let video = file(session, recording);
    if !video.exists() {
        download(&settings, ui, recording, &video, cancel)?;
    }

    let output_dir = video.with_extension("");
    let (done, finished) = mpsc::channel();
    loop {
        check(Some(cancel))?;
        if session.guard().running {
            say(
                ui,
                format!("El directo de {channel} espera a que termine el trabajo actual."),
            );
        } else {
            let job = Background {
                video: video.clone(),
                output_dir: output_dir.clone(),
                camera: camera(&session.guard().settings.kick, channel),
                done: done.clone(),
            };
            match studio::launch(session, ui, Some(job)) {
                Ok(()) => break,
                Err(why) => say(ui, why),
            }
        }
        thread::sleep(Duration::from_secs(5));
    }
    drop(done);
    say(ui, format!("Sacando clips del directo de {channel}…"));
    match finished.recv().unwrap_or(Finish::Failed) {
        Finish::Done => {
            // Only the file downloaded above, and only when its clips exist.
            if settings.delete
                && let Err(e) = std::fs::remove_file(&video)
            {
                diagnostics::write(&format!("kick: no se borró el directo: {e}"));
            }
            say(ui, format!("Clips del directo de {channel} listos."));
        }
        // The user stopped it: do not start it again.
        Finish::Cancelled => say(
            ui,
            format!("Cancelaste los clips de {channel}. El directo quedó descargado."),
        ),
        Finish::Failed => bail!("no se pudieron sacar los clips del directo"),
    }
    Ok(())
}

/// Looks at every channel once.
fn round(
    session: &Shared,
    ui: &Ui,
    cancel: &AtomicBool,
    failures: &mut BTreeMap<String, u32>,
) -> Result<()> {
    let streamers = session.guard().settings.kick.streamers.clone();
    if streamers.is_empty() {
        return Ok(());
    }
    say(ui, "Buscando directos nuevos…".into());
    let mut found = 0;
    let mut problem = None;
    for streamer in streamers {
        check(Some(cancel))?;
        profile::load(&streamer.channel, ui);
        let list = match kick::recordings(&streamer.channel) {
            Ok(list) => list,
            Err(e) => {
                problem = Some(format!("{}: {e:#}", streamer.channel));
                continue;
            }
        };
        for recording in fresh(&streamer, list) {
            found += 1;
            if !failures.contains_key(&recording.id) {
                notify::send(
                    "Directo nuevo en Kick",
                    &format!("Nexora va a sacar los clips de {}.", recording.channel),
                );
            }
            if let Err(e) = process(session, ui, &recording, cancel) {
                if is_cancelled(&e) {
                    return Err(e);
                }
                diagnostics::write(&format!("kick ({}): {e:#}", recording.channel));
                let count = failures.entry(recording.id.clone()).or_default();
                *count += 1;
                if *count < ATTEMPTS {
                    problem = Some(format!(
                        "{}: {e:#}. Nexora lo intentará otra vez en 10 minutos.",
                        recording.channel
                    ));
                    // Again in the next round, before the later ones.
                    break;
                }
                problem = Some(format!(
                    "{}: {e:#}. Falló {ATTEMPTS} veces y no se intentará más.",
                    recording.channel
                ));
                let video = file(session, &recording);
                kick::discard(&video);
                if video.exists() {
                    // At hand, to try by hand.
                    studio::add_videos(session, ui, &[video]);
                }
                notify::send(
                    "No se pudieron sacar los clips",
                    &format!(
                        "Falló el directo de {}. Abre Nexora para verlo.",
                        recording.channel
                    ),
                );
            }
            change(session, ui, |k| {
                for s in &mut k.streamers {
                    if s.channel == recording.channel {
                        s.last = recording.started.clone();
                    }
                }
            });
        }
    }
    match problem {
        Some(text) => say(ui, text),
        None if found == 0 => say(
            ui,
            "No hay directos nuevos. Nexora mira cada 10 minutos.".into(),
        ),
        None => {}
    }
    Ok(())
}

fn watch(session: Shared, ui: Ui, cancel: Arc<AtomicBool>, wake: Receiver<()>) {
    let mut failures = BTreeMap::new();
    let mut wait = FIRST;
    loop {
        match wake.recv_timeout(wait) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Several requests to look are one.
        while wake.try_recv().is_ok() {}
        wait = EVERY;
        if !session.guard().settings.kick.auto {
            continue;
        }
        cancel.store(false, Ordering::Relaxed);
        if let Err(e) = round(&session, &ui, &cancel, &mut failures) {
            say(&ui, format!("{e:#}"));
        }
    }
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    show(&session.guard().settings.kick, ui);
    let cancel = Arc::new(AtomicBool::new(false));
    let (look, wake) = mpsc::channel();
    {
        let (session, ui, cancel) = (session.clone(), ui.clone(), cancel.clone());
        thread::spawn(move || watch(session, ui, cancel, wake));
    }
    bindings.on(move |action, state, ui| {
        match action {
            Action::KickFollow(text) => {
                if state.kick.busy {
                    return true;
                }
                let link = kick::link(text);
                let session = session.clone();
                work(
                    ui,
                    "Buscando el canal…",
                    "No se pudo seguir el canal",
                    move |ui| {
                        let channel = match link {
                            Some(Link::Channel(c) | Link::Recording { channel: c, .. }) => c,
                            None => {
                                anyhow::bail!("Escribe el nombre del canal o su enlace de Kick")
                            }
                        };
                        // Those already published are not new.
                        let last = kick::recordings(&channel)?
                            .into_iter()
                            .map(|r| r.started)
                            .max()
                            .unwrap_or_default();
                        profile::load_all(vec![channel.clone()], ui);
                        let toast = Toast::done(format!("Ahora sigues a {channel}"));
                        change(&session, ui, |k| {
                            if k.streamers.iter().all(|s| s.channel != channel) {
                                k.streamers.push(Streamer {
                                    channel,
                                    last,
                                    camera: None,
                                });
                            }
                        });
                        ui.update(move |st| st.toast(toast));
                        Ok(String::new())
                    },
                );
            }
            Action::KickUnfollow(channel) => {
                change(&session, ui, |k| {
                    k.streamers.retain(|s| &s.channel != channel);
                });
            }
            Action::KickCamera(channel) => {
                let now = {
                    let s = session.guard();
                    (s.settings.camera_preset, s.settings.camera_box)
                };
                change(&session, ui, |k| {
                    for s in k.streamers.iter_mut().filter(|s| &s.channel == channel) {
                        s.camera = if s.camera.is_some() { None } else { Some(now) };
                    }
                });
            }
            Action::KickAutoChanged => {
                let v = &state.kick;
                if !v.auto {
                    cancel.store(true, Ordering::Relaxed);
                    say(ui, String::new());
                }
                change(&session, ui, |k| {
                    k.auto = v.auto;
                    k.quality = v.auto_quality;
                    k.hours = v.auto_hours;
                    k.delete = v.auto_delete;
                });
            }
            Action::KickCheck => {
                let _ = look.send(());
            }
            _ => return false,
        }
        true
    });
}

#[test]
fn only_later_streams_are_new() {
    let recording = |started: &str| Recording {
        id: started.into(),
        channel: "canal".into(),
        title: "Directo".into(),
        started: started.into(),
        secs: 60.0,
        ..Default::default()
    };
    let list = || {
        ["05", "04", "03", "02", "01"]
            .map(|d| recording(&format!("2026-12-{d} 10:00:00")))
            .to_vec()
    };
    let days = |last: &str| -> Vec<String> {
        let streamer = Streamer {
            channel: "canal".into(),
            last: last.into(),
            camera: None,
        };
        fresh(&streamer, list())
            .iter()
            .map(|r| r.started[8..10].to_string())
            .collect()
    };
    assert_eq!(days("2026-12-03 10:00:00"), ["04", "05"]);
    assert_eq!(days("2026-12-05 10:00:00"), [""; 0]);
    assert_eq!(days(""), ["03", "04", "05"], "only the latest three");
}

#[test]
fn each_streamer_can_have_a_camera() {
    // Settings of a version without cameras.
    let old = r#"{"streamers":[{"channel":"a","last":""},{"channel":"b","last":""}]}"#;
    let mut settings: KickSettings = serde_json::from_str(old).unwrap();
    assert!(camera(&settings, "a").is_none());

    settings.streamers[0].camera = Some((2, Default::default()));
    let text = serde_json::to_string(&settings).unwrap();
    let settings: KickSettings = serde_json::from_str(&text).unwrap();
    assert!(matches!(camera(&settings, "a"), Some(Camera::Preset(2))));
    assert!(camera(&settings, "b").is_none());
    assert!(camera(&settings, "c").is_none());
}
