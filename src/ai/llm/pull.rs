//! Model downloads through Ollama, with progress, retries and repair.
//!
//! Ollama keeps one small JSON file per part of an unfinished download
//! (`blobs/<digest>-partial-<n>`). If it is closed or restarted at the wrong moment, one
//! of them can end up empty; from then on every download of that model fails at once with
//! "EOF". [`remove_damaged_downloads`] deletes the leftovers of that download only, so
//! the next attempt starts it again.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use super::Ollama;
use crate::infra::diagnostics;
use crate::infra::process::{check, is_cancelled};

const ATTEMPTS: usize = 5;
/// Time given to Ollama to come back after it was restarted.
const RESTART_WAIT: Duration = Duration::from_secs(30);

/// One line of the `/api/pull` stream.
#[derive(Debug, PartialEq)]
enum Line {
    Progress { done: u64, total: u64 },
    Success,
    Error(String),
    Other,
}

fn parse_line(line: &str) -> Line {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Line::Other;
    };
    if let Some(error) = value["error"].as_str() {
        return Line::Error(error.to_string());
    }
    if value["status"] == "success" {
        return Line::Success;
    }
    match value["total"].as_u64() {
        Some(total) if total > 0 => Line::Progress {
            done: value["completed"].as_u64().unwrap_or(0),
            total,
        },
        _ => Line::Other,
    }
}

/// Errors that trying again cannot fix.
fn is_permanent(error: &str) -> bool {
    let error = error.to_lowercase();
    [
        "file does not exist",
        "not found",
        "newer version",
        "no space",
        "not enough space",
        "invalid model",
        "unauthorized",
    ]
    .iter()
    .any(|text| error.contains(text))
}

impl Ollama {
    /// Downloads a model (several GB); `progress(mb_done, mb_total)` once per MB.
    pub fn pull(
        &self,
        model: &str,
        progress: &dyn Fn(u64, u64),
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let mut attempt = 1;
        loop {
            let error = match self.pull_once(model, progress, cancel) {
                Ok(()) => return Ok(()),
                Err(e) => e,
            };
            let text = format!("{error:#}");
            if is_cancelled(&error) || is_permanent(&text) || attempt == ATTEMPTS {
                return Err(error.context(format!("No se pudo descargar el modelo {model}")));
            }
            diagnostics::write(&format!(
                "descarga de {model}, intento {attempt} de {ATTEMPTS}: {text}"
            ));
            self.wait_until_running(cancel)?;
            if self.is_local()
                && let Some(blobs) = blobs_dir()
            {
                let removed = remove_damaged_downloads(&blobs);
                if removed > 0 {
                    diagnostics::write(&format!(
                        "descarga dañada de Ollama: {removed} archivo(s) parciales eliminados"
                    ));
                }
            }
            attempt += 1;
        }
    }

    fn pull_once(
        &self,
        model: &str,
        progress: &dyn Fn(u64, u64),
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(6 * 3600)))
            // The reason of a failure is in the body, also with a status like 500.
            .http_status_as_error(false)
            .build()
            .into();
        let response = agent
            .post(format!("{}/api/pull", self.base))
            .send_json(json!({ "model": model, "stream": true }))
            .context("Ollama no responde")?;
        let mut last_mb = u64::MAX;
        for line in BufReader::new(response.into_body().into_reader()).lines() {
            check(cancel)?;
            match parse_line(&line.context("Se cortó la conexión con Ollama")?) {
                Line::Success => return Ok(()),
                Line::Error(error) => bail!("Ollama respondió: {error}"),
                Line::Progress { done, total } => {
                    let mb = done / (1024 * 1024);
                    if mb != last_mb {
                        last_mb = mb;
                        progress(mb, total / (1024 * 1024));
                    }
                }
                Line::Other => {}
            }
        }
        Err(anyhow!("Ollama se cerró o se reinició durante la descarga"))
    }

    fn wait_until_running(&self, cancel: Option<&AtomicBool>) -> Result<()> {
        let deadline = Instant::now() + RESTART_WAIT;
        loop {
            check(cancel)?;
            thread::sleep(Duration::from_secs(1));
            if self.is_running() {
                return Ok(());
            }
            if Instant::now() > deadline {
                bail!("Ollama se cerró durante la descarga. Ábrelo y vuelve a intentarlo.");
            }
        }
    }

    /// Whether the server runs on this computer (its files can be repaired here).
    pub fn is_local(&self) -> bool {
        ["//127.0.0.1:", "//localhost:", "//[::1]:"]
            .iter()
            .any(|host| self.base.contains(host))
    }
}

/// `OLLAMA_MODELS`, or Ollama's default folder.
pub fn blobs_dir() -> Option<PathBuf> {
    let models = match std::env::var_os("OLLAMA_MODELS").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
            PathBuf::from(home).join(".ollama").join("models")
        }
    };
    Some(models.join("blobs"))
}

/// Deletes the partial files of every download that has an unreadable part. Finished
/// models and healthy partial downloads are never touched. Returns the files deleted.
fn remove_damaged_downloads(blobs: &Path) -> usize {
    let names: Vec<String> = std::fs::read_dir(blobs)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    // "<digest>-partial-<n>": the JSON description of one part.
    let damaged: BTreeSet<&str> = names
        .iter()
        .filter_map(|name| {
            let (digest, part) = name.split_once("-partial-")?;
            part.parse::<u32>().ok()?;
            let text = std::fs::read(blobs.join(name)).ok()?;
            serde_json::from_slice::<Value>(&text)
                .is_err()
                .then_some(digest)
        })
        .collect();
    names
        .iter()
        .filter(|name| {
            name.split_once("-partial")
                .is_some_and(|(digest, _)| damaged.contains(digest))
        })
        .filter(|name| std::fs::remove_file(blobs.join(name)).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_lines_are_understood() {
        assert_eq!(
            parse_line(r#"{"status":"pulling 2bada","total":100,"completed":40}"#),
            Line::Progress {
                done: 40,
                total: 100
            }
        );
        assert_eq!(parse_line(r#"{"status":"success"}"#), Line::Success);
        assert_eq!(parse_line(r#"{"error":"EOF"}"#), Line::Error("EOF".into()));
        assert_eq!(parse_line(r#"{"status":"pulling manifest"}"#), Line::Other);
    }

    #[test]
    fn only_hopeless_errors_stop_the_retries() {
        assert!(is_permanent("pull model manifest: file does not exist"));
        assert!(!is_permanent("Ollama respondió: EOF"));
    }

    #[test]
    fn only_the_damaged_download_is_removed() {
        let dir = std::env::temp_dir().join(format!("nexora-blobs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let part = br#"{"N":0,"Offset":0,"Size":10,"Completed":0}"#;
        let files: [(&str, &[u8]); 7] = [
            ("sha256-aa-partial", b"data"),
            ("sha256-aa-partial-0", part),
            ("sha256-aa-partial-1", b""),
            ("sha256-bb-partial", b"data"),
            ("sha256-bb-partial-0", part),
            ("sha256-aa", b"finished"),
            ("sha256-cc", b"finished"),
        ];
        for (name, data) in files {
            std::fs::write(dir.join(name), data).unwrap();
        }
        assert_eq!(remove_damaged_downloads(&dir), 3);
        for name in [
            "sha256-bb-partial",
            "sha256-bb-partial-0",
            "sha256-aa",
            "sha256-cc",
        ] {
            assert!(dir.join(name).exists(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
