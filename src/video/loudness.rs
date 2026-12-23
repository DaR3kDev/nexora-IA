//! How loud the audio is, second by second, read from the WAV made for Whisper.

use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{Context, Result};

/// 16 kHz mono, 16 bits: see `media::extract_audio_block`.
const BYTES_PER_SEC: usize = 32_000;
pub const SILENCE: f32 = -90.0;
/// Below this difference (dB) between normal and loud, the audio says nothing: music all
/// the time, or a voice recorded in a studio.
const FLAT: f32 = 4.0;

/// Loudness of each second in dB, whole numbers. One second in memory at a time.
pub fn measure(wav: &Path) -> Result<Vec<f32>> {
    let mut file = BufReader::new(std::fs::File::open(wav)?);
    skip_header(&mut file)?;
    let mut out = Vec::new();
    let mut second = Vec::with_capacity(BYTES_PER_SEC);
    loop {
        second.clear();
        let read = file
            .by_ref()
            .take(BYTES_PER_SEC as u64)
            .read_to_end(&mut second)?;
        // The last bit of a second is not worth measuring.
        if read < BYTES_PER_SEC / 4 {
            return Ok(out);
        }
        let sum: f64 = second
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| (f64::from(i16::from_le_bytes(*b)) / 32768.0).powi(2))
            .sum();
        let power = sum / (read / 2) as f64;
        out.push((10.0 * power.max(1e-9).log10()).round() as f32);
    }
}

/// Leaves the reader where the samples start.
pub fn skip_header(file: &mut impl Read) -> Result<()> {
    let mut head = [0u8; 12];
    file.read_exact(&mut head).context("WAV vacío")?;
    loop {
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk).context("WAV sin audio")?;
        if &chunk[..4] == b"data" {
            return Ok(());
        }
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        std::io::copy(
            &mut file.by_ref().take(u64::from(size)),
            &mut std::io::sink(),
        )?;
    }
}

/// The loudness of a whole video, to compare its parts with.
pub struct Track {
    seconds: Vec<f32>,
    normal: f32,
    loud: f32,
}

impl Track {
    /// `None` if there is nothing to learn from it.
    pub fn new(seconds: Vec<f32>) -> Option<Self> {
        let mut sorted: Vec<f32> = seconds.iter().copied().filter(|s| *s > SILENCE).collect();
        if sorted.len() < 60 {
            return None;
        }
        sorted.sort_by(f32::total_cmp);
        let normal = sorted[sorted.len() / 2];
        let loud = sorted[sorted.len() * 99 / 100];
        (loud - normal >= FLAT).then_some(Self {
            seconds,
            normal,
            loud,
        })
    }

    /// From 0 (as always) to 100 (the loudest of the video), by the five loudest seconds.
    pub fn score(&self, start: f64, end: f64) -> Option<f64> {
        let last = (end.ceil() as usize).min(self.seconds.len());
        let mut part = self.seconds.get(start as usize..last)?.to_vec();
        part.sort_by(|a, b| b.total_cmp(a));
        part.truncate(5);
        if part.is_empty() {
            return None;
        }
        let peak = part.iter().sum::<f32>() / part.len() as f32;
        let share = (peak - self.normal) / (self.loud - self.normal);
        Some(f64::from(share.clamp(0.0, 1.0)) * 100.0)
    }

    /// The loudest instants between two times, in order and apart from each other.
    pub fn peaks(&self, start: f64, end: f64) -> Vec<usize> {
        const MOST: usize = 5;
        const APART: usize = 30;
        let least = self.normal + (self.loud - self.normal) * 0.8;
        let last = (end as usize).min(self.seconds.len());
        let mut found: Vec<usize> = (start as usize..last)
            .filter(|&i| self.seconds[i] >= least)
            .collect();
        found.sort_by(|&a, &b| self.seconds[b].total_cmp(&self.seconds[a]));
        let mut out: Vec<usize> = Vec::new();
        for second in found {
            if out.len() < MOST && out.iter().all(|o| o.abs_diff(second) >= APART) {
                out.push(second);
            }
        }
        out.sort_unstable();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_a_wav() {
        let path = std::env::temp_dir().join(format!("nexora-loud-{}.wav", std::process::id()));
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        bytes.extend([0; 16]);
        // FFmpeg writes a "LIST" chunk before the samples.
        bytes.extend(b"LIST\x02\0\0\0abdata\0\0\0\0");
        for level in [0i16, 3277, 32767] {
            for _ in 0..16_000 {
                bytes.extend(level.to_le_bytes());
            }
        }
        std::fs::write(&path, &bytes).unwrap();
        let measured = measure(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(measured.unwrap(), [-90.0, -20.0, 0.0]);
    }

    #[test]
    fn a_shout_stands_out() {
        let mut seconds = vec![-30.0; 600];
        for s in &mut seconds[300..310] {
            *s = -10.0;
        }
        let track = Track::new(seconds).unwrap();
        assert_eq!(track.score(290.0, 320.0), Some(100.0));
        assert_eq!(track.score(100.0, 130.0), Some(0.0));
        assert_eq!(track.score(900.0, 930.0), None);
        assert_eq!(track.peaks(0.0, 600.0).len(), 1);
        assert!(track.peaks(0.0, 200.0).is_empty());
        // Always the same: nothing to say.
        assert!(Track::new(vec![-20.0; 600]).is_none());
    }
}
