//! What a Kick channel shows of itself: its name, its pictures and whether it is live.

use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use image::{ImageReader, Limits, RgbaImage, imageops::FilterType};
use serde_json::Value;

use super::{agent, explain};

/// Pictures only come from Kick's own files.
const FILES: &str = "https://files.kick.com/";
const LARGEST_FILE: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Channel {
    /// As the streamer writes it: "xQc".
    pub name: String,
    pub verified: bool,
    pub followers: u64,
    pub category: String,
    /// People watching, if it is live now.
    pub live: Option<u64>,
    pub photo: Option<String>,
    pub banner: Option<String>,
}

/// Kick writes some numbers as text.
fn number(value: &Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .unwrap_or_default()
}

fn read(slug: &str, answer: &Value) -> Channel {
    let picture = |value: &Value| {
        let url = value.as_str()?;
        url.starts_with(FILES).then(|| url.to_string())
    };
    let live = Some(&answer["livestream"]).filter(|l| l["is_live"].as_bool() == Some(true));
    let category = live
        .and_then(|l| l["categories"][0]["name"].as_str())
        .or_else(|| answer["recent_categories"][0]["name"].as_str());
    Channel {
        name: answer["user"]["username"].as_str().unwrap_or(slug).into(),
        verified: match &answer["verified"] {
            Value::Bool(yes) => *yes,
            other => other.is_object(),
        },
        followers: number(&answer["followersCount"]).max(number(&answer["followers_count"])),
        category: category.unwrap_or_default().into(),
        live: live.map(|l| number(&l["viewer_count"])),
        photo: picture(&answer["user"]["profile_pic"]),
        banner: picture(&answer["banner_image"]["url"]),
    }
}

pub fn channel(slug: &str) -> Result<Channel> {
    let answer: Value = agent()
        .get(format!("https://kick.com/api/v2/channels/{slug}"))
        .call()
        .map_err(explain)?
        .body_mut()
        .read_json()?;
    Ok(read(slug, &answer))
}

/// A picture cut to fill `width` × `height`: what is kept in memory is as small as what
/// is shown. Of a moving one, the first frame.
fn fit(bytes: Vec<u8>, width: u32, height: u32) -> Result<RgbaImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode().context("Imagen de Kick no válida")?;
    Ok(picture
        .resize_to_fill(width, height, FilterType::Triangle)
        .into_rgba8())
}

pub fn picture(url: &str, width: u32, height: u32) -> Result<RgbaImage> {
    ensure!(url.starts_with(FILES), "Imagen fuera de Kick");
    let bytes = agent()
        .get(url)
        .call()
        .map_err(explain)?
        .body_mut()
        .with_config()
        .limit(LARGEST_FILE)
        .read_to_vec()?;
    fit(bytes, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_live_channel() {
        let answer = json!({
            "verified": true,
            "followersCount": "5975934",
            "user": {"username": "Canal", "profile_pic": "https://files.kick.com/a.webp"},
            "banner_image": {"url": "https://otro.example/b.png"},
            "recent_categories": [{"name": "Charlas"}],
            "livestream": {
                "is_live": true, "viewer_count": 59618, "categories": [{"name": "IRL"}],
            },
        });
        let c = read("canal", &answer);
        assert_eq!((c.name.as_str(), c.verified), ("Canal", true));
        assert_eq!((c.followers, c.live), (5_975_934, Some(59_618)));
        assert_eq!(c.category, "IRL");
        assert!(c.photo.is_some());
        assert_eq!(c.banner, None, "a picture from elsewhere is not asked for");
    }

    #[test]
    fn a_bare_channel_still_has_a_name() {
        let c = read(
            "canal",
            &json!({"user": {"profile_pic": null}, "livestream": null}),
        );
        assert_eq!(c.name, "canal");
        assert_eq!((c.live, c.photo, c.verified), (None, None, false));
    }

    #[test]
    fn pictures_fill_the_size_asked() {
        let mut file = Cursor::new(Vec::new());
        RgbaImage::new(300, 100)
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        let small = fit(file.into_inner(), 40, 40).unwrap();
        assert_eq!(small.dimensions(), (40, 40));
        assert!(fit(b"no".to_vec(), 40, 40).is_err());
    }
}
