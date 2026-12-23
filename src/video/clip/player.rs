//! Plays a [`Composition`] for the preview. FFmpeg decodes, resizes and mixes; this only
//! hands over its frames at the right time and sends its sound to the speakers.
//!
//! One frame and a second of sound at most are in memory, however long the video is.

use std::io::Read;
use std::num::NonZero;
use std::path::Path;
use std::process::{Child, ChildStdout, Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::infra::{diagnostics, fsx::TempDir, home};
use crate::video::clip::compose::{Composition, PREVIEW_FPS, PREVIEW_RATE};

/// A picture in BGRA, 4 bytes per pixel.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

pub enum Event {
    /// The picture asked for with [`Player::show`].
    Still(Frame),
    /// A frame while playing, with its time in seconds from the start of the clip.
    Playing(Frame, f64),
    Ended,
    Failed(String),
}

enum Command {
    Show(Composition, f64),
    Play(Composition, f64),
}

/// Handle to the playing thread. The newest order replaces the ones before it.
pub struct Player {
    tx: Sender<Command>,
}

impl Player {
    pub fn new(emit: impl Fn(Event) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || work(&rx, &emit));
        Self { tx }
    }

    /// Stops and shows the picture at `at` seconds.
    pub fn show(&self, composition: Composition, at: f64) {
        let _ = self.tx.send(Command::Show(composition, at));
    }

    pub fn play(&self, composition: Composition, at: f64) {
        let _ = self.tx.send(Command::Play(composition, at));
    }
}

fn work(rx: &Receiver<Command>, emit: &dyn Fn(Event)) {
    let mut next = None;
    loop {
        let Some(mut command) = next.take().or_else(|| rx.recv().ok()) else {
            return;
        };
        while let Ok(newer) = rx.try_recv() {
            command = newer;
        }
        let result = match command {
            Command::Show(c, at) => show(&c, at, emit).map(|()| None),
            Command::Play(c, at) => play(&c, at, rx, emit),
        };
        match result {
            Ok(command) => next = command,
            Err(e) => {
                diagnostics::write(&format!("vista previa: {e:#}"));
                emit(Event::Failed(format!("{e:#}")));
            }
        }
    }
}

/// An FFmpeg that is stopped when it is no longer needed.
struct Running(Child);

impl Running {
    fn start(mut cmd: Process, errors: &Path) -> Result<(Self, ChildStdout)> {
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(errors)?)
            .spawn()
            .context("No se pudo iniciar FFmpeg")?;
        let out = child.stdout.take().context("FFmpeg sin salida")?;
        Ok((Self(child), out))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn read_frame(out: &mut impl Read, (width, height): (u32, u32)) -> Option<Frame> {
    let mut bgra = vec![0; width as usize * height as usize * 4];
    out.read_exact(&mut bgra).ok()?;
    Some(Frame {
        width,
        height,
        bgra,
    })
}

fn no_picture(errors: &Path) -> anyhow::Error {
    let detail = std::fs::read_to_string(errors).unwrap_or_default();
    match detail.lines().last().map(str::trim) {
        Some(line) if !line.is_empty() => anyhow::anyhow!("No se pudo mostrar el video: {line}"),
        _ => anyhow::anyhow!("No se pudo mostrar el video en ese punto."),
    }
}

fn show(c: &Composition, at: f64, emit: &dyn Fn(Event)) -> Result<()> {
    emit(Event::Still(still(c, at)?));
    Ok(())
}

/// The picture at `at` seconds.
pub fn still(c: &Composition, at: f64) -> Result<Frame> {
    let temp = TempDir::new(&home::temp_dir(), false)?;
    let errors = temp.path.join("video.txt");
    // The last frame of a file may begin a little before its end.
    for back in [0.1, 0.6] {
        let from = at.min(c.length() - back).max(0.0);
        let (_ffmpeg, mut out) = Running::start(c.preview_video(from, true, &temp.path)?, &errors)?;
        if let Some(frame) = read_frame(&mut out, c.preview_size()) {
            return Ok(frame);
        }
    }
    bail!(no_picture(&errors))
}

/// Plays until the end or until another order arrives, which is returned.
fn play(
    c: &Composition,
    at: f64,
    rx: &Receiver<Command>,
    emit: &dyn Fn(Event),
) -> Result<Option<Command>> {
    let temp = TempDir::new(&home::temp_dir(), false)?;
    let errors = temp.path.join("video.txt");
    let (_ffmpeg, mut out) = Running::start(c.preview_video(at, false, &temp.path)?, &errors)?;
    // Without speakers the video still plays.
    let sound = Sound::open(c, at, &temp.path.join("audio.txt"))
        .inspect_err(|e| diagnostics::write(&format!("vista previa sin sonido: {e:#}")))
        .ok();

    let size = c.preview_size();
    let mut frame = Some(read_frame(&mut out, size).ok_or_else(|| no_picture(&errors))?);
    if let Some(sound) = &sound {
        sound.go.store(true, Ordering::Relaxed);
    }
    let started = Instant::now();
    let mut count = 0u32;
    while let Some(current) = frame {
        let time = count as f64 / PREVIEW_FPS as f64;
        let due = Duration::from_secs_f64(time);
        let late = started.elapsed().saturating_sub(due);
        match rx.recv_timeout(due.saturating_sub(started.elapsed())) {
            Ok(command) => return Ok(Some(command)),
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) => {}
        }
        // A slow computer skips frames to stay with the sound, but never freezes.
        if late < Duration::from_millis(120) || count.is_multiple_of(8) {
            emit(Event::Playing(current, at + time));
        }
        count += 1;
        frame = read_frame(&mut out, size);
    }
    emit(Event::Ended);
    Ok(None)
}

struct Sound {
    /// Silent until the first picture is ready.
    go: Arc<AtomicBool>,
    _device: rodio::MixerDeviceSink,
    _ffmpeg: Running,
}

impl Sound {
    fn open(c: &Composition, at: f64, errors: &Path) -> Result<Self> {
        let mut device = rodio::DeviceSinkBuilder::open_default_sink()?;
        device.log_on_drop(false);
        let (ffmpeg, mut out) = Running::start(c.preview_audio(at)?, errors)?;
        // 20 blocks of 50 ms: FFmpeg waits when they are full.
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(20);
        thread::spawn(move || {
            let mut block = vec![0; PREVIEW_RATE as usize / 20 * 4];
            while out.read_exact(&mut block).is_ok() && tx.send(block.clone()).is_ok() {}
        });
        let go = Arc::new(AtomicBool::new(false));
        device.mixer().add(Samples {
            rx,
            go: go.clone(),
            block: Vec::new(),
            next: 0,
            silence: 0,
        });
        Ok(Self {
            go,
            _device: device,
            _ffmpeg: ffmpeg,
        })
    }
}

/// FFmpeg's stereo samples. Never waits: that would block the system's sound thread.
struct Samples {
    rx: Receiver<Vec<u8>>,
    go: Arc<AtomicBool>,
    block: Vec<u8>,
    next: usize,
    /// Silent samples left to send; always whole left-right pairs.
    silence: u8,
}

impl Iterator for Samples {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.silence > 0 {
            self.silence -= 1;
            return Some(0.0);
        }
        if self.next >= self.block.len() {
            let received = if self.go.load(Ordering::Relaxed) {
                self.rx.try_recv()
            } else {
                Err(TryRecvError::Empty)
            };
            match received {
                Ok(block) => (self.block, self.next) = (block, 0),
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {
                    self.silence = 1;
                    return Some(0.0);
                }
            }
        }
        let bytes = [*self.block.get(self.next)?, *self.block.get(self.next + 1)?];
        self.next += 2;
        Some(i16::from_le_bytes(bytes) as f32 / 32768.0)
    }
}

impl rodio::Source for Samples {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        const { NonZero::new(2).unwrap() }
    }

    fn sample_rate(&self) -> NonZero<u32> {
        const { NonZero::new(PREVIEW_RATE).unwrap() }
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_never_swaps_left_and_right() {
        let (tx, rx) = mpsc::sync_channel(2);
        let go = Arc::new(AtomicBool::new(false));
        let mut samples = Samples {
            rx,
            go: go.clone(),
            block: Vec::new(),
            next: 0,
            silence: 0,
        };
        // Left = 0.5, right = 0.
        tx.send(vec![0, 0x40, 0, 0]).unwrap();
        assert_eq!(samples.next(), Some(0.0));
        go.store(true, Ordering::Relaxed);
        let heard: Vec<f32> = samples.by_ref().take(3).collect();
        assert_eq!(heard, [0.0, 0.5, 0.0]);
        drop(tx);
        assert_eq!(samples.next(), None);
    }

    /// With real files: `NEXORA_TEST_DIR` holds `video.mp4`, `musica.mp3` and `logo.png`.
    #[test]
    #[ignore = "needs FFmpeg and real files"]
    fn real_video_plays_on_time_and_exports_in_every_format() {
        use crate::video::clip::compose::Picture;
        use crate::video::clip::editor::Layout;
        use crate::video::media::{self, encoder};
        use crate::video::subtitles::Cue;
        let dir = std::path::PathBuf::from(std::env::var_os("NEXORA_TEST_DIR").unwrap());
        let mut c = Composition {
            source: dir.join("video.mp4"),
            frame: media::frame_size(&dir.join("video.mp4")).unwrap(),
            has_audio: true,
            start: 5.0,
            end: 9.0,
            layout: Layout::Original,
            quality: Default::default(),
            screen: (1280, 720),
            cues: vec![Cue {
                start: 5.0,
                end: 9.0,
                text: "¡Texto corregido, señor!".into(),
                words: Vec::new(),
            }],
            text_size: 2,
            text_position: 0,
            look: Default::default(),
            voice: 1.0,
            music: Some((dir.join("musica.mp3"), 0.4)),
            picture: Some(Picture {
                path: dir.join("logo.png"),
                place: 1,
                width: 0.25,
            }),
        };
        let (tx, rx) = mpsc::channel();
        let player = Player::new(move |event| tx.send(event).unwrap());
        player.play(c.clone(), 1.0);
        let (mut frames, mut first) = (0, None);
        loop {
            match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
                Event::Playing(..) => {
                    first.get_or_insert_with(Instant::now);
                    frames += 1;
                }
                Event::Ended => break,
                Event::Failed(e) => panic!("{e}"),
                Event::Still(_) => unreachable!(),
            }
        }
        let took = first.unwrap().elapsed().as_secs_f64();
        assert!((2.7..3.4).contains(&took), "{took} s, {frames} frames");
        assert!(frames > 60, "{frames} frames");

        let started = Instant::now();
        player.show(c.clone(), 2.0);
        assert!(matches!(rx.recv().unwrap(), Event::Still(_)));
        println!("picture in {:?}", started.elapsed());

        let enc = encoder::EncoderConfig {
            encoder: encoder::Encoder::Software,
            x264_preset: "veryfast",
            threads: 0,
        };
        for index in 0..4 {
            c.layout = Layout::from_index(index, 1);
            let out = dir.join(format!("salida_{index}.mp4"));
            c.export(&enc, &out, &dir, None).unwrap();
            let length = media::duration_secs(&out).unwrap();
            assert!((length - 4.0).abs() < 0.15, "{length}");
            assert!(media::has_audio(&out));
        }
    }
}
