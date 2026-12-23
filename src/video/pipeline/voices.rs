//! Which phrases are not the streamer's but the game's. Whisper writes everything in the
//! language it is told, so the English of a cutscene comes out as if the streamer had said
//! it in Spanish. The language of every few seconds gives it away.

use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;

use crate::ai::whisper::{Segment, Whisper};
use crate::infra::fsx::TempDir;
use crate::video::audio::loudness;

/// Seconds of each piece. Longer ones mix the streamer with the game.
const PIECE: f64 = 5.0;
/// 16 kHz mono, 16 bits: see `media::extract_audio_block`.
const PIECE_BYTES: u32 = 5 * 32_000;
/// Pieces in the same language: one alone is a shout heard as Russian.
const LEAST: usize = 3;
/// Spanish shouted over a shooting often sounds like one of the others.
const ALIKE: [&str; 7] = ["es", "pt", "gl", "ca", "it", "ro", "la"];

/// Language of each piece of a block; empty where nobody talks.
pub fn languages(
    whisper: &Whisper,
    wav: &Path,
    said: &[Segment],
    offset: f64,
    temp: &TempDir,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<String>> {
    let dir = temp.path.join("idiomas");
    std::fs::create_dir_all(&dir)?;
    let mut file = BufReader::new(std::fs::File::open(wav)?);
    loudness::skip_header(&mut file)?;
    let mut out = Vec::new();
    let mut pieces = Vec::new();
    let mut sound = Vec::with_capacity(PIECE_BYTES as usize);
    loop {
        sound.clear();
        let read = file
            .by_ref()
            .take(u64::from(PIECE_BYTES))
            .read_to_end(&mut sound)?;
        if read < PIECE_BYTES as usize / 5 {
            break;
        }
        let start = offset + out.len() as f64 * PIECE;
        if said
            .iter()
            .any(|s| s.end > start && s.start < start + PIECE)
        {
            let path = dir.join(format!("{}.wav", out.len()));
            write_wav(&path, &sound)?;
            pieces.push((out.len(), path));
        }
        out.push(String::new());
    }
    let paths: Vec<_> = pieces.iter().map(|(_, path)| path.clone()).collect();
    let heard = whisper.languages(&paths, cancel);
    let _ = std::fs::remove_dir_all(&dir);
    for ((i, _), language) in pieces.iter().zip(heard?) {
        out[*i] = language;
    }
    Ok(out)
}

fn write_wav(path: &Path, sound: &[u8]) -> Result<()> {
    let size = sound.len() as u32;
    let mut file = std::fs::File::create(path)?;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + size).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    for half in [1u16, 1] {
        file.write_all(&half.to_le_bytes())?;
    }
    file.write_all(&16_000u32.to_le_bytes())?;
    file.write_all(&32_000u32.to_le_bytes())?;
    for half in [2u16, 16] {
        file.write_all(&half.to_le_bytes())?;
    }
    file.write_all(b"data")?;
    file.write_all(&size.to_le_bytes())?;
    file.write_all(sound)?;
    Ok(())
}

/// The language of the game, if it is not the streamer's. `own` may be "auto".
fn foreign<'a>(blocks: &'a [Vec<String>], own: &str) -> Option<&'a str> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for language in blocks.iter().flatten().filter(|l| !l.is_empty()) {
        *count.entry(language).or_default() += 1;
    }
    let total: usize = count.values().sum();
    let mut order: Vec<(&str, usize)> = count.into_iter().collect();
    order.sort_by_key(|(language, n)| (std::cmp::Reverse(*n), *language));
    let own = if own == "auto" { order.first()?.0 } else { own };
    let alike = |l: &str| l == own || (ALIKE.contains(&l) && ALIKE.contains(&own));
    let mine: usize = order.iter().filter(|(l, _)| alike(l)).map(|o| o.1).sum();
    let (language, times) = order.into_iter().find(|(l, _)| !alike(l))?;
    // If almost nobody talks in the streamer's language, it is not a game: it is the video.
    (times >= LEAST && mine * 3 >= total).then_some(language)
}

/// Marks the phrases of the game. Returns how many there are.
pub fn mark(segments: &mut [Segment], blocks: &[Vec<String>], block: f64, own: &str) -> usize {
    let Some(language) = foreign(blocks, own) else {
        return 0;
    };
    let pieces: Vec<f64> = blocks
        .iter()
        .enumerate()
        .flat_map(|(b, list)| {
            list.iter()
                .enumerate()
                .filter(|(_, l)| *l == language)
                .map(move |(i, _)| b as f64 * block + i as f64 * PIECE)
        })
        .collect();
    let mut marked = 0;
    for s in segments {
        let inside: f64 = pieces
            .iter()
            .map(|p| (s.end.min(p + PIECE) - s.start.max(*p)).max(0.0))
            .sum();
        s.game = inside > 0.0 && inside * 2.0 >= s.end - s.start;
        marked += usize::from(s.game);
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<String> {
        text.split(' ').map(|l| l.replace('-', "")).collect()
    }

    fn said(start: f64, end: f64) -> Segment {
        Segment {
            start,
            end,
            text: "algo".into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_language_of_the_game_must_repeat() {
        let of = |text: &str, own: &str| foreign(&[list(text)], own).map(str::to_string);
        let game = Some("en".to_string());
        assert_eq!(of("es es en en - en es pt", "es"), game);
        assert_eq!(of("es es en en - en es es", "auto"), game);
        // Shouts, or a language too close to be sure.
        assert_eq!(of("es es ru es ko en en es", "es"), None);
        assert_eq!(of("es es pt pt pt pt es", "es"), None);
        // The whole video is in another language.
        assert_eq!(of("en en en en en es en en", "es"), None);
    }

    #[test]
    fn only_the_phrases_of_the_game_are_marked() {
        let blocks = [list("es en es"), list("en en es")];
        let mut all = [
            said(0.0, 5.0),
            said(4.0, 9.0),
            said(9.0, 14.0),
            said(602.0, 609.0),
        ];
        assert_eq!(mark(&mut all, &blocks, 600.0, "es"), 2);
        assert_eq!(all.map(|s| s.game), [false, true, false, true]);
    }

    #[test]
    fn a_piece_is_a_sound_file_that_can_be_read() {
        let path = std::env::temp_dir().join(format!("nexora-voz-{}.wav", std::process::id()));
        write_wav(&path, &vec![0; 32_000]).unwrap();
        assert_eq!(loudness::measure(&path).unwrap(), [loudness::SILENCE]);
        let _ = std::fs::remove_file(&path);
    }
}
