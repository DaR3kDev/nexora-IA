//! Filesystem primitives.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};

/// Writes a file atomically: a temporary file next to it, then a rename. A crash never
/// leaves a half-written settings file or report.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("No se pudo crear {}", dir.display()))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    {
        let mut file = std::fs::File::create(&tmp)
            .with_context(|| format!("No se pudo escribir {}", tmp.display()))?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    replace(&tmp, path).with_context(|| format!("No se pudo reemplazar {}", path.display()))
}

/// Windows refuses to replace a file while another program (an antivirus, a backup) reads
/// it, which lasts an instant.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && tries < 40 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

/// Pretty JSON with a trailing newline.
pub fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    atomic_write(path, text.as_bytes())
}

/// Deletes the oldest `.json` files of a folder beyond `keep`.
pub fn keep_newest(dir: &Path, keep: usize) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, path) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(path);
    }
}

/// Temporary folder removed on drop (unless `keep`).
pub struct TempDir {
    pub path: std::path::PathBuf,
    pub keep: bool,
}

impl TempDir {
    pub fn new(parent: &Path, keep: bool) -> Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        let path = parent.join(format!("run-{}-{stamp}-{count}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path, keep })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// The same path or, if there is already a file, "name_2.mp4", "name_3.mp4"…
pub fn free_path(path: &Path) -> std::path::PathBuf {
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, extension) = (part(path.file_stem()), part(path.extension()));
    let mut free = path.to_path_buf();
    let mut n = 2;
    while free.exists() {
        free = path.with_file_name(format!("{stem}_{n}.{extension}"));
        n += 1;
    }
    free
}

/// Safe file name on Windows, macOS and Linux (at most 40 characters).
pub fn sanitize_file_name(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| {
            !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join("_");
    let short: String = joined.chars().take(40).collect();
    let short = short.trim_end_matches(['.', '_']).to_string();
    if short.is_empty() {
        "clip".into()
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn waits_for_a_program_that_is_reading_the_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("nexora-busy-{}", std::process::id()));
        std::fs::write(&path, "viejo").unwrap();
        // Lets others read and write, but not replace it.
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        assert!(std::fs::rename(&path, path.with_extension("x")).is_err());
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(reader);
        });
        atomic_write(&path, b"nuevo").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"nuevo");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_new_file_never_replaces_another() {
        let dir = std::env::temp_dir().join(format!("nexora-free-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("01_v1.5_Oso.mp4");
        assert_eq!(free_path(&path), path);
        std::fs::write(&path, b"x").unwrap();
        let second = dir.join("01_v1.5_Oso_2.mp4");
        assert_eq!(free_path(&path), second);
        std::fs::write(&second, b"x").unwrap();
        assert_eq!(free_path(&path), dir.join("01_v1.5_Oso_3.mp4"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_names() {
        assert_eq!(
            sanitize_file_name("Persecución: ¿caos? al volante"),
            "Persecución_¿caos_al_volante"
        );
        assert_eq!(sanitize_file_name("  ***  "), "clip");
        assert_eq!(sanitize_file_name(&"a".repeat(80)).chars().count(), 40);
    }
}
