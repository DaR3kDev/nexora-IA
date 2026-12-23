//! TikTok Content Posting API: the video goes to the user's inbox as a draft. Direct posts
//! would need TikTok's audit; before it they can only be seen by the author.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use ureq::SendBody;

use super::http::{self, Part, Progress, agent, url};
use super::post::{Post, Published};

/// Up to this size the file is sent in one piece (TikTok's limit is 64 MB).
const WHOLE: u64 = 64_000_000;
const CHUNK: u64 = 10_000_000;
const ATTEMPTS: usize = 3;

/// Size of the chunks and how many; the last one also takes what is left over.
pub fn chunks(size: u64) -> (u64, u64) {
    if size <= WHOLE {
        (size, 1)
    } else {
        (CHUNK, size / CHUNK)
    }
}

fn call(address: &str, token: &str, body: Value) -> Result<Value> {
    http::json(
        agent()
            .post(url(address))
            .header("Authorization", format!("Bearer {token}"))
            .send_json(body),
    )
}

pub fn publish(token: &str, post: &Post, size: u64, progress: &Progress) -> Result<Published> {
    let mime = http::mime(&post.file)?;
    let (chunk, count) = chunks(size);
    let started = call(
        "https://open.tiktokapis.com/v2/post/publish/inbox/video/init/",
        token,
        json!({"source_info": {
            "source": "FILE_UPLOAD",
            "video_size": size,
            "chunk_size": chunk,
            "total_chunk_count": count,
        }}),
    )?;
    let id = started["data"]["publish_id"]
        .as_str()
        .context("TikTok no aceptó la subida")?;
    let target = started["data"]["upload_url"]
        .as_str()
        .context("TikTok no aceptó la subida")?;

    for i in 0..count {
        let start = i * chunk;
        let end = if i + 1 == count { size } else { start + chunk };
        let mut attempt = 0;
        loop {
            let mut part = Part::open(&post.file, start, end - start, size, progress)?;
            let sent = agent()
                .put(target)
                .header("Content-Type", mime)
                .header("Content-Length", (end - start).to_string())
                .header("Content-Range", format!("bytes {start}-{}/{size}", end - 1))
                .send(SendBody::from_reader(&mut part));
            progress.check()?;
            attempt += 1;
            match sent {
                Ok(r) if r.status().is_success() => break,
                Ok(r) if !r.status().is_server_error() => {
                    http::json(Ok(r))?;
                }
                _ if attempt < ATTEMPTS => progress.wait(Duration::from_secs(3))?,
                other => {
                    http::json(other)?;
                }
            }
        }
    }

    (progress.report)(0.92, "TikTok está revisando el video…");
    for _ in 0..60 {
        let state = call(
            "https://open.tiktokapis.com/v2/post/publish/status/fetch/",
            token,
            json!({"publish_id": id}),
        )?;
        let state = &state["data"];
        match state["status"].as_str().unwrap_or_default() {
            "SEND_TO_USER_INBOX" | "PUBLISH_COMPLETE" => {
                return Ok(Published {
                    url: None,
                    note: "Enviado. Abre TikTok en el celular: está en tu buzón. Copia el texto, pégalo y publícalo desde ahí.".into(),
                });
            }
            "FAILED" => bail!(
                "TikTok rechazó el video: {}",
                reason(state["fail_reason"].as_str().unwrap_or_default())
            ),
            _ => progress.wait(Duration::from_secs(5))?,
        }
    }
    ensure!(!id.is_empty(), "TikTok no respondió");
    Ok(Published {
        url: None,
        note: "TikTok todavía lo está procesando. Aparecerá en tu buzón de TikTok en unos minutos."
            .into(),
    })
}

fn reason(code: &str) -> String {
    match code {
        "duration_check_failed" => "su duración no está permitida".into(),
        "file_format_check_failed" => "su formato no está permitido".into(),
        "frame_rate_check_failed" => "sus fotogramas por segundo no están permitidos".into(),
        "picture_size_check_failed" => "su tamaño de imagen no está permitido".into(),
        "" => "no dijo por qué".into(),
        other => other.into(),
    }
}

#[test]
fn chunks_follow_tiktoks_rules() {
    assert_eq!(chunks(3_000_000), (3_000_000, 1));
    assert_eq!(chunks(64_000_000), (64_000_000, 1));
    assert_eq!(chunks(75_000_123), (10_000_000, 7));
}
