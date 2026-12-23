//! OBS can record the microphone in a track of its own. Listening only to it, nothing that
//! the game says is taken for the streamer's words, whatever its language. The clips keep
//! the first track, where everything is heard.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;

use crate::infra::process::{check, is_cancelled};
use crate::video::audio::loudness;
use crate::video::media;

/// Difference (dB) between talking and being quiet: enough for the noise of a room.
const QUIET: f32 = 25.0;
/// Below it a track is empty.
const EMPTY: f32 = -50.0;
/// Names given to the tracks in OBS or another program.
const NAMES: [&str; 6] = ["mic", "voz", "voice", "micro", "micrófono", "microfono"];

/// The track to listen to, from 0.
#[derive(Debug, PartialEq)]
pub struct Choice {
    pub track: usize,
    /// The streamer is not heard in the first track, so neither in the clips.
    pub missing_in_mix: bool,
}

const MIX: Choice = Choice {
    track: 0,
    missing_in_mix: false,
};

/// `wanted`: 0 finds it, any other is the number of the track. The one that does not exist
/// in this video is found as well.
pub fn choose(
    video: &Path,
    duration: f64,
    wanted: usize,
    dir: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<Choice> {
    let names = media::audio_tracks(video);
    if names.len() < 2 || wanted == 1 {
        return Ok(MIX);
    }
    let known = (wanted > 0 && wanted <= names.len())
        .then(|| wanted - 1)
        .or_else(|| named(&names));
    let mut levels = Vec::new();
    for track in 0..names.len() {
        match listen(video, duration, track, dir, cancel) {
            Ok(seconds) => levels.push(seconds),
            Err(e) if is_cancelled(&e) => return Err(e),
            // A track that cannot be read is not the one.
            Err(_) => levels.push(Vec::new()),
        }
    }
    let track = known.unwrap_or_else(|| quietest(&levels));
    Ok(Choice {
        track,
        missing_in_mix: track > 0 && is_missing(&levels[0], &levels[track]),
    })
}

/// The first track has everything, whatever its name.
fn named(names: &[String]) -> Option<usize> {
    let is_mic = |name: &String| {
        name.to_lowercase()
            .split(|c: char| !c.is_alphabetic())
            .any(|word| NAMES.contains(&word))
    };
    (1..names.len()).find(|&i| is_mic(&names[i]))
}

/// Loudness of a few pieces of the video, second by second.
fn listen(
    video: &Path,
    duration: f64,
    track: usize,
    dir: &Path,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<f32>> {
    const PIECE: f64 = 40.0;
    let wav = dir.join("pista.wav");
    let mut out = Vec::new();
    for at in [0.2, 0.5, 0.8] {
        check(cancel)?;
        let start = (duration * at - PIECE / 2.0).max(0.0);
        media::extract_audio_block(video, track, start, PIECE.min(duration), &wav, cancel)?;
        out.extend(loudness::measure(&wav)?);
    }
    let _ = std::fs::remove_file(&wav);
    Ok(out)
}

/// The level reached when something sounds.
fn loud(seconds: &[f32]) -> f32 {
    let mut sorted = seconds.to_vec();
    sorted.sort_by(f32::total_cmp);
    let last = sorted.len().saturating_sub(1);
    sorted
        .get(last * 9 / 10)
        .copied()
        .unwrap_or(loudness::SILENCE)
}

/// Share of the time with nothing to hear.
fn quiet(seconds: &[f32]) -> f32 {
    let least = loud(seconds) - QUIET;
    let count = seconds.iter().filter(|s| **s < least).count();
    count as f32 / seconds.len().max(1) as f32
}

/// People stop talking and a game does not stop sounding: the microphone is the first
/// track with pauses that the mix does not have. Without one, the mix.
fn quietest(levels: &[Vec<f32>]) -> usize {
    const PAUSES: f32 = 0.15;
    let mix = quiet(&levels[0]);
    (1..levels.len())
        .find(|&i| {
            let share = quiet(&levels[i]);
            loud(&levels[i]) > EMPTY && share >= PAUSES && share >= mix + PAUSES
        })
        .unwrap_or(0)
}

/// Whether the mix is much lower than the microphone while somebody talks, which cannot be
/// if it has the microphone in it.
fn is_missing(mix: &[f32], mic: &[f32]) -> bool {
    const LOWER: f32 = 12.0;
    let least = loud(mic) - 10.0;
    let talking: Vec<bool> = mic
        .iter()
        .zip(mix)
        .filter(|(mic, _)| **mic >= least)
        .map(|(mic, mix)| *mix < *mic - LOWER)
        .collect();
    talking.iter().filter(|low| **low).count() * 2 > talking.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of each level, over and over.
    fn track(levels: &[f32]) -> Vec<f32> {
        levels.iter().copied().cycle().take(120).collect()
    }

    #[test]
    fn the_microphone_is_the_track_with_pauses() {
        let mix = track(&[-18.0, -20.0, -25.0, -22.0]);
        let mic = track(&[-20.0, -22.0, -65.0, -90.0]);
        let game = track(&[-24.0, -25.0, -25.0, -23.0]);
        let empty = track(&[-90.0]);
        let of =
            |list: &[&Vec<f32>]| quietest(&list.iter().map(|t| t.to_vec()).collect::<Vec<_>>());
        assert_eq!(of(&[&mix, &mic, &game]), 1);
        assert_eq!(of(&[&mix, &game, &mic]), 2);
        // Copies of the mix, empty tracks, or a video where the mix is quiet as well.
        assert_eq!(of(&[&mix, &mix, &empty]), 0);
        assert_eq!(of(&[&mic, &mic]), 0);
    }

    #[test]
    fn a_mix_without_the_voice_is_noticed() {
        let mic = track(&[-20.0, -22.0, -65.0]);
        assert!(!is_missing(&track(&[-18.0, -20.0, -25.0]), &mic));
        assert!(is_missing(&track(&[-40.0, -45.0, -30.0]), &mic));
    }

    #[test]
    fn a_name_is_enough() {
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(named(&names(&["Mezcla", "Juego", "Mic/Aux"])), Some(2));
        assert_eq!(named(&names(&["Mic y juego", "Track2", "Dynamic"])), None);
    }
}
