//! Instagram Reels through the Facebook Graph API. Meta only documents the upload of local
//! files for this login, so the account is linked with a token of the user's Facebook page.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use ureq::SendBody;

use super::account::{Account, Keys};
use super::http::{self, Part, Progress, agent, url};
use super::oauth;
use super::post::{Post, Published};

const GRAPH: &str = "https://graph.facebook.com/v27.0";
const MAX_BYTES: u64 = 300 * 1024 * 1024;

/// Changes the pasted token for one that lasts, and finds the Instagram of its page.
pub fn link(keys: &Keys, token: &str) -> Result<Account> {
    let answer = http::json(
        agent()
            .post(url(&format!("{GRAPH}/oauth/access_token")))
            .send_form([
                ("grant_type", "fb_exchange_token"),
                ("client_id", keys.id.as_str()),
                ("client_secret", keys.secret.as_str()),
                ("fb_exchange_token", token),
            ]),
    )?;
    let lasting = answer["access_token"]
        .as_str()
        .context("Meta no aceptó el token")?;
    let pages = oauth::get(
        &format!(
            "{GRAPH}/me/accounts?limit=100&fields=access_token,instagram_business_account%7Bid,username%7D"
        ),
        lasting,
    )?;
    find(&pages).context(
        "Ese token no llega a ningún Instagram profesional. Revisa que esté conectado a tu página \
         de Facebook y que el token tenga los cuatro permisos",
    )
}

fn find(pages: &Value) -> Option<Account> {
    pages["data"].as_array()?.iter().find_map(|page| {
        let instagram = &page["instagram_business_account"];
        Some(Account {
            name: format!("@{}", instagram["username"].as_str()?),
            user: instagram["id"].as_str()?.into(),
            token: page["access_token"].as_str()?.into(),
        })
    })
}

pub fn publish(
    token: &str,
    user: &str,
    post: &Post,
    size: u64,
    progress: &Progress,
) -> Result<Published> {
    ensure!(
        http::mime(&post.file)? != "video/webm",
        "Instagram solo acepta MP4 o MOV. Ábrelo en «Editar video» y guárdalo como MP4"
    );
    ensure!(size <= MAX_BYTES, "Instagram acepta videos de hasta 300 MB");
    let call = |path: String, body: Value| {
        http::json(
            agent()
                .post(url(&format!("{GRAPH}/{path}")))
                .header("Authorization", format!("Bearer {token}"))
                .send_json(body),
        )
    };
    let container = call(
        format!("{user}/media"),
        json!({
            "media_type": "REELS",
            "upload_type": "resumable",
            "caption": post.instagram_caption(),
        }),
    )?;
    let id = container["id"]
        .as_str()
        .context("Instagram no aceptó la subida")?;

    let mut part = Part::open(&post.file, 0, size, size, progress)?;
    let sent = agent()
        .post(url(&format!(
            "https://rupload.facebook.com/ig-api-upload/v27.0/{id}"
        )))
        .header("Authorization", format!("OAuth {token}"))
        .header("offset", "0")
        .header("file_size", size.to_string())
        .header("Content-Type", "application/octet-stream")
        .header("Content-Length", size.to_string())
        .send(SendBody::from_reader(&mut part));
    progress.check()?;
    http::json(sent)?;

    (progress.report)(0.92, "Instagram está procesando el video…");
    let mut ready = false;
    for _ in 0..60 {
        let state = oauth::get(&format!("{GRAPH}/{id}?fields=status_code,status"), token)?;
        match state["status_code"].as_str().unwrap_or_default() {
            "FINISHED" => {
                ready = true;
                break;
            }
            "ERROR" | "EXPIRED" => bail!(
                "Instagram rechazó el video: {}",
                state["status"].as_str().unwrap_or("no dijo por qué")
            ),
            _ => progress.wait(Duration::from_secs(10))?,
        }
    }
    ensure!(
        ready,
        "Instagram tardó más de 10 minutos en procesar el video. No se publicó"
    );
    progress.check()?;
    let media = call(format!("{user}/media_publish"), json!({"creation_id": id}))?;
    // It is already public: failing to get the link is not a failure.
    let url = media["id"]
        .as_str()
        .and_then(|id| oauth::get(&format!("{GRAPH}/{id}?fields=permalink"), token).ok())
        .and_then(|m| m["permalink"].as_str().map(String::from));
    Ok(Published {
        url,
        note: "Publicado como Reel.".into(),
    })
}
