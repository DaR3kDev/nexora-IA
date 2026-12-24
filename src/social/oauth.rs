//! Permission granted in the user's browser: the network's own page asks for the password,
//! and Nexora only receives a code at a local address (OAuth 2.0 with PKCE).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::account::Keys;
use super::http::{agent, json, url};
use super::network::Network;
use crate::infra::download::encode;
use crate::infra::process::check;

const PORT: u16 = 8934;
/// Fixed, because TikTok and X only accept an address registered beforehand.
pub const REDIRECT: &str = "http://127.0.0.1:8934/callback/";
const PATIENCE: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    pub access: String,
    /// Some networks replace it on every use; `None` = the old one is still good.
    pub refresh: Option<String>,
    pub lasts: Duration,
}

struct Endpoints {
    authorize: &'static str,
    token: &'static str,
    scope: &'static str,
    /// Without this permission nothing can be published.
    needed: &'static str,
}

fn endpoints(network: Network) -> Result<Endpoints> {
    Ok(match network {
        Network::YouTube => Endpoints {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth",
            token: "https://oauth2.googleapis.com/token",
            scope: "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly",
            needed: "youtube.upload",
        },
        Network::TikTok => Endpoints {
            authorize: "https://www.tiktok.com/v2/auth/authorize/",
            token: "https://open.tiktokapis.com/v2/oauth/token/",
            scope: "user.info.basic,video.upload",
            needed: "video.upload",
        },
        Network::X => Endpoints {
            authorize: "https://x.com/i/oauth2/authorize",
            token: "https://api.x.com/2/oauth2/token",
            scope: "tweet.read tweet.write users.read media offline.access",
            needed: "tweet.write",
        },
        Network::Instagram => bail!("Instagram se vincula con un token"),
    })
}

/// Unguessable text, made of characters that a URL allows.
fn random() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| anyhow::anyhow!("El sistema no dio números al azar: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn challenge(network: Network, verifier: &str) -> String {
    let hash = Sha256::digest(verifier.as_bytes());
    match network {
        // TikTok departs from the standard for desktop apps.
        Network::TikTok => crate::infra::hash::hex(hash),
        _ => URL_SAFE_NO_PAD.encode(hash),
    }
}

pub fn authorize_url(network: Network, keys: &Keys, state: &str, verifier: &str) -> Result<String> {
    let e = endpoints(network)?;
    let id = if network == Network::TikTok {
        "client_key"
    } else {
        "client_id"
    };
    let challenge = challenge(network, verifier);
    let mut query = vec![
        (id, keys.id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT),
        ("scope", e.scope),
        ("state", state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ];
    if network == Network::YouTube {
        // Without these Google may not give a token that lasts.
        query.extend([("access_type", "offline"), ("prompt", "consent")]);
    }
    let query: Vec<String> = query
        .into_iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
    Ok(format!("{}?{}", e.authorize, query.join("&")))
}

fn tokens(network: Network, keys: &Keys, form: &[(&str, &str)]) -> Result<Tokens> {
    let e = endpoints(network)?;
    let id = if network == Network::TikTok {
        "client_key"
    } else {
        "client_id"
    };
    let mut fields = vec![(id, keys.id.as_str())];
    if !keys.secret.is_empty() {
        fields.push(("client_secret", &keys.secret));
    }
    fields.extend_from_slice(form);
    let answer = json(agent().post(url(e.token)).send_form(fields))?;
    // TikTok reports a rejected code with a 200 status.
    if let Some(error) = answer["error"].as_str().filter(|t| !t.is_empty()) {
        let said = answer["error_description"].as_str().unwrap_or(error);
        bail!("La red no dio el acceso: {said}");
    }
    if let Some(scope) = answer["scope"].as_str() {
        ensure!(
            scope.contains(e.needed),
            "Falta el permiso para subir videos. Vincula otra vez y marca todas las casillas"
        );
    }
    let text = |key: &str| {
        answer[key]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(String::from)
    };
    Ok(Tokens {
        access: text("access_token").context("La red no envió el acceso")?,
        refresh: text("refresh_token"),
        lasts: Duration::from_secs(answer["expires_in"].as_u64().unwrap_or(3600)),
    })
}

pub fn exchange(network: Network, keys: &Keys, code: &str, verifier: &str) -> Result<Tokens> {
    tokens(
        network,
        keys,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
        ],
    )
}

pub fn refresh(network: Network, keys: &Keys, token: &str) -> Result<Tokens> {
    tokens(
        network,
        keys,
        &[("grant_type", "refresh_token"), ("refresh_token", token)],
    )
    .context("No se pudo renovar el acceso. Si sigue pasando, vincula la cuenta otra vez")
}

/// Value of a parameter in "/callback/?code=…&state=…", decoded.
pub fn parameter(target: &str, name: &str) -> Option<String> {
    let query = target.split_once('?')?.1;
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)?
        .1;
    let mut out = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let digit = |b: Option<u8>| (b? as char).to_digit(16);
                (digit(bytes.next())? * 16 + digit(bytes.next())?) as u8
            }
            other => other,
        });
    }
    String::from_utf8(out).ok()
}

/// What the browser asks for: "/callback/?…". `None` if it sent nothing useful.
fn requested(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match stream.read(&mut buf) {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => return None,
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut words = head.lines().next()?.split(' ');
    (words.next()? == "GET").then(|| words.next().map(String::from))?
}

fn answer(stream: &mut TcpStream, status: &str, message: &str) {
    let page = format!(
        "<!doctype html><html lang=\"es\"><meta charset=\"utf-8\"><title>Nexora IA</title>\
         <body style=\"font-family:system-ui;background:#0f1115;color:#e8eaef;display:grid;\
         place-items:center;height:100vh;margin:0\"><p style=\"font-size:20px\">{message}</p>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
}

/// Waits for the browser to come back with the code. Requests without the right `state`
/// are not from this attempt and are ignored.
fn code(listener: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<String> {
    listener.set_nonblocking(true)?;
    let start = Instant::now();
    loop {
        check(Some(cancel))?;
        ensure!(
            start.elapsed() < PATIENCE,
            "Pasaron 5 minutos sin respuesta del navegador. Pulsa «Vincular» para repetir"
        );
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(target) = requested(&mut stream) else {
            continue;
        };
        if !target.starts_with("/callback") || parameter(&target, "state").as_deref() != Some(state)
        {
            answer(&mut stream, "404 Not Found", "Nada por aquí.");
            continue;
        }
        if let Some(code) = parameter(&target, "code") {
            answer(
                &mut stream,
                "200 OK",
                "Listo. Ya puedes cerrar esta pestaña y volver a Nexora IA.",
            );
            return Ok(code);
        }
        answer(
            &mut stream,
            "200 OK",
            "No se dio el permiso. Vuelve a Nexora IA para intentarlo otra vez.",
        );
        let why = parameter(&target, "error_description")
            .or_else(|| parameter(&target, "error"))
            .unwrap_or_else(|| "no se dio el permiso".into());
        bail!("La red no vinculó la cuenta: {why}");
    }
}

/// The whole permission dance. `open` shows a page in the user's browser.
pub fn authorize(
    network: Network,
    keys: &Keys,
    cancel: &AtomicBool,
    open: &dyn Fn(&str) -> Result<()>,
) -> Result<Tokens> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).with_context(|| {
        format!(
            "Otro programa usa el puerto {PORT}, que hace falta para vincular. Ciérralo y repite"
        )
    })?;
    let (state, verifier) = (random()?, random()?);
    open(&authorize_url(network, keys, &state, &verifier)?)?;
    let code = code(&listener, &state, cancel)?;
    exchange(network, keys, &code, &verifier)
}

/// The account's data as the network sends it, for a token.
pub fn get(address: &str, access: &str) -> Result<Value> {
    json(
        agent()
            .get(url(address))
            .header("Authorization", format!("Bearer {access}"))
            .call(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `code` says when the browser asks for `target`, and the page it shows.
    fn visit(target: &'static str) -> (Result<String>, String) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let browser = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            write!(stream, "GET {target} HTTP/1.1\r\n\r\n").unwrap();
            let mut page = String::new();
            stream.read_to_string(&mut page).unwrap();
            page
        });
        let code = code(&listener, "mio", &AtomicBool::new(false));
        (code, browser.join().unwrap())
    }

    #[test]
    fn a_refusal_is_explained() {
        let (code, page) = visit("/callback/?state=mio&error=access_denied");
        assert!(code.unwrap_err().to_string().contains("access_denied"));
        assert!(page.contains("No se dio el permiso"));
    }

    #[test]
    fn waiting_for_the_browser_can_be_cancelled() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let error = code(&listener, "mio", &AtomicBool::new(true)).unwrap_err();
        assert!(crate::infra::process::is_cancelled(&error));
    }

    #[test]
    fn parameters_are_decoded_and_broken_ones_ignored() {
        let read = |target| parameter(target, "code");
        assert_eq!(
            read("/callback/?a=1&code=x%2Fy+z").as_deref(),
            Some("x/y z")
        );
        for broken in [
            "/callback/",
            "/callback/?state=1",
            "/?code=%4",
            "/?code=%FF",
        ] {
            assert_eq!(read(broken), None, "{broken}");
        }
    }

    #[test]
    fn instagram_has_no_browser_permission() {
        let keys = Keys {
            id: "id".into(),
            secret: String::new(),
        };
        assert!(authorize_url(Network::Instagram, &keys, "s", "v").is_err());
        let google = authorize_url(Network::YouTube, &keys, "s", "v").unwrap();
        assert!(google.contains("access_type=offline"), "{google}");
        let tiktok = authorize_url(Network::TikTok, &keys, "s", "v").unwrap();
        assert!(tiktok.contains("client_key=id"), "{tiktok}");
    }
}
