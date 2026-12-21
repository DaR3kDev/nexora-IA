//! Streaming HTTP downloads: 64 KB at a time to `<file>.part`, renamed at the end. Memory
//! use is constant whatever the size, and an interrupted download never leaves a broken
//! file behind.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::infra::process::check;

/// Generic client name: no personal data in requests.
pub const USER_AGENT: &str = "NexoraIA";

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// Everything but letters and digits escaped, as a URL needs.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Downloads `url` to `target`; `progress(mb_done, mb_total)` is called once per MB.
pub fn to_file(
    url: &str,
    target: &Path,
    progress: &dyn Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let response = agent()
        .get(url)
        .call()
        .with_context(|| format!("No se pudo descargar {url}"))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = std::path::PathBuf::from(part);
    let mut file = std::fs::File::create(&part)?;
    let mut reader = response.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done: u64 = 0;
    let mut last_mb = u64::MAX;
    loop {
        if let Err(e) = check(cancel) {
            drop(file);
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        let n = reader.read(&mut buf).context("Descarga interrumpida")?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        let mb = done / (1024 * 1024);
        if mb != last_mb {
            last_mb = mb;
            progress(mb, total / (1024 * 1024));
        }
    }
    file.sync_all()?;
    drop(file);
    if total > 0 && done != total {
        let _ = std::fs::remove_file(&part);
        bail!("Descarga incompleta ({done} de {total} bytes): {url}");
    }
    std::fs::rename(&part, target)?;
    Ok(())
}
