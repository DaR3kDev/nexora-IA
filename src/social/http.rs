//! Requests to the networks: errors with the network's own explanation, and uploads that
//! read the file little by little, report progress and can be cancelled.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use ureq::Body;
use ureq::http::Response;

use crate::infra::download::USER_AGENT;
use crate::infra::process::{self, Cancelled};

/// How an upload is watched and stopped.
pub struct Progress<'a> {
    pub cancel: &'a AtomicBool,
    /// Share done (0–1) and what is happening.
    pub report: &'a dyn Fn(f32, &str),
}

impl Progress<'_> {
    pub fn check(&self) -> Result<()> {
        process::check(Some(self.cancel))
    }

    /// Waits without ignoring a cancellation.
    pub fn wait(&self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.check()?;
            std::thread::sleep(Duration::from_millis(100).min(time));
        }
        self.check()
    }
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_send_body(Some(Duration::from_secs(2 * 60 * 60)))
        .timeout_recv_response(Some(Duration::from_secs(5 * 60)))
        .timeout_recv_body(Some(Duration::from_secs(60)))
        // YouTube answers 308 to say how much of an upload it has. And no network sends
        // these requests, with their tokens, to another address.
        .max_redirects(0)
        .max_redirects_will_error(false)
        // The body of an error explains it.
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

#[cfg(test)]
thread_local! {
    /// Local server that stands in for every network.
    pub static FAKE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The address itself; in tests, the same path on the fake server.
pub fn url(address: &str) -> String {
    #[cfg(test)]
    if let Some(host) = address.strip_prefix("https://") {
        let base = FAKE.with(|f| f.borrow().clone());
        return format!("{}/{host}", base.expect("a test must not use the network"));
    }
    address.to_string()
}

/// What the network says went wrong, whatever its format.
fn explanation(body: &Value) -> Option<String> {
    let error = &body["error"];
    [
        &error["error_user_msg"],
        &error["message"],
        &body["error_description"],
        &body["detail"],
        &body["errors"][0]["message"],
        &body["debug_info"]["message"],
        &error["code"],
        error,
        &body["title"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .find(|t| !t.is_empty())
    .map(|t| t.chars().take(300).collect())
}

/// Reads the answer; an error carries the network's explanation.
pub fn json(response: Result<Response<Body>, ureq::Error>) -> Result<Value> {
    let mut response = response.context("No hay conexión con la red social")?;
    let status = response.status();
    let text = response
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let code = body["error"]["code"].as_str().unwrap_or_default();
    // TikTok answers "ok" as the error code when all went well.
    if status.is_success() && matches!(code, "" | "ok") {
        return Ok(body);
    }
    if code == "spam_risk_too_many_pending_share" {
        bail!("Tienes 5 borradores de TikTok sin publicar. Publica o borra alguno y repite");
    }
    let said = explanation(&body).unwrap_or_else(|| "sin explicación".into());
    match status.as_u16() {
        401 => bail!("La cuenta ya no da acceso ({said}). Vincúlala otra vez en «Cuentas»"),
        402 => bail!("Falta saldo en tu cuenta de desarrollador ({said})"),
        429 => {
            bail!("Se alcanzó el límite de publicaciones de esta red ({said}). Prueba más tarde")
        }
        n => bail!("La red respondió con un error {n}: {said}"),
    }
}

/// A stretch of a file, sent as a request body.
pub struct Part<'a> {
    file: io::Take<File>,
    /// Bytes of the whole upload already sent, and its size.
    sent: u64,
    total: u64,
    progress: &'a Progress<'a>,
}

impl<'a> Part<'a> {
    pub fn open(
        path: &Path,
        start: u64,
        length: u64,
        total: u64,
        progress: &'a Progress<'a>,
    ) -> Result<Self> {
        let mut file = File::open(path).context("No se pudo abrir el video")?;
        file.seek(SeekFrom::Start(start))?;
        Ok(Self {
            file: file.take(length),
            sent: start,
            total,
            progress,
        })
    }
}

impl Read for Part<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.progress.check().is_err() {
            return Err(io::Error::other(Cancelled));
        }
        let n = self.file.read(buf)?;
        self.sent += n as u64;
        // The last tenth is for the network to process the video.
        (self.progress.report)(
            0.9 * self.sent as f32 / self.total.max(1) as f32,
            "Subiendo el video…",
        );
        Ok(n)
    }
}

/// The format of the video, for the networks that only take the usual ones.
pub fn mime(path: &Path) -> Result<&'static str> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    Ok(match extension.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        _ => bail!(
            "Esta red no acepta videos .{extension}. Ábrelo en «Editar video» y guárdalo como MP4"
        ),
    })
}
