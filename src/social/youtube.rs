//! YouTube Data API: one resumable upload that continues where it was if the connection drops.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use ureq::SendBody;

use super::http::{self, Part, Progress, agent, url};
use super::post::{Post, Published};

const PRIVACY: [&str; 3] = ["private", "unlisted", "public"];
const ATTEMPTS: u32 = 6;

/// Bytes YouTube already has ("bytes=0-99" → 100), from an unfinished upload's answer.
fn received(range: Option<&str>) -> u64 {
    range
        .and_then(|r| r.rsplit_once('-'))
        .and_then(|(_, last)| last.parse::<u64>().ok())
        .map_or(0, |last| last + 1)
}

pub fn publish(token: &str, post: &Post, size: u64, progress: &Progress) -> Result<Published> {
    let mime = http::mime(&post.file).unwrap_or("application/octet-stream");
    let bearer = format!("Bearer {token}");
    let wanted = PRIVACY[post.privacy.min(2)];
    let started = agent()
        .post(url(
            "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status",
        ))
        .header("Authorization", &bearer)
        .header("X-Upload-Content-Length", size.to_string())
        .header("X-Upload-Content-Type", mime)
        .send_json(json!({
            "snippet": {
                "title": post.youtube_title(),
                "description": post.youtube_description(),
            },
            "status": {
                "privacyStatus": wanted,
                "selfDeclaredMadeForKids": post.kids,
            },
        }))?;
    let session = started
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    http::json(Ok(started))?;
    let session = session.context("YouTube no aceptó la subida")?;

    let video = send(&session, &bearer, mime, post, size, progress)?;
    let id = video["id"].as_str().context("YouTube no dio el enlace")?;
    let got = video["status"]["privacyStatus"].as_str().unwrap_or(wanted);
    let note = match got {
        "private" if wanted != "private" => {
            "Subido, pero YouTube lo dejó en privado: tu proyecto de Google aún no está verificado."
        }
        "private" => "Subido en privado: solo lo ves tú.",
        "unlisted" => "Subido como oculto: lo ve quien tenga el enlace.",
        _ => "Publicado. YouTube puede tardar unos minutos en procesarlo.",
    };
    Ok(Published {
        url: Some(format!("https://www.youtube.com/watch?v={id}")),
        note: note.into(),
    })
}

fn send(
    session: &str,
    bearer: &str,
    mime: &str,
    post: &Post,
    size: u64,
    progress: &Progress,
) -> Result<Value> {
    let mut start = 0;
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            progress.wait(Duration::from_secs(1 << attempt))?;
            // How much arrived before the interruption?
            let asked = agent()
                .put(session)
                .header("Authorization", bearer)
                .header("Content-Range", format!("bytes */{size}"))
                .send_empty();
            match asked {
                Ok(r) if r.status().as_u16() == 308 => {
                    start = received(r.headers().get("range").and_then(|v| v.to_str().ok()));
                }
                Ok(r) if r.status().is_server_error() => continue,
                Err(_) => continue,
                done => return http::json(done),
            }
        }
        let mut part = Part::open(&post.file, start, size - start, size, progress)?;
        let sent = agent()
            .put(session)
            .header("Authorization", bearer)
            .header("Content-Type", mime)
            .header("Content-Length", (size - start).to_string())
            .header(
                "Content-Range",
                format!("bytes {start}-{}/{size}", size - 1),
            )
            .send(SendBody::from_reader(&mut part));
        progress.check()?;
        match sent {
            Ok(r) if r.status().is_server_error() || r.status().as_u16() == 308 => {}
            Err(_) => {}
            done => return http::json(done),
        }
    }
    bail!("La conexión se cortó varias veces. Prueba otra vez más tarde")
}

#[test]
fn reads_how_much_arrived() {
    assert_eq!(received(Some("bytes=0-99")), 100);
    assert_eq!(received(None), 0);
}
