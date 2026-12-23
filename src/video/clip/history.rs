//! Every clip made, to find it again: `<data>/historial.json`, on this computer only. The
//! videos stay where they were saved; this only knows where they are.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::infra::{diagnostics, fsx};
use crate::video::clip::recipe;

const KEEP: usize = 1000;

/// Reading and writing again must not mix with another clip that ends.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub path: PathBuf,
    pub title: String,
    /// Name of the original video.
    pub source: String,
    pub secs: f64,
    #[serde(default)]
    pub score: Option<u8>,
    #[serde(default)]
    pub note: String,
    /// What is said in it, to search.
    #[serde(default)]
    pub words: String,
    /// Seconds since 1970.
    pub made: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    /// The clips made before there was a history were already looked for.
    #[serde(default)]
    searched: bool,
    /// The newest last.
    clips: Vec<Past>,
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn now() -> u64 {
    seconds(SystemTime::now())
}

fn read(file: &Path) -> Result<Saved> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::default()),
        // It may be there: starting from nothing would erase it.
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(saved) => Ok(saved),
        Err(e) => {
            let copy = file.with_extension("dañado.json");
            std::fs::rename(file, &copy)?;
            diagnostics::write(&format!(
                "historial dañado, copia en {}: {e}",
                copy.display()
            ));
            Ok(Saved::default())
        }
    }
}

fn change(file: &Path, f: impl FnOnce(&mut Saved)) -> Result<Saved> {
    let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut saved = read(file)?;
    f(&mut saved);
    let extra = saved.clips.len().saturating_sub(KEEP);
    saved.clips.drain(..extra);
    fsx::atomic_write(file, &serde_json::to_vec(&saved)?)?;
    Ok(saved)
}

/// Adds a clip that was just made. Without it the clip is still there, so a failure is
/// only written down.
pub fn add(file: &Path, past: Past) {
    let path = std::path::absolute(&past.path).unwrap_or(past.path);
    let past = Past { path, ..past };
    let added = change(file, |saved| {
        saved.clips.retain(|c| c.path != past.path);
        saved.clips.push(past);
    });
    if let Err(e) = added {
        diagnostics::write(&format!("no se guardó el clip en el historial: {e:#}"));
    }
}

/// Takes a clip out of the list. Its video is not touched.
pub fn forget(file: &Path, clip: &Path) -> Result<()> {
    change(file, |saved| saved.clips.retain(|c| c.path != clip)).map(|_| ())
}

/// The clips, newest first. The first time it also looks for the ones made before, in the
/// folders of the originals and in `others`.
pub fn load(file: &Path, edits: &Path, others: &[PathBuf]) -> Result<Vec<Past>> {
    let saved = {
        let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        read(file)?
    };
    let saved = if saved.searched {
        saved
    } else {
        let found = before(edits, others);
        change(file, |saved| {
            let known: HashSet<PathBuf> = saved.clips.iter().map(|c| c.path.clone()).collect();
            let new = found.into_iter().filter(|c| !known.contains(&c.path));
            saved.clips.extend(new);
            saved.clips.sort_by_key(|c| c.made);
            saved.searched = true;
        })?
    };
    Ok(saved.clips.into_iter().rev().collect())
}

/// Clips with a recipe in the folders where they are usually saved.
fn before(edits: &Path, others: &[PathBuf]) -> Vec<Past> {
    let mut folders: Vec<PathBuf> = recipe::recent(edits, usize::MAX)
        .into_iter()
        .filter_map(|r| Some(r.source.parent()?.join("nexora_clips")))
        .chain(others.iter().cloned())
        .collect();
    folders.sort();
    folders.dedup();
    let inside = |dir: &PathBuf| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.map(|e| e.path()).collect()
    };
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for folder in &folders {
        // Jobs of several videos and streams have a folder for each one.
        let first = inside(folder);
        let deeper: Vec<PathBuf> = first
            .iter()
            .filter(|p| p.is_dir())
            .flat_map(inside)
            .collect();
        for path in first.into_iter().chain(deeper) {
            let is_clip = path.extension().is_some_and(|e| e == "mp4");
            if !is_clip || !seen.insert(path.clone()) {
                continue;
            }
            let Some(recipe) = recipe::of(edits, &path) else {
                continue;
            };
            let made = path
                .metadata()
                .and_then(|m| m.modified())
                .map_or(0, seconds);
            found.push(Past {
                words: recipe.spoken(),
                title: recipe.title,
                source: name(&recipe.source),
                secs: recipe.end - recipe.start,
                score: None,
                note: String::new(),
                made,
                path,
            });
        }
    }
    found
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// "hace 3 días", for a list where the exact time does not matter.
pub fn ago(made: u64, now: u64) -> String {
    let minutes = now.saturating_sub(made) / 60;
    let (hours, days) = (minutes / 60, minutes / 1440);
    let several = |n: u64, one: &str, many: &str| match n {
        1 => format!("hace 1 {one}"),
        n => format!("hace {n} {many}"),
    };
    match (minutes, hours, days) {
        (0..2, ..) => "hace un momento".into(),
        (m, 0, _) => several(m, "minuto", "minutos"),
        (_, h, 0) => several(h, "hora", "horas"),
        (_, _, d @ 0..14) => several(d, "día", "días"),
        (_, _, d @ 14..60) => several(d / 7, "semana", "semanas"),
        (_, _, d) => several(d / 30, "mes", "meses"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::clip::recipe::Recipe;

    fn past(path: &Path, made: u64) -> Past {
        Past {
            path: path.into(),
            title: "Clip".into(),
            source: "directo.mp4".into(),
            secs: 20.0,
            score: Some(70),
            note: String::new(),
            words: "hola".into(),
            made,
        }
    }

    #[test]
    fn it_remembers_new_clips_and_finds_the_old_ones_once() {
        let dir = std::env::temp_dir().join(format!("nexora-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let clips = dir.join("nexora_clips").join("directo");
        let edits = dir.join("edits");
        std::fs::create_dir_all(&clips).unwrap();
        std::fs::create_dir_all(&edits).unwrap();
        let (old, stranger) = (clips.join("01_viejo.mp4"), clips.join("otro.mp4"));
        std::fs::write(&old, b"clip").unwrap();
        std::fs::write(&stranger, b"video").unwrap();
        // The original may be gone: the clip is still there.
        let recipe = Recipe {
            title: "Viejo".into(),
            source: dir.join("directo.mp4"),
            start: 10.0,
            end: 40.0,
            layout: 0,
            camera: 0,
            camera_box: Default::default(),
            quality: 0,
            subtitles: false,
            look: Default::default(),
            segments: Vec::new(),
        };
        crate::video::clip::recipe::save(&edits, &old, recipe).unwrap();

        let file = dir.join("historial.json");
        let new = dir.join("nuevo.mp4");
        add(&file, past(&new, now() + 100));
        let list = load(&file, &edits, &[]).unwrap();
        let paths: Vec<_> = list.iter().map(|c| c.path.clone()).collect();
        assert_eq!(paths, [new.clone(), old.clone()]);
        assert_eq!((list[1].title.as_str(), list[1].secs), ("Viejo", 30.0));

        // What the user takes out does not come back, and its video stays.
        forget(&file, &old).unwrap();
        add(&file, past(&new, now() + 200));
        assert_eq!(load(&file, &edits, &[]).unwrap().len(), 1);
        assert!(old.is_file());

        // A damaged file is kept aside.
        std::fs::write(&file, b"{").unwrap();
        load(&file, &edits, &[]).unwrap();
        assert!(dir.join("historial.dañado.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_time_is_told_in_words() {
        let day = 86_400;
        let at = |secs| ago(1_000_000_000u64 - secs, 1_000_000_000);
        assert_eq!(at(30), "hace un momento");
        assert_eq!(at(5 * 60), "hace 5 minutos");
        assert_eq!(at(3700), "hace 1 hora");
        assert_eq!(at(day + 5), "hace 1 día");
        assert_eq!(at(20 * day), "hace 2 semanas");
        assert_eq!(at(65 * day), "hace 2 meses");
    }
}
