//! Recorded Kick streams, straight from Kick: finds them by link or channel, and downloads
//! only the stretch and quality wanted, piece by piece: a stream of many hours needs no
//! memory, and a download that was cut goes on where it was.

use std::io::{self, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::infra::disk;
use crate::infra::fsx::{self, TempDir};
use crate::infra::process::{self, check};
use crate::infra::{download, home};
use crate::video::media;

pub mod channel;

/// Pieces downloaded at the same time; more would not be faster for most connections.
const WORKERS: usize = 4;
const ATTEMPTS: u32 = 4;

#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Channel(String),
    Recording { channel: String, id: String },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recording {
    pub id: String,
    pub channel: String,
    pub title: String,
    /// "2026-12-19 19:34:30", in UTC; empty when unknown.
    pub started: String,
    pub secs: f64,
    /// "Just Chatting".
    pub category: String,
    pub views: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quality {
    /// "1080p60".
    pub name: String,
    pub bytes_per_sec: u64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    start: f64,
    secs: f64,
    url: String,
}

/// "https://kick.com/canal/videos/…", "kick.com/canal" or just "canal".
pub fn link(text: &str) -> Option<Link> {
    let text = text.trim();
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let path = match rest.strip_prefix("kick.com/") {
        Some(path) => path,
        None if rest.contains(['/', '.']) => return None,
        None => rest.trim_start_matches('@'),
    };
    let path = path.split(['?', '#']).next()?;
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let channel = parts.next()?.to_lowercase();
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if !channel.chars().all(word) {
        return None;
    }
    if parts.next() == Some("videos")
        && let Some(id) = parts.next()
    {
        let valid = id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        return valid.then(|| Link::Recording {
            channel,
            id: id.into(),
        });
    }
    Some(Link::Channel(channel))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .user_agent(download::USER_AGENT)
        .build()
        .into()
}

fn explain(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::StatusCode(404) => anyhow::anyhow!("Kick no encuentra ese canal o directo"),
        ureq::Error::StatusCode(403 | 429) => {
            anyhow::anyhow!("Kick no deja consultar ahora mismo. Prueba en unos minutos")
        }
        e => anyhow::Error::new(e).context("No se pudo consultar Kick. Revisa tu conexión"),
    }
}

fn read_recordings(channel: &str, answer: &Value) -> Vec<Recording> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        // One that is still going on has no end yet.
        .filter(|v| !v["is_live"].as_bool().unwrap_or(false))
        .filter_map(|v| {
            let title = v["session_title"].as_str().unwrap_or_default().trim();
            Some(Recording {
                id: v["video"]["uuid"].as_str()?.into(),
                channel: channel.into(),
                title: if title.is_empty() {
                    format!("Directo de {channel}")
                } else {
                    title.into()
                },
                started: v["start_time"].as_str().unwrap_or_default().into(),
                secs: v["duration"].as_f64().unwrap_or_default() / 1000.0,
                category: v["categories"][0]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
                views: v["views"].as_u64().unwrap_or_default(),
            })
        })
        .collect()
}

impl Recording {
    /// "2026-12-19".
    pub fn date(&self) -> &str {
        self.started.get(..10).unwrap_or_default()
    }

    /// The day it started where the user is; `date` is the one in UTC.
    pub fn local_day(&self) -> Option<Date> {
        local_day(&self.started)
    }
}

/// "2026-12-19 19:34:30", in UTC, to the day where the user is.
pub fn local_day(started: &str) -> Option<Date> {
    let time: jiff::civil::DateTime = started.parse().ok()?;
    let there = time.to_zoned(TimeZone::UTC).ok()?;
    Some(there.with_time_zone(TimeZone::system()).date())
}

/// The channel's latest recorded streams, the newest first.
pub fn recordings(channel: &str) -> Result<Vec<Recording>> {
    let answer: Value = agent()
        .get(format!("https://kick.com/api/v2/channels/{channel}/videos"))
        .call()
        .map_err(explain)?
        .body_mut()
        .read_json()?;
    Ok(read_recordings(channel, &answer))
}

/// Value of an attribute in a playlist line: RESOLUTION=1280x720, VIDEO="720p60".
fn attribute<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let start = line
        .match_indices(name)
        .find(|(i, _)| line[..*i].ends_with([',', ':']) && line[i + name.len()..].starts_with('='))?
        .0;
    let value = &line[start + name.len() + 1..];
    match value.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => value.split(',').next(),
    }
}

fn read_qualities(playlist: &str) -> Vec<Quality> {
    let mut lines = playlist.lines();
    let mut out = Vec::new();
    while let Some(line) = lines.next() {
        if !line.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let Some(url) = lines.next().filter(|u| u.starts_with("https://")) else {
            continue;
        };
        out.push(Quality {
            name: attribute(line, "VIDEO").unwrap_or("Original").into(),
            bytes_per_sec: attribute(line, "BANDWIDTH")
                .and_then(|b| b.parse::<u64>().ok())
                .unwrap_or_default()
                / 8,
            url: url.into(),
        });
    }
    out
}

/// The qualities of a recorded stream, the best first.
pub fn qualities(id: &str) -> Result<Vec<Quality>> {
    let answer: Value = agent()
        .post(format!("https://web.kick.com/api/v1/stream/{id}/playback"))
        .send_json(json!({
            "video_player": {"player": {}},
            "video_session": {},
            "user_session": {"non_personalised_ads": true},
        }))
        .map_err(explain)?
        .body_mut()
        .read_json()?;
    let master = answer["playback_url"]["vod"].as_str().unwrap_or_default();
    ensure!(
        master.starts_with("https://"),
        "Kick no da este video: puede ser solo para suscriptores o haberse borrado"
    );
    let playlist = agent()
        .get(master)
        .call()
        .map_err(explain)?
        .body_mut()
        .read_to_string()?;
    let found = read_qualities(&playlist);
    ensure!(
        !found.is_empty(),
        "Kick no dio ninguna calidad de este video"
    );
    Ok(found)
}

fn read_pieces(playlist: &str, base: &str) -> Vec<Piece> {
    let folder = base.rsplit_once('/').map_or(base, |(folder, _)| folder);
    let mut at = 0.0;
    let mut secs = None;
    let mut out = Vec::new();
    for line in playlist.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            secs = info.split(',').next().and_then(|s| s.parse::<f64>().ok());
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let Some(length) = secs.take()
        {
            out.push(Piece {
                start: at,
                secs: length,
                url: if line.starts_with("https://") {
                    line.into()
                } else {
                    format!("{folder}/{line}")
                },
            });
            at += length;
        }
    }
    out
}

fn fetch(url: &str, target: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut attempt = 0;
    loop {
        match download::to_file(url, target, &|_, _| {}, Some(cancel)) {
            Ok(()) => return Ok(()),
            Err(e) if process::is_cancelled(&e) => return Err(e),
            Err(e) => {
                attempt += 1;
                if attempt == ATTEMPTS {
                    return Err(e.context("La descarga del directo se cortó"));
                }
                std::thread::sleep(Duration::from_secs(2 * attempt as u64));
            }
        }
    }
}

/// What an unfinished download has: enough to go on after a cut or after closing the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Mark {
    first: String,
    last: String,
    /// Pieces already written, and the size of the file with them.
    done: usize,
    bytes: u64,
}

/// The pieces so far, next to the finished video, and its [`Mark`].
fn unfinished(target: &Path) -> (PathBuf, PathBuf) {
    (
        target.with_extension("part"),
        target.with_extension("part.json"),
    )
}

/// Deletes what an unfinished download left.
pub fn discard(target: &Path) {
    let (part, mark) = unfinished(target);
    let _ = std::fs::remove_file(part);
    let _ = std::fs::remove_file(mark);
}

/// Opens the unfinished download where it was; a new one if it is not this same stretch.
fn resume(target: &Path, pieces: &[Piece]) -> Result<(std::fs::File, Mark)> {
    let (part, mark_file) = unfinished(target);
    let new = Mark {
        first: pieces.first().map(|p| p.url.clone()).unwrap_or_default(),
        last: pieces.last().map(|p| p.url.clone()).unwrap_or_default(),
        done: 0,
        bytes: 0,
    };
    let size = part.metadata().map(|m| m.len()).unwrap_or(0);
    let mark = std::fs::read(&mark_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Mark>(&bytes).ok())
        .filter(|m| m.first == new.first && m.last == new.last)
        .filter(|m| m.done <= pieces.len() && m.bytes <= size)
        .unwrap_or(new);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&part)
        .with_context(|| format!("No se pudo escribir {}", part.display()))?;
    // A piece may have been left halfway.
    file.set_len(mark.bytes)?;
    file.seek(SeekFrom::End(0))?;
    Ok((file, mark))
}

/// Downloads from `from` to `to` (seconds) as an MP4. `progress` goes from 0 to 1. After an
/// error, calling it again goes on where it was; after a cancellation nothing is left.
pub fn save(
    quality: &Quality,
    from: f64,
    to: f64,
    target: &Path,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<()> {
    let playlist = agent()
        .get(&quality.url)
        .call()
        .map_err(explain)?
        .body_mut()
        .read_to_string()?;
    ensure!(
        playlist.contains("#EXT-X-ENDLIST"),
        "Kick todavía está preparando la grabación. Prueba en unos minutos"
    );
    let mut pieces = read_pieces(&playlist, &quality.url);
    pieces.retain(|p| p.start + p.secs > from && p.start < to);
    ensure!(!pieces.is_empty(), "Ese tramo está fuera del directo");

    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let result = finish(&pieces, quality.bytes_per_sec, target, progress, cancel);
    if result.as_ref().is_err_and(process::is_cancelled) {
        discard(target);
    }
    result
}

fn finish(
    pieces: &[Piece],
    bytes_per_sec: u64,
    target: &Path,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<()> {
    let (file, mark) = resume(target, pieces)?;
    // The pieces and then the video made from them are on disk together for a moment.
    let secs: f64 = pieces.iter().map(|p| p.secs).sum();
    let video = (secs * bytes_per_sec as f64) as u64;
    disk::ensure_free(target, (2 * video).saturating_sub(mark.bytes))?;

    let temp = TempDir::new(&home::temp_dir(), false)?;
    join(pieces, &temp.path, file, mark, target, progress, cancel)?;

    let (part, _) = unfinished(target);
    let video = target.with_extension("part.mp4");
    let mut ffmpeg = process::command(media::ffmpeg()?);
    ffmpeg
        .args(["-v", "error", "-y", "-f", "mpegts", "-i"])
        .arg(&part)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy"])
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&video);
    if let Err(e) = process::run(ffmpeg, "FFmpeg", Some(cancel), false) {
        let _ = std::fs::remove_file(&video);
        return Err(e);
    }
    std::fs::rename(&video, target)?;
    discard(target);
    Ok(())
}

/// Adds the missing pieces to `file`, in order.
fn join(
    pieces: &[Piece],
    temp: &Path,
    mut file: std::fs::File,
    mut mark: Mark,
    target: &Path,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<()> {
    let (_, mark_file) = unfinished(target);
    let next = AtomicUsize::new(mark.done);
    // Set when one piece fails for good, so that the other workers stop too.
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| -> Result<()> {
        // A worker starts a piece only when there is room: the disk never fills with them.
        let (ready, arrived) = mpsc::sync_channel::<(usize, Result<()>)>(WORKERS);
        for _ in 0..WORKERS.min(pieces.len() - mark.done) {
            let ready = ready.clone();
            let (next, stop) = (&next, &stop);
            scope.spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(piece) = pieces.get(i) else { break };
                    let done = fetch(&piece.url, &temp.join(i.to_string()), cancel);
                    if ready.send((i, done)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(ready);
        let mut write = || {
            let mut waiting = vec![false; pieces.len()];
            while mark.done < pieces.len() {
                let (i, done) = arrived.recv().context("La descarga se interrumpió")?;
                done?;
                waiting[i] = true;
                while waiting.get(mark.done) == Some(&true) {
                    check(Some(cancel))?;
                    let path = temp.join(mark.done.to_string());
                    let mut piece = std::fs::File::open(&path)?;
                    mark.bytes += io::copy(&mut piece, &mut file)
                        .context("No se pudo guardar el directo. ¿Queda espacio en el disco?")?;
                    drop(piece);
                    let _ = std::fs::remove_file(&path);
                    file.sync_data()?;
                    mark.done += 1;
                    fsx::atomic_write(&mark_file, &serde_json::to_vec(&mark)?)?;
                    progress(mark.done as f32 / pieces.len() as f32);
                }
            }
            Ok(())
        };
        let result = write();
        stop.store(true, Ordering::Relaxed);
        // Lets the workers that wait to report finish.
        drop(arrived);
        result
    })
}

/// "1:30:00", "45:10" or minutes ("90") → seconds.
pub fn seconds(text: &str) -> Option<f64> {
    let parts: Vec<f64> = text
        .trim()
        .split(':')
        .map(|p| p.trim().parse::<u32>().ok().map(f64::from))
        .collect::<Option<_>>()?;
    match parts[..] {
        [minutes] => Some(minutes * 60.0),
        [minutes, secs] => Some(minutes * 60.0 + secs),
        [hours, minutes, secs] => Some(hours * 3600.0 + minutes * 60.0 + secs),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_links() {
        let id = "01a28fcc-7170-75a6-b49e-bc0c8ca3707f";
        assert_eq!(
            link(&format!("https://kick.com/Canal/videos/{id}?t=3")),
            Some(Link::Recording {
                channel: "canal".into(),
                id: id.into()
            })
        );
        assert_eq!(link("kick.com/canal"), Some(Link::Channel("canal".into())));
        assert_eq!(link("@canal_1"), Some(Link::Channel("canal_1".into())));
        assert_eq!(link("https://otra.com/canal"), None);
        assert_eq!(link("https://kick.com/canal/videos/no-es"), None);
        assert_eq!(link(""), None);
    }

    #[test]
    fn reads_the_playlists() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:CODECS=\"avc1,mp4a\",VIDEO=\"720p60\",\
                      RESOLUTION=1280x720,BANDWIDTH=8000\nhttps://a.b/c/1.m3u8\n";
        assert_eq!(
            read_qualities(master),
            [Quality {
                name: "720p60".into(),
                bytes_per_sec: 1000,
                url: "https://a.b/c/1.m3u8".into()
            }]
        );
        let list = "#EXTM3U\n#EXTINF:10.0,\n0.ts\n#EXT-X-X:1\n#EXTINF:5.5,\nhttps://z/1.ts\n";
        let pieces = read_pieces(list, "https://a.b/c/1.m3u8");
        assert_eq!(pieces[0].url, "https://a.b/c/0.ts");
        assert_eq!((pieces[1].start, pieces[1].secs), (10.0, 5.5));
    }

    #[test]
    fn reads_the_day() {
        assert!(local_day("2026-12-19 19:34:30").is_some());
        assert_eq!(local_day(""), None);
    }

    #[test]
    fn reads_times() {
        assert_eq!(seconds("1:30:05"), Some(5405.0));
        assert_eq!(seconds("45:10"), Some(2710.0));
        assert_eq!(seconds("90"), Some(5400.0));
        assert_eq!(seconds("hola"), None);
    }

    #[test]
    fn a_cut_download_goes_on_where_it_was() {
        let dir = std::env::temp_dir().join(format!("nexora-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("directo.mp4");
        let pieces = read_pieces("#EXTINF:10,\n0.ts\n#EXTINF:10,\n1.ts\n", "https://a/x.m3u8");
        let (part, mark_file) = unfinished(&target);
        let save_mark = |bytes: u64| {
            let mark = Mark {
                first: "https://a/0.ts".into(),
                last: "https://a/1.ts".into(),
                done: 1,
                bytes,
            };
            std::fs::write(&mark_file, serde_json::to_vec(&mark).unwrap()).unwrap();
        };
        // One whole piece of 3 bytes and half of the next.
        std::fs::write(&part, b"unodo").unwrap();
        save_mark(3);
        let (file, mark) = resume(&target, &pieces).unwrap();
        drop(file);
        assert_eq!(mark.done, 1);
        assert_eq!(std::fs::read(&part).unwrap(), b"uno");
        // The disk lost part of what was noted: start again.
        save_mark(50);
        assert_eq!(resume(&target, &pieces).unwrap().1.done, 0);
        // Another stretch of the stream.
        std::fs::write(&part, b"unodo").unwrap();
        save_mark(3);
        assert_eq!(resume(&target, &pieces[..1]).unwrap().1.done, 0);
        discard(&target);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir(&dir).unwrap();
    }

    /// Uses the network: `NEXORA_KICK=canal cargo test kick_answers -- --ignored`.
    #[test]
    #[ignore = "needs internet"]
    fn kick_answers() {
        let list = recordings(&std::env::var("NEXORA_KICK").unwrap()).unwrap();
        let recording = list.first().expect("a channel with streams");
        assert!(!recording.id.is_empty() && !recording.started.is_empty());
        assert!(!qualities(&recording.id).unwrap().is_empty());
    }

    /// Uses the network: `NEXORA_KICK=canal cargo test kick -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_a_stretch() {
        let channel = std::env::var("NEXORA_KICK").unwrap();
        let recording = recordings(&channel).unwrap().remove(0);
        let quality = qualities(&recording.id)
            .unwrap()
            .into_iter()
            .find(|q| q.name.starts_with("480"))
            .unwrap();
        let target = std::env::temp_dir().join("nexora-kick.mp4");
        let start = std::time::Instant::now();
        save(
            &quality,
            600.0,
            660.0,
            &target,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        println!("60 s en {:?}", start.elapsed());
        let secs = media::duration_secs(&target).unwrap();
        // If the first one went on after a cut, it must not differ from a clean one.
        let clean = target.with_file_name("nexora-kick-2.mp4");
        discard(&clean);
        save(
            &quality,
            600.0,
            660.0,
            &clean,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(std::fs::read(&target).unwrap() == std::fs::read(&clean).unwrap());
        std::fs::remove_file(&clean).unwrap();
        std::fs::remove_file(&target).unwrap();
        assert!((60.0..=85.0).contains(&secs), "{secs}");
    }
}
