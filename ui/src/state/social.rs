//! The page "Redes".

use super::*;

/// How a network is linked, and the account in use.
#[derive(Debug, Clone)]
pub struct NetworkItem {
    pub name: &'static str,
    pub note: &'static str,
    pub steps: &'static [&'static str],
    pub id_label: &'static str,
    /// Empty = the network does not ask for it (also the next two).
    pub secret_label: &'static str,
    pub token_label: &'static str,
    /// Address to register in the network's console.
    pub redirect: &'static str,
    pub app_id: String,
    pub secret_hint: String,
    pub account: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostState {
    Waiting,
    Working,
    Done,
    Failed,
}

/// How the video is doing on one network.
#[derive(Debug, Clone)]
pub struct PostResult {
    pub name: &'static str,
    pub state: PostState,
    pub progress: f32,
    pub text: String,
    pub url: Option<String>,
}

pub const PRIVACY: [&str; 3] = ["Privado", "Oculto", "Público"];

#[derive(Debug, Clone, Default)]
pub struct SocialState {
    pub items: Vec<NetworkItem>,
    /// Grows when `items` is read again.
    pub version: u64,
    /// Network whose link is on screen.
    pub selected: usize,
    /// Networks ticked for the next video.
    pub chosen: Vec<bool>,
    pub video: Option<PathBuf>,
    pub picture: Option<Picture>,
    pub title: String,
    pub text: String,
    /// Grows when the logic replaces `title` or `text`.
    pub form: u64,
    /// YouTube only.
    pub privacy: usize,
    pub kids: bool,
    /// Waiting for the permission in the browser.
    pub linking: bool,
    pub busy: bool,
    pub publishing: bool,
    pub results: Vec<PostResult>,
    pub status: String,
}
