//! Finds the streamer's camera in a video. Over a whole stream the game changes everywhere,
//! while behind the streamer there is always the same room: the camera is the rectangle that
//! stays still, with somebody moving in it. Only some pictures are read, one at a time.

use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result, ensure};

use super::editor::Rect;
use crate::infra::process::command;
use crate::video::media;

/// Pictures looked at, spread over the video.
const PICTURES: usize = 24;
/// Together, because each one waits for the disk more than for the processor.
const AT_ONCE: usize = 4;
/// Longest side of each picture.
const SIDE: u32 = 128;
/// Change of brightness (of 255) that noise and compression explain.
const STILL: u8 = 7;
/// Darker than this and never changing: a black bar.
const BLACK: u8 = 20;

/// Where the camera is, or `None` if nothing in the video looks like one.
pub fn find(video: &Path) -> Result<Option<Rect>> {
    let length = media::duration_secs(video)?;
    let (width, height) = media::frame_size(video)?;
    let scale = f64::from(SIDE) / f64::from(width.max(height));
    let side = |n: u32| ((f64::from(n) * scale).round() as usize).max(16);
    let (w, h) = (side(width), side(height));
    // Not the greetings, nor the farewell.
    let times: Vec<f64> = (0..PICTURES)
        .map(|i| length * (0.05 + 0.9 * i as f64 / (PICTURES - 1) as f64))
        .collect();
    let mut pictures = Vec::with_capacity(PICTURES);
    for some in times.chunks(AT_ONCE) {
        std::thread::scope(|scope| {
            let running: Vec<_> = some
                .iter()
                .map(|at| scope.spawn(move || picture(video, *at, w, h)))
                .collect();
            pictures.extend(running.into_iter().filter_map(|r| r.join().ok()?.ok()));
        });
    }
    ensure!(
        pictures.len() >= PICTURES / 2,
        "No se pudieron leer las imágenes del video"
    );
    Ok(locate(&pictures, w, h))
}

fn picture(video: &Path, at: f64, w: usize, h: usize) -> Result<Vec<u8>> {
    let out = command(media::ffmpeg()?)
        .args(["-v", "error", "-threads", "1", "-ss", &format!("{at:.3}")])
        .arg("-i")
        .arg(video)
        .args(["-frames:v", "1", "-an", "-vf"])
        .arg(format!("scale={w}:{h}:flags=area,format=gray"))
        .args(["-f", "rawvideo", "pipe:1"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .context("No se pudo iniciar FFmpeg")?;
    ensure!(out.stdout.len() == w * h, "imagen incompleta");
    Ok(out.stdout)
}

fn median(values: &mut [u8]) -> u8 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn locate(pictures: &[Vec<u8>], w: usize, h: usize) -> Option<Rect> {
    // The usual look of each point, and how far from it the point usually is.
    let mut usual = vec![0u8; w * h];
    let mut still = vec![false; w * h];
    let mut values = vec![0u8; pictures.len()];
    for i in 0..w * h {
        for (v, p) in values.iter_mut().zip(pictures) {
            *v = p[i];
        }
        usual[i] = median(&mut values);
        for v in &mut values {
            *v = v.abs_diff(usual[i]);
        }
        let change = median(&mut values);
        still[i] = change <= STILL && !(usual[i] < BLACK && change <= 1);
    }

    // Sums over any rectangle in four reads.
    let mut sums = vec![0i32; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sums[(y + 1) * (w + 1) + x + 1] = i32::from(still[y * w + x])
                + sums[y * (w + 1) + x + 1]
                + sums[(y + 1) * (w + 1) + x]
                - sums[y * (w + 1) + x];
        }
    }
    let count = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let at = |x: usize, y: usize| sums[y * (w + 1) + x];
        at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)
    };

    // The rectangle with the most still points for the fewest that move. The streamer
    // moves too: a moving point takes away less than a still one adds.
    let gain = |x0, y0, x1, y1| {
        let inside = count(x0, y0, x1, y1);
        let area = ((x1 - x0) * (y1 - y0)) as i32;
        3 * inside - 2 * (area - inside)
    };
    let mut best = (0, (0, 0, 0, 0));
    for y0 in 0..h {
        for y1 in y0 + h / 12..=h {
            // The best stretch of columns, in one pass.
            let mut from = 0;
            for x1 in 1..=w {
                if gain(from, y0, x1, y1) <= 0 {
                    from = x1;
                    continue;
                }
                let sum = gain(from, y0, x1, y1);
                if sum > best.0 {
                    best = (sum, (from, y0, x1, y1));
                }
            }
        }
    }
    let (x0, y0, x1, y1) = best.1;
    let area = (x1 - x0) * (y1 - y0);
    if area == 0 {
        return None;
    }
    let share = area as f64 / (w * h) as f64;
    let inside = count(x0, y0, x1, y1);
    let outside = count(0, 0, w, h) - inside;
    let calm = f64::from(inside) / area as f64;
    let calm_outside = f64::from(outside) / (w * h - area).max(1) as f64;
    // Too small or almost everything, a drawing without anybody, or a video where nothing
    // changes much: better to ask than to be wrong.
    let looks_right = (0.015..=0.6).contains(&share)
        && (x1 - x0) * 12 >= w
        && (0.45..=0.985).contains(&calm)
        && calm_outside < 0.35;
    looks_right.then(|| Rect {
        x: x0 as f64 / w as f64,
        y: y0 as f64 / h as f64,
        w: (x1 - x0) as f64 / w as f64,
        h: (y1 - y0) as f64 / h as f64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (usize, usize) = (64, 36);

    /// Pictures where everything changes, except for a room with somebody moving in it.
    fn stream(room: Option<(usize, usize, usize, usize)>, moving: bool) -> Vec<Vec<u8>> {
        let mut seed = 1u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        (0..PICTURES)
            .map(|_| {
                (0..SIZE.0 * SIZE.1)
                    .map(|i| {
                        let (x, y) = (i % SIZE.0, i / SIZE.0);
                        let other = noise();
                        let Some((x0, y0, x1, y1)) = room else {
                            return other;
                        };
                        let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
                        let person = moving && x > x0 + 6 && x + 6 < x1 && y > y0 + 6;
                        if inside && !person {
                            100 + (x * 7 % 60) as u8 + other % 4
                        } else {
                            other
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_still_room_is_the_camera() {
        let found = locate(&stream(Some((44, 0, 64, 14)), true), SIZE.0, SIZE.1).unwrap();
        for (got, wanted) in [
            (found.x, 44.0 / 64.0),
            (found.y, 0.0),
            (found.w, 20.0 / 64.0),
            (found.h, 14.0 / 36.0),
        ] {
            assert!((got - wanted).abs() < 0.04, "{found:?}");
        }
    }

    #[test]
    fn without_a_camera_none_is_made_up() {
        let look = |pictures: Vec<Vec<u8>>| locate(&pictures, SIZE.0, SIZE.1);
        assert_eq!(look(stream(None, false)), None);
        // A drawing on the screen: nobody moves in it.
        assert_eq!(look(stream(Some((44, 0, 64, 14)), false)), None);
        // A video where nothing changes, and one of only black.
        assert_eq!(look(vec![vec![120; SIZE.0 * SIZE.1]; PICTURES]), None);
        assert_eq!(look(vec![vec![0; SIZE.0 * SIZE.1]; PICTURES]), None);
    }

    /// `NEXORA_CAMERA="video;video" cargo test camera -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs FFmpeg and real files"]
    fn finds_it_in_real_videos() {
        for video in std::env::var("NEXORA_CAMERA").unwrap().split(';') {
            let start = std::time::Instant::now();
            let found = find(Path::new(video)).unwrap();
            println!("{video}: {found:.2?} en {:.1?}", start.elapsed());
        }
    }
}
