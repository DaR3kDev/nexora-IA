//! X API v2: the video goes in segments, and then the post that shows it.

use std::io::Read;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use super::http::{self, Part, Progress, agent, url};
use super::oauth;
use super::post::{Post, Published};

const API: &str = "https://api.x.com/2";
const SEGMENT: u64 = 4 * 1024 * 1024;
const BOUNDARY: &str = "nexora-7f3a9c51d2e84b60";
const ATTEMPTS: usize = 3;

fn segment(index: u64, bytes: &[u8]) -> Vec<u8> {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"segment_index\"\r\n\r\n{index}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"media\"; filename=\"video\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    body
}

pub fn publish(token: &str, post: &Post, size: u64, progress: &Progress) -> Result<Published> {
    let bearer = format!("Bearer {token}");
    let started = http::json(
        agent()
            .post(url(&format!("{API}/media/upload/initialize")))
            .header("Authorization", &bearer)
            .send_json(json!({
                "media_type": http::mime(&post.file)?,
                "media_category": "tweet_video",
                "total_bytes": size,
            })),
    )?;
    let id = started["data"]["id"]
        .as_str()
        .context("X no aceptó la subida")?;

    for (index, start) in (0..size).step_by(SEGMENT as usize).enumerate() {
        let mut bytes = Vec::new();
        Part::open(&post.file, start, SEGMENT, size, progress)?.read_to_end(&mut bytes)?;
        let body = segment(index as u64, &bytes);
        let mut attempt = 0;
        loop {
            progress.check()?;
            let sent = agent()
                .post(url(&format!("{API}/media/upload/{id}/append")))
                .header("Authorization", &bearer)
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .send(&body[..]);
            attempt += 1;
            let again =
                attempt < ATTEMPTS && sent.as_ref().map_or(true, |r| r.status().is_server_error());
            if !again {
                http::json(sent)?;
                break;
            }
            progress.wait(Duration::from_secs(3))?;
        }
    }

    (progress.report)(0.92, "X está procesando el video…");
    let mut state = http::json(
        agent()
            .post(url(&format!("{API}/media/upload/{id}/finalize")))
            .header("Authorization", &bearer)
            .send_empty(),
    )?;
    wait(&mut state, id, token, progress)?;
    progress.check()?;
    let posted = http::json(
        agent()
            .post(url(&format!("{API}/tweets")))
            .header("Authorization", &bearer)
            .send_json(json!({"text": post.x_text(), "media": {"media_ids": [id]}})),
    )?;
    Ok(Published {
        url: posted["data"]["id"]
            .as_str()
            .map(|id| format!("https://x.com/i/web/status/{id}")),
        note: "Publicado.".into(),
    })
}

/// Until the video can go on a post.
fn wait(state: &mut Value, id: &str, token: &str, progress: &Progress) -> Result<()> {
    let mut waited = 0;
    loop {
        let info = &state["data"]["processing_info"];
        match info["state"].as_str() {
            None | Some("succeeded") => return Ok(()),
            Some("failed") => bail!(
                "X rechazó el video: {}",
                info["error"]["message"]
                    .as_str()
                    .unwrap_or("no dijo por qué")
            ),
            Some(_) => {}
        }
        ensure!(
            waited < 900,
            "X tardó demasiado en procesar el video. No se publicó"
        );
        let pause = info["check_after_secs"].as_u64().unwrap_or(5).clamp(1, 60);
        waited += pause;
        progress.wait(Duration::from_secs(pause))?;
        *state = oauth::get(
            &format!("{API}/media/upload?command=STATUS&media_id={id}"),
            token,
        )?;
    }
}
