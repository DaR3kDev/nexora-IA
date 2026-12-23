//! Local speech-to-text with whisper.cpp (`whisper-cli`).
//!
//! whisper.cpp runs on CUDA (NVIDIA), Vulkan (AMD, Intel, NVIDIA), ROCm/HIP (AMD),
//! Metal (Apple) and plain CPU (AVX2/NEON): the build the user installs decides the
//! backend, and we retry on CPU (`-ng`) if the GPU path fails. It runs as a separate
//! process per audio block, so the model's memory is freed between blocks and is never
//! resident at the same time as the LLM.

pub mod models;
pub mod vulkan;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::infra::process::{self, command, is_cancelled, run_lines};

/// Start, end and text of a phrase, as soon as it is heard.
pub type Hearing<'a> = &'a dyn Fn(f64, f64, &str);

/// One transcribed segment, with absolute times in seconds.
/// Keys are those of `resumen_ia.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    #[serde(rename = "inicio")]
    pub start: f64,
    #[serde(rename = "fin")]
    pub end: f64,
    #[serde(rename = "texto")]
    pub text: String,
    /// When each word of `text` begins; empty if it is not known.
    #[serde(rename = "palabras", default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<f64>,
    /// Said by the game or a film, not by the streamer.
    #[serde(rename = "juego", default, skip_serializing_if = "std::ops::Not::not")]
    pub game: bool,
}

pub const BINARY_NAMES: &[&str] = &["whisper-cli", "whisper-cpp", "whisper"];

pub fn locate() -> Option<PathBuf> {
    process::find_any(BINARY_NAMES)
}

pub struct Whisper {
    exe: PathBuf,
    /// The one that uses a card through Vulkan, instead of `exe`.
    vulkan: Option<PathBuf>,
    model: PathBuf,
    language: String,
    threads: usize,
    use_gpu: AtomicBool,
    /// Whether it says when each word is spoken.
    times_words: AtomicBool,
    /// Model that tells voice from silence, and whether it works here.
    silence: Option<PathBuf>,
    skips_silence: AtomicBool,
}

/// Name by which whisper.cpp knows where a model pays attention, which is what tells when
/// a word is spoken: "ggml-large-v3-turbo-q5_0.bin" is "large.v3.turbo".
fn alignment(model: &Path) -> Option<String> {
    let name = model.file_stem()?.to_str()?.strip_prefix("ggml-")?;
    let name = name.split("-q").next()?.replace('-', ".");
    ["tiny", "base", "small", "medium", "large"]
        .iter()
        .any(|known| name.starts_with(known))
        .then_some(name)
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
            vulkan: None,
            model,
            language: language.to_string(),
            threads: threads.max(1),
            use_gpu: AtomicBool::new(use_gpu),
            times_words: AtomicBool::new(true),
            silence: None,
            skips_silence: AtomicBool::new(false),
        })
    }

    /// Listens only where somebody talks, with this model.
    pub fn skipping_silence(mut self, model: PathBuf) -> Self {
        self.silence = Some(model);
        self.skips_silence.store(true, Ordering::Relaxed);
        self
    }

    pub fn skips_silence(&self) -> bool {
        self.skips_silence.load(Ordering::Relaxed)
    }

    pub fn uses_gpu(&self) -> bool {
        self.use_gpu.load(Ordering::Relaxed)
    }

    /// Uses the card through Vulkan. Without it, the processor transcribes.
    pub fn with_vulkan(mut self) -> Self {
        match vulkan::prepare(&self.exe) {
            Ok(exe) => self.vulkan = Some(exe),
            Err(e) => {
                crate::infra::diagnostics::write(&format!("whisper sin Vulkan: {e:#}"));
                self.use_gpu.store(false, Ordering::Relaxed);
            }
        }
        self
    }

    /// The card is still to be compared with the processor on this computer.
    pub fn needs_trial(&self) -> bool {
        self.vulkan.is_some() && self.uses_gpu() && !vulkan::is_proven(&self.exe)
    }

    /// Transcribes a short WAV with both and stays with the best one. Returns how many
    /// times faster the card is, or `None` if it is not used.
    pub fn try_card(&self, wav: &Path, cancel: Option<&AtomicBool>) -> Result<Option<f64>> {
        let out_base = wav.with_extension("");
        let hear = |gpu: bool| -> Result<(f64, String)> {
            let started = Instant::now();
            self.run_once(wav, &out_base, gpu, cancel, &|_, _, _| {})?;
            let secs = started.elapsed().as_secs_f64();
            let json = out_base.with_extension("json");
            let bytes = std::fs::read(&json)?;
            let _ = std::fs::remove_file(&json);
            let said = parse_output(&String::from_utf8_lossy(&bytes), 0.0, false)?;
            let text: Vec<String> = said.into_iter().map(|s| s.text).collect();
            Ok((secs, text.join(" ")))
        };
        // The first time the card prepares its programs, which is not the usual time.
        let card = hear(true).and_then(|_| hear(true));
        let card = match card {
            Err(e) if is_cancelled(&e) => return Err(e),
            Err(e) => {
                crate::infra::diagnostics::write(&format!("la gráfica no pudo transcribir: {e:#}"));
                None
            }
            Ok(heard) => Some(heard),
        };
        let gain = match card {
            None => None,
            Some((secs, text)) => {
                let (slow, reference) = match hear(false) {
                    Ok(heard) => heard,
                    Err(e) if is_cancelled(&e) => return Err(e),
                    // Nothing to compare with: the usual way has its own second chances.
                    Err(e) => {
                        crate::infra::diagnostics::write(&format!("prueba de Vulkan: {e:#}"));
                        self.use_gpu.store(false, Ordering::Relaxed);
                        return Ok(None);
                    }
                };
                let same = vulkan::agree(&text, &reference);
                crate::infra::diagnostics::write(&format!(
                    "prueba de Vulkan: gráfica {secs:.1} s, procesador {slow:.1} s, mismo texto: {same:?}"
                ));
                let gain = slow / secs.max(0.01);
                match same {
                    // Silence: it is compared again with the next video.
                    None => {
                        self.use_gpu.store(false, Ordering::Relaxed);
                        return Ok(None);
                    }
                    Some(same) => (same && gain > 1.2).then_some(gain),
                }
            }
        };
        vulkan::remember(&self.exe, gain.is_some());
        if gain.is_none() {
            self.use_gpu.store(false, Ordering::Relaxed);
        }
        Ok(gain)
    }

    fn run_once(
        &self,
        wav: &Path,
        out_base: &Path,
        gpu: bool,
        cancel: Option<&AtomicBool>,
        heard: Hearing,
    ) -> Result<()> {
        let exe = self.vulkan.as_ref().filter(|_| gpu).unwrap_or(&self.exe);
        let mut cmd = command(exe);
        cmd.env(vulkan::SAFE.0, vulkan::SAFE.1);
        cmd.arg("-m").arg(&self.model).arg("-f").arg(wav);
        cmd.args([
            "-l",
            &self.language,
            "-t",
            &self.threads.to_string(),
            "-bs",
            "5",
            "-np",
            "-ojf",
            "-of",
        ]);
        cmd.arg(out_base);
        if self.times_words.load(Ordering::Relaxed)
            && let Some(name) = alignment(&self.model)
        {
            // It cannot be known with flash attention.
            cmd.args(["-nfa", "-dtw", &name]);
        }
        if self.skips_silence()
            && let Some(model) = &self.silence
        {
            // Only long pauses: cutting the short ones moves the words from their place.
            cmd.args(["--vad", "-vp", "200", "-vsd", "1500", "-vm"]);
            cmd.arg(model);
        }
        if !gpu {
            cmd.arg("-ng");
        }
        run_lines(cmd, "whisper-cli", cancel, &|line| {
            if let Some((start, end, text)) = spoken_line(line) {
                heard(start, end, text);
            }
        })?;
        // An old whisper.cpp that does not know an option only shows its help.
        if !out_base.with_extension("json").is_file() {
            bail!("whisper-cli no generó la transcripción");
        }
        Ok(())
    }

    /// The language of each WAV, all with the model loaded once.
    pub fn languages(&self, wavs: &[PathBuf], cancel: Option<&AtomicBool>) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Answer {
            result: Found,
        }
        #[derive(Deserialize)]
        struct Found {
            language: String,
        }
        if wavs.is_empty() {
            return Ok(Vec::new());
        }
        let gpu = self.uses_gpu();
        let exe = self.vulkan.as_ref().filter(|_| gpu).unwrap_or(&self.exe);
        let mut cmd = command(exe);
        cmd.env(vulkan::SAFE.0, vulkan::SAFE.1);
        cmd.arg("-m").arg(&self.model);
        cmd.args(["-l", "auto", "-dl", "-np", "-oj", "-t"]);
        cmd.arg(self.threads.to_string());
        if !gpu {
            cmd.arg("-ng");
        }
        cmd.args(wavs);
        process::run(cmd, "whisper-cli (idioma)", cancel, false)?;
        wavs.iter()
            .map(|wav| {
                let mut json = wav.clone().into_os_string();
                json.push(".json");
                let bytes = std::fs::read(&json).context("whisper-cli no dijo el idioma")?;
                let answer: Answer = serde_json::from_slice(&bytes)?;
                Ok(answer.result.language)
            })
            .collect()
    }

    /// Transcribes a WAV block; `offset` turns block times into absolute video times. Each
    /// phrase goes to `heard` meanwhile; if something fails, a stretch may be heard twice.
    pub fn transcribe(
        &self,
        wav: &Path,
        offset: f64,
        cancel: Option<&AtomicBool>,
        heard: Hearing,
    ) -> Result<Vec<Segment>> {
        let heard = |start: f64, end: f64, text: &str| heard(offset + start, offset + end, text);
        let out_base = wav.with_extension("");
        let json = out_base.with_extension("json");
        let _ = std::fs::remove_file(&json);

        // What may fail on some computer is left out one by one, for the rest of the job.
        while let Err(e) = self.run_once(wav, &out_base, self.uses_gpu(), cancel, &heard) {
            if is_cancelled(&e) {
                return Err(e);
            }
            let without = if self.skips_silence.swap(false, Ordering::Relaxed) {
                "saltar los silencios"
            } else if self.times_words.swap(false, Ordering::Relaxed) {
                "el tiempo de cada palabra"
            } else if self.use_gpu.swap(false, Ordering::Relaxed) {
                // It was the card, not the others.
                self.times_words.store(true, Ordering::Relaxed);
                self.skips_silence
                    .store(self.silence.is_some(), Ordering::Relaxed);
                "la gráfica"
            } else {
                return Err(e);
            };
            crate::infra::diagnostics::write(&format!(
                "whisper falló, se reintenta sin {without}: {e:#}"
            ));
        }

        let bytes = std::fs::read(&json)
            .with_context(|| format!("whisper-cli no generó {}", json.display()))?;
        let _ = std::fs::remove_file(&json);
        // whisper.cpp may split a multi-byte character between tokens.
        parse_output(
            &String::from_utf8_lossy(&bytes),
            offset,
            self.skips_silence(),
        )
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
    #[serde(default)]
    tokens: Vec<Token>,
}

#[derive(Deserialize)]
struct Token {
    text: String,
    #[serde(default)]
    offsets: Offsets,
    /// Hundredths of a second; negative if it is not known.
    #[serde(default = "unknown")]
    t_dtw: f64,
}

fn unknown() -> f64 {
    -1.0
}

#[derive(Default, Clone, Copy, Deserialize)]
struct Offsets {
    from: f64,
    to: f64,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A word is shown a little before it is heard.
const LEAD: f64 = 0.08;

/// Without the silences, whisper.cpp counts the time of the words as if the voices were one
/// after another. How much later they are in the video, in hundredths of a second; `None`
/// if a pause was taken out in the middle of the phrase, since it is not known where.
fn removed(item: &Item) -> Option<f64> {
    const EXACT: f64 = 300.0;
    let first = item.tokens.iter().find(|t| !t.text.starts_with("[_"))?;
    let (from, to) = (first.offsets.from, item.tokens.last()?.offsets.to);
    let pause = (item.offsets.to - item.offsets.from) - (to - from);
    (pause.abs() <= EXACT).then_some((item.offsets.from - from) / 10.0)
}

/// When each word begins; empty unless it is known for all of them.
fn word_starts(tokens: &[Token], words: usize, later: f64, offset: f64) -> Vec<f64> {
    let mut starts: Vec<f64> = Vec::new();
    for token in tokens.iter().filter(|t| !t.text.starts_with("[_")) {
        // A word may take several tokens: the first one begins with a space.
        if starts.is_empty() || token.text.starts_with(' ') {
            if token.t_dtw < 0.0 {
                return Vec::new();
            }
            let start = ((token.t_dtw + later) / 100.0 - LEAD).max(0.0) + offset;
            let last = starts.last().copied().unwrap_or(0.0);
            starts.push(round2(start.max(last)));
        }
    }
    if starts.len() == words {
        starts
    } else {
        Vec::new()
    }
}

/// `joined`: transcribed without the silences.
pub fn parse_output(json: &str, offset: f64, joined: bool) -> Result<Vec<Segment>> {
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
            let later = if joined { removed(&item) } else { Some(0.0) };
            (!text.is_empty() && !marker).then(|| Segment {
                start: round2(item.offsets.from / 1000.0 + offset),
                end: round2(item.offsets.to / 1000.0 + offset),
                text: text.to_string(),
                words: later.map_or(Vec::new(), |later| {
                    word_starts(&item.tokens, text.split_whitespace().count(), later, offset)
                }),
                game: false,
            })
        })
        .collect())
}

/// "[00:01:02.500 --> 00:01:05.000]   Hola" as seconds and text.
fn spoken_line(line: &str) -> Option<(f64, f64, &str)> {
    let seconds = |time: &str| {
        time.split(':').try_fold(0.0, |sum, part| {
            part.trim().parse::<f64>().ok().map(|n| sum * 60.0 + n)
        })
    };
    let (times, text) = line.strip_prefix('[')?.split_once(']')?;
    let (start, end) = times.split_once("-->")?;
    Some((seconds(start)?, seconds(end)?, text.trim()))
}

#[cfg(test)]
#[test]
fn a_phrase_is_read_as_it_is_written() {
    assert_eq!(
        spoken_line("[00:01:02.500 --> 01:01:05.000]   Hola, ¿qué tal?"),
        Some((62.5, 3665.0, "Hola, ¿qué tal?"))
    );
    assert_eq!(spoken_line(""), None);
    assert_eq!(spoken_line("[música]"), None);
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
        let segs = parse_output(json, 600.0, false).unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!(
            segs[0],
            Segment {
                start: 600.0,
                end: 603.12,
                text: "Hola a todos".into(),
                ..Default::default()
            }
        );
        assert_eq!(segs[1].start, 605.0);
    }

    #[test]
    fn knows_when_each_word_is_spoken() {
        let json = r#"{"transcription":[{"offsets":{"from":6200,"to":12400},"text":" No tengo radio,","tokens":[
              {"text":"[_BEG_]","t_dtw":-1},{"text":" No","t_dtw":1054},{"text":" ten","t_dtw":1096},
              {"text":"go","t_dtw":1100},{"text":" radio","t_dtw":1128},{"text":",","t_dtw":1132}]}]}"#;
        let segs = parse_output(json, 600.0, false).unwrap();
        assert_eq!(segs[0].words, [610.46, 610.88, 611.2]);
        let unknown = parse_output(&json.replace("1096", "-1"), 0.0, false).unwrap();
        assert!(unknown[0].words.is_empty());
    }

    #[test]
    fn words_go_back_to_their_place_when_silences_are_skipped() {
        // As whisper.cpp writes it: the phrase in the time of the video, its words not.
        let json = r#"{"transcription":[{"offsets":{"from":177190,"to":178650},"text":" Ah, pero","tokens":[
              {"text":"[_BEG_]","offsets":{"from":113400,"to":113400},"t_dtw":-1},
              {"text":" Ah","offsets":{"from":113440,"to":113500},"t_dtw":11368},
              {"text":",","offsets":{"from":113500,"to":113550},"t_dtw":11384},
              {"text":" pero","offsets":{"from":113560,"to":113810},"t_dtw":11398},
              {"text":"[_TT_101]","offsets":{"from":114900,"to":114900},"t_dtw":-1}]}]}"#;
        let segs = parse_output(json, 600.0, true).unwrap();
        assert_eq!(segs[0].words, [777.35, 777.65]);
        // A pause was cut inside the phrase.
        let longer = json.replace("178650", "181650");
        assert!(
            parse_output(&longer, 0.0, true).unwrap()[0]
                .words
                .is_empty()
        );
    }

    #[test]
    fn the_model_is_named_as_whisper_expects() {
        let name = |file: &str| alignment(Path::new(file));
        assert_eq!(
            name("ggml-large-v3-turbo-q5_0.bin").as_deref(),
            Some("large.v3.turbo")
        );
        assert_eq!(name("ggml-small-q5_1.bin").as_deref(), Some("small"));
        assert_eq!(name("mio.bin"), None);
    }
}
