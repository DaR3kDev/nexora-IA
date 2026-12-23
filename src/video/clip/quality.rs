//! Size of the finished video, up to 4K.

use crate::video::clip::editor::{DEFAULT_GAME, Layout};

/// Longest and shortest side allowed: 4K, which every H.264 encoder can write.
const LONGEST: f64 = 3840.0;
const SHORTEST: f64 = 2160.0;
/// Enlarging or reducing this little is not noticeable.
const CLOSE: f64 = 1.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    /// The smallest size that keeps all the detail of the source.
    #[default]
    Auto,
    FullHd,
    TwoK,
    FourK,
}

/// To the nearest even number, as H.264 needs.
pub fn even(value: f64) -> u32 {
    ((value / 2.0).round() as u32 * 2).max(2)
}

impl Quality {
    /// From the UI/settings index.
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::FullHd,
            2 => Self::TwoK,
            3 => Self::FourK,
            _ => Self::Auto,
        }
    }

    pub fn to_index(self) -> usize {
        self as usize
    }

    fn short_side(self) -> Option<f64> {
        match self {
            Self::Auto => None,
            Self::FullHd => Some(1080.0),
            Self::TwoK => Some(1440.0),
            Self::FourK => Some(2160.0),
        }
    }

    /// Size of the video that comes out of a source of this size.
    pub fn size(self, layout: Layout, source: (u32, u32)) -> (u32, u32) {
        let (w, h) = (source.0.max(2) as f64, source.1.max(2) as f64);
        // Short side with which the part of the source that is seen keeps its size.
        let seen = match layout {
            Layout::Original => {
                let largest = (LONGEST / w.max(h)).min(SHORTEST / w.min(h));
                let scale = match self.short_side() {
                    Some(side) => (side / w.min(h)).min(largest),
                    None => largest.min(1.0),
                };
                return (even(w * scale), even(h * scale));
            }
            Layout::Landscape => h.max(w * 9.0 / 16.0),
            Layout::Vertical => w.min(h * 9.0 / 16.0),
            Layout::Split { .. } => (w * DEFAULT_GAME.w).min(h * 9.0 / 8.0),
        };
        let short = self.short_side().unwrap_or_else(|| {
            [1080.0, 1440.0]
                .into_iter()
                .find(|side| seen <= side * CLOSE)
                .unwrap_or(SHORTEST)
        });
        let long = short * 16.0 / 9.0;
        match layout {
            Layout::Landscape => (even(long), even(short)),
            _ => (even(short), even(long)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_keeps_the_detail_of_the_source() {
        let size = |layout, source| Quality::Auto.size(Layout::from_index(layout, 1), source);
        assert_eq!(size(0, (1281, 720)), (1282, 720));
        assert_eq!(size(0, (7680, 4320)), (3840, 2160));
        assert_eq!(size(1, (1920, 1080)), (1920, 1080));
        assert_eq!(size(2, (1920, 1080)), (1080, 1920));
        assert_eq!(size(3, (1920, 1080)), (1080, 1920));
        assert_eq!(size(3, (3840, 2160)), (2160, 3840));
        // A vertical video between bars needs a tall frame not to shrink.
        assert_eq!(size(1, (1080, 1920)), (3840, 2160));
    }

    #[test]
    fn the_chosen_size_never_goes_beyond_4k() {
        for (index, short) in [(1, 1080), (2, 1440), (3, 2160)] {
            let quality = Quality::from_index(index);
            assert_eq!(quality.to_index(), index);
            for layout in 0..4 {
                let (w, h) = quality.size(Layout::from_index(layout, 1), (1280, 720));
                assert_eq!(w.min(h), short);
                assert_eq!(w.max(h), short * 16 / 9);
            }
        }
        let wide = Quality::FourK.size(Layout::Original, (2560, 1080));
        assert_eq!(wide, (3840, 1620));
    }
}
