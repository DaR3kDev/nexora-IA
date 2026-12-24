//! Streaming HTTP downloads: 64 KB at a time to `<file>.part`, renamed at the end. Memory
//! use is constant whatever the size, and an interrupted download never leaves a broken
//! file behind. One whose checksum is known goes on where it was cut, even after closing
//! the app: the checksum tells if both halves belong together.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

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
    to_file_checked(url, target, None, progress, cancel)
}

/// The same; with the SHA-256 the file must have, another one is deleted.
pub fn to_file_checked(
    url: &str,
    target: &Path,
    sha256: Option<&str>,
    progress: &dyn Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = std::path::PathBuf::from(part);
    let mut hasher = sha256.map(|_| Sha256::new());
    let have = match &mut hasher {
        Some(hasher) => std::fs::File::open(&part)
            .and_then(|mut file| crate::infra::hash::feed(&mut file, hasher))
            .unwrap_or(0),
        None => 0,
    };
    let mut request = agent().get(url);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let response = match request.call() {
        // There is nothing after what we have: it is whole, or it is not this file.
        Err(ureq::Error::StatusCode(416)) if have > 0 => {
            std::fs::remove_file(&part)?;
            return to_file_checked(url, target, sha256, progress, cancel);
        }
        response => response.with_context(|| format!("No se pudo descargar {url}"))?,
    };
    // A server that cannot go on sends the file from the beginning.
    let resumed = have > 0 && response.status() == 206;
    let start = if resumed { have } else { 0 };
    let mut file = if resumed {
        std::fs::OpenOptions::new().append(true).open(&part)?
    } else {
        hasher = sha256.map(|_| Sha256::new());
        std::fs::File::create(&part)?
    };
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(0, |rest| start + rest);
    let mut reader = response.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = start;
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
        if let Some(hasher) = &mut hasher {
            hasher.update(&buf[..n]);
        }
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
        if sha256.is_none() {
            let _ = std::fs::remove_file(&part);
        }
        bail!("Descarga incompleta ({done} de {total} bytes): {url}");
    }
    if let (Some(hasher), Some(expected)) = (hasher, sha256)
        && !crate::infra::hash::hex(hasher.finalize()).eq_ignore_ascii_case(expected)
    {
        let _ = std::fs::remove_file(&part);
        bail!("El archivo descargado no es el esperado y se borró: {url}");
    }
    std::fs::rename(&part, target)?;
    Ok(())
}

#[test]
fn a_file_that_is_not_the_expected_one_is_deleted() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/x", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut socket, _) = server.accept().unwrap();
            let _ = socket.read(&mut [0; 4096]);
            let _ = socket.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhola",
            );
        }
    });
    let dir = std::env::temp_dir().join(format!("nexora-sum-{}", std::process::id()));
    let target = dir.join("modelo.bin");
    let get = |sum: &str| to_file_checked(&url, &target, Some(sum), &|_, _| {}, None);
    assert!(get(&"0".repeat(64)).is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    get("b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"hola");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cut_download_goes_on_where_it_was() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/x", server.local_addr().unwrap());
    // The connection is cut halfway, then the rest is asked for. The third time what is
    // there is already whole, and the server has nothing else; the last one starts again.
    let answers = [
        ("200 OK", 4, "ho"),
        ("206 Partial Content", 2, "la"),
        ("416 Range Not Satisfiable", 0, ""),
        ("200 OK", 4, "hola"),
    ];
    let asked = std::thread::spawn(move || {
        answers.map(|(status, length, body)| {
            let (mut socket, _) = server.accept().unwrap();
            let mut request = [0; 4096];
            let n = socket.read(&mut request).unwrap();
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            socket.write_all(head.as_bytes()).unwrap();
            String::from_utf8_lossy(&request[..n])
                .to_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("range: ").map(str::to_string))
        })
    });
    let dir = std::env::temp_dir().join(format!("nexora-range-{}", std::process::id()));
    let (target, part) = (dir.join("modelo.bin"), dir.join("modelo.bin.part"));
    let sum = "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79";
    let get = || to_file_checked(&url, &target, Some(sum), &|_, _| {}, None);
    assert!(get().is_err());
    assert_eq!(std::fs::read(&part).unwrap(), b"ho");
    get().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"hola");
    std::fs::write(&part, b"hola").unwrap();
    get().unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"hola");
    let asked = asked.join().unwrap();
    let range = |text: &str| Some(text.to_string());
    assert_eq!(asked, [None, range("bytes=2-"), range("bytes=4-"), None]);
    let _ = std::fs::remove_dir_all(&dir);
}
