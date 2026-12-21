//! Local speech-to-text with whisper.cpp (`whisper-cli`).
//!
//! whisper.cpp runs on CUDA (NVIDIA), Vulkan (AMD, Intel, NVIDIA), ROCm/HIP (AMD),
//! Metal (Apple) and plain CPU (AVX2/NEON): the build the user installs decides the
//! backend, and we retry on CPU (`-ng`) if the GPU path fails. It runs as a separate
//! process per audio block, so the model's memory is freed between blocks and is never
//! resident at the same time as the LLM.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};

use crate::infra::process::{self, command, is_cancelled, run};

/// One transcribed segment, with absolute times in seconds.
/// Keys are those of `resumen_ia.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    #[serde(rename = "inicio")]
    pub start: f64,
    #[serde(rename = "fin")]
    pub end: f64,
    #[serde(rename = "texto")]
    pub text: String,
}

pub const BINARY_NAMES: &[&str] = &["whisper-cli", "whisper-cpp", "whisper"];

pub fn locate() -> Option<PathBuf> {
    process::find_any(BINARY_NAMES)
}

pub struct Whisper {
    exe: PathBuf,
    model: PathBuf,
    language: String,
    threads: usize,
    use_gpu: AtomicBool,
}

impl Whisper {
    pub fn new(model: PathBuf, language: &str, threads: usize, use_gpu: bool) -> Result<Self> {
        let exe = locate().ok_or_else(|| {
            anyhow!("No se encontró whisper.cpp ('whisper-cli'). Instálalo (ver README) o colócalo en la carpeta bin junto al programa.")
        })?;
        if !model.is_file() {
            return Err(anyhow!("Falta el modelo de Whisper: {}", model.display()));
        }
        Ok(Self {
            exe,
            model,
            language: language.to_string(),
            threads: threads.max(1),
            use_gpu: AtomicBool::new(use_gpu),
        })
    }

    pub fn uses_gpu(&self) -> bool {
        self.use_gpu.load(Ordering::Relaxed)
    }

    fn run_once(
        &self,
        wav: &Path,
        out_base: &Path,
        gpu: bool,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let mut cmd = command(&self.exe);
        cmd.arg("-m").arg(&self.model).arg("-f").arg(wav);
        cmd.args([
            "-l",
            &self.language,
            "-t",
            &self.threads.to_string(),
            "-bs",
            "5",
            "-np",
            "-oj",
            "-of",
        ]);
        cmd.arg(out_base);
        if !gpu {
            cmd.arg("-ng");
        }
        run(cmd, "whisper-cli", cancel, false).map(|_| ())
    }

    /// Transcribes a WAV block; `offset` turns block times into absolute video times.
    pub fn transcribe(
        &self,
        wav: &Path,
        offset: f64,
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<Segment>> {
        let out_base = wav.with_extension("");
        let json = out_base.with_extension("json");
        let _ = std::fs::remove_file(&json);

        let gpu = self.uses_gpu();
        match self.run_once(wav, &out_base, gpu, cancel) {
            Ok(()) => {}
            Err(e) if is_cancelled(&e) => return Err(e),
            Err(e) if gpu => {
                crate::infra::diagnostics::write(&format!(
                    "whisper con GPU falló, reintentando en CPU: {e:#}"
                ));
                self.use_gpu.store(false, Ordering::Relaxed);
                self.run_once(wav, &out_base, false, cancel)?;
            }
            Err(e) => return Err(e),
        }

        let bytes = std::fs::read(&json)
            .with_context(|| format!("whisper-cli no generó {}", json.display()))?;
        let _ = std::fs::remove_file(&json);
        // whisper.cpp may split a multi-byte character between tokens.
        parse_output(&String::from_utf8_lossy(&bytes), offset)
    }
}

#[derive(Deserialize)]
struct Output {
    transcription: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    offsets: Offsets,
    text: String,
}

#[derive(Deserialize)]
struct Offsets {
    from: f64,
    to: f64,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub fn parse_output(json: &str, offset: f64) -> Result<Vec<Segment>> {
    let output: Output =
        serde_json::from_str(json).context("Salida JSON de whisper-cli inválida")?;
    Ok(output
        .transcription
        .into_iter()
        .filter_map(|item| {
            let text = item.text.trim();
            // Skip empty lines and non-speech markers like "[Música]" or "(risas)".
            let marker = (text.starts_with('[') && text.ends_with(']'))
                || (text.starts_with('(') && text.ends_with(')'));
            (!text.is_empty() && !marker).then(|| Segment {
                start: round2(item.offsets.from / 1000.0 + offset),
                end: round2(item.offsets.to / 1000.0 + offset),
                text: text.to_string(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_whisper_cli_json() {
        let json = r#"{"systeminfo":"","model":{},"params":{},"result":{"language":"es"},
            "transcription":[
              {"timestamps":{"from":"00:00:00,000","to":"00:00:03,120"},"offsets":{"from":0,"to":3120},"text":" Hola a todos"},
              {"timestamps":{"from":"00:00:03,120","to":"00:00:05,000"},"offsets":{"from":3120,"to":5000},"text":" [Música]"},
              {"timestamps":{"from":"00:00:05,000","to":"00:00:07,500"},"offsets":{"from":5000,"to":7500},"text":" vamos allá"}
            ]}"#;
        let segs = parse_output(json, 600.0).unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!(
            segs[0],
            Segment {
                start: 600.0,
                end: 603.12,
                text: "Hola a todos".into()
            }
        );
        assert_eq!(segs[1].start, 605.0);
    }
}
