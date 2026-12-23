//! Dark theme: one place for every colour and size the views use. An editing room:
//! neutral greys, so the video carries the colour, and the orange of the wax pencil that
//! marked the cuts on film. The accent only shows what is chosen or matters most.

/// Window background (behind the pages).
pub const BACKGROUND: u32 = 0x141415;
/// Left navigation bar.
pub const SIDEBAR: u32 = 0x0f0f10;
/// Cards.
pub const PANEL: u32 = 0x1a1a1c;
/// Controls on a card (buttons, inputs, list rows).
pub const RAISED: u32 = 0x242426;
pub const HOVER: u32 = 0x303033;
pub const BORDER: u32 = 0x2b2b2d;

pub const TEXT: u32 = 0xededed;
pub const MUTED: u32 = 0xa1a1a6;
pub const FAINT: u32 = 0x85858b;

/// The main button of an area, and the text on it.
pub const PRIMARY: u32 = 0xe6e6e6;
pub const PRIMARY_HOVER: u32 = 0xffffff;
pub const ON_PRIMARY: u32 = 0x171717;

pub const ACCENT: u32 = 0xf08a4b;
/// Text and icons on the accent.
pub const ON_ACCENT: u32 = 0x1d120b;

pub const OK: u32 = 0x4cc38a;
pub const WARN: u32 = 0xe3c04f;
pub const ERROR: u32 = 0xf2696d;
pub const ERROR_SOFT: u32 = 0x2c1d1e;

/// Width of the navigation bar.
pub const SIDEBAR_WIDTH: f32 = 232.0;
/// Width of the navigation bar when it only shows icons.
pub const RAIL_WIDTH: f32 = 60.0;
/// Height of buttons and text fields, so they line up.
pub const CONTROL_HEIGHT: f32 = 36.0;

/// Colour family of a badge or banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Ok,
    Warn,
    Error,
}

impl Tone {
    pub fn color(self) -> u32 {
        match self {
            Tone::Neutral => MUTED,
            Tone::Accent => ACCENT,
            Tone::Ok => OK,
            Tone::Warn => WARN,
            Tone::Error => ERROR,
        }
    }
}
