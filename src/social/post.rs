//! A video to publish, and its text cut to what each network accepts.

use std::path::PathBuf;

use anyhow::{Result, ensure};

pub use super::http::Progress;
use super::network::Network;
use super::{account, instagram, tiktok, x, youtube};

#[derive(Debug, Clone)]
pub struct Post {
    pub file: PathBuf,
    pub title: String,
    /// Description and hashtags.
    pub text: String,
    /// YouTube: 0 private, 1 unlisted, 2 public.
    pub privacy: usize,
    /// YouTube asks whether the video is made for children.
    pub kids: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub url: Option<String>,
    /// What the user should know or do next.
    pub note: String,
}

pub fn publish(network: Network, post: &Post, progress: &Progress) -> Result<Published> {
    let size = post.file.metadata()?.len();
    ensure!(size > 0, "El video está vacío");
    let (account, token) = account::access(network)?;
    progress.check()?;
    match network {
        Network::YouTube => youtube::publish(&token, post, size, progress),
        Network::TikTok => tiktok::publish(&token, post, size, progress),
        Network::Instagram => instagram::publish(&token, &account.user, post, size, progress),
        Network::X => x::publish(&token, post, size, progress),
    }
}

/// At most `max` characters, as each network counts them, without cutting a word in half
/// when there is room to avoid it.
fn cut(text: &str, max: usize, weight: impl Fn(char) -> usize) -> String {
    let text = text.trim();
    let mut used = 0;
    for (i, c) in text.char_indices() {
        used += weight(c);
        if used > max {
            let kept = &text[..i];
            let end = kept
                .rfind(char::is_whitespace)
                .filter(|&at| at * 2 > kept.len())
                .unwrap_or(kept.len());
            return kept[..end].trim_end().to_string();
        }
    }
    text.to_string()
}

impl Post {
    pub fn youtube_title(&self) -> String {
        let clean = self.title.replace(['<', '>', '\n'], " ");
        let title = cut(&clean, 100, |_| 1);
        if title.is_empty() {
            "Clip".into()
        } else {
            title
        }
    }

    pub fn youtube_description(&self) -> String {
        cut(&self.text.replace(['<', '>'], " "), 5000, char::len_utf8)
    }

    fn joined(&self) -> String {
        format!("{}\n\n{}", self.title.trim(), self.text.trim())
            .trim()
            .to_string()
    }

    pub fn instagram_caption(&self) -> String {
        // Instagram rejects more than 30 hashtags.
        let mut tags = 0;
        let kept: Vec<String> = self
            .joined()
            .lines()
            .map(|line| {
                line.split(' ')
                    .filter(|word| {
                        tags += usize::from(word.starts_with('#'));
                        !word.starts_with('#') || tags <= 30
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        cut(&kept.join("\n"), 2200, char::len_utf16)
    }

    /// Everything if it fits in 280; if not, the title and as many hashtags as possible.
    pub fn x_text(&self) -> String {
        // X counts most scripts as 1 and emoji, CJK and the rest as 2.
        let weight = |c: char| match c as u32 {
            0..=4351 | 8192..=8205 | 8208..=8223 | 8242..=8247 => 1,
            _ => 2,
        };
        let length = |t: &str| t.chars().map(weight).sum::<usize>();
        let all = self.joined();
        if length(&all) <= 280 {
            return all;
        }
        let mut out = cut(&self.title, 280, weight);
        let tags = self.text.split_whitespace().filter(|w| w.starts_with('#'));
        for tag in tags {
            if length(&out) + 1 + length(tag) > 280 {
                break;
            }
            out = format!("{out} {tag}");
        }
        out.trim().to_string()
    }
}
