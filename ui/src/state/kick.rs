//! The page "Directos de Kick".

use super::*;

#[derive(Debug, Clone, Default)]
pub struct KickItem {
    pub title: String,
    /// "19 dic", in local time; empty when unknown.
    pub date: String,
    /// 0 = unknown.
    pub secs: f64,
    pub category: String,
    pub views: u64,
}

/// How a channel looks on Kick.
#[derive(Debug, Clone, Default)]
pub struct KickChannel {
    pub name: String,
    pub verified: bool,
    pub followers: u64,
    pub category: String,
    /// People watching, if it is live now.
    pub live: Option<u64>,
    pub photo: Option<Picture>,
    pub banner: Option<Picture>,
}

#[derive(Debug, Clone)]
pub struct KickStreamer {
    pub channel: String,
    /// Day of the last stream seen, "19 dic".
    pub last: String,
    /// It has a camera of its own.
    pub camera: bool,
}

pub const KICK_QUALITIES: [&str; 3] = ["1080p", "720p", "480p"];
/// How much of each new stream is used.
pub const KICK_HOURS: [(&str, Option<u32>); 4] = [
    ("1 h", Some(1)),
    ("2 h", Some(2)),
    ("4 h", Some(4)),
    ("Todo", None),
];

#[derive(Debug, Clone, Default)]
pub struct KickState {
    /// Channel whose streams are listed.
    pub open: Option<String>,
    /// The channels known so far, by their name in the address.
    pub channels: BTreeMap<String, KickChannel>,
    pub items: Vec<KickItem>,
    pub selected: Option<usize>,
    /// Name and bytes per second.
    pub qualities: Vec<(String, u64)>,
    pub quality: usize,
    /// Grows when another stream is opened.
    pub version: u64,
    pub busy: bool,
    pub download: Option<Download>,
    pub status: String,
    /// Channels whose new streams become clips on their own.
    pub streamers: Vec<KickStreamer>,
    pub auto: bool,
    pub auto_quality: usize,
    pub auto_hours: usize,
    pub auto_delete: bool,
    pub auto_status: String,
    pub auto_download: Option<Download>,
}
