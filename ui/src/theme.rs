//! Dark theme: one place for every colour and size the views use.

/// Window background (behind the pages).
pub const BACKGROUND: u32 = 0x0f1115;
/// Left navigation bar.
pub const SIDEBAR: u32 = 0x13161c;
/// Cards.
pub const PANEL: u32 = 0x181b22;
/// Controls on a card (buttons, inputs, list rows).
pub const RAISED: u32 = 0x20242d;
pub const HOVER: u32 = 0x2a2f3a;
pub const BORDER: u32 = 0x262b35;

pub const TEXT: u32 = 0xe8eaef;
pub const MUTED: u32 = 0x8b93a1;
pub const FAINT: u32 = 0x5d6573;

pub const ACCENT: u32 = 0x7c5cff;
pub const ACCENT_HOVER: u32 = 0x8f74ff;
/// Accent-tinted background (active tab, selected option).
pub const ACCENT_SOFT: u32 = 0x221d3f;

pub const OK: u32 = 0x3fb950;
pub const OK_SOFT: u32 = 0x14291b;
pub const WARN: u32 = 0xd29922;
pub const WARN_SOFT: u32 = 0x2e2410;
pub const ERROR: u32 = 0xf85149;
pub const ERROR_SOFT: u32 = 0x35181a;

/// Width of the navigation bar.
pub const SIDEBAR_WIDTH: f32 = 230.0;
/// Height of buttons and text fields, so they line up.
pub const CONTROL_HEIGHT: f32 = 34.0;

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
    /// (text, background) colours.
    pub fn colors(self) -> (u32, u32) {
        match self {
            Tone::Neutral => (MUTED, RAISED),
            Tone::Accent => (ACCENT_HOVER, ACCENT_SOFT),
            Tone::Ok => (OK, OK_SOFT),
            Tone::Warn => (WARN, WARN_SOFT),
            Tone::Error => (ERROR, ERROR_SOFT),
        }
    }
}
