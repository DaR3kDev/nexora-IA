//! Updates of Nexora itself, from the project's GitHub releases.
//!
//! A release is tagged `nexora-vX.Y.Z` (or `vX.Y.Z`) and carries one executable per
//! platform, `NexoraIA-<os>-<arch>[.exe]`, plus `<that name>.sha256`; the CI workflow
//! publishes them. Its author then adds `<that name>.sig`, made with a key that is not on
//! GitHub (`packaging/firmar.sh`): a release without it is not offered. The app checks a few seconds after start and from the "Buscar
//! actualizaciones" button. Installing:
//!
//! 1. downloads the new executable next to the current one (`.part`, then verified with
//!    its SHA-256 and its signature — a file that does not match is deleted and nothing
//!    changes);
//! 2. renames the running executable to `NexoraIA.old[.exe]` (allowed even on Windows) and
//!    puts the new one in its place;
//! 3. starts the new version and closes this one. The `.old` file is deleted on the next
//!    start. If any step fails, the old executable is put back.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use nexora_ui::{Action, Bindings, Download, Toast, Ui};
use sha2::{Digest, Sha256};

use crate::app::notice;
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::{diagnostics, download};

/// GitHub repository with the releases ("owner/name"); `NEXORA_UPDATE_REPO` overrides it.
const REPOSITORY: &str = "DaR3kDev/nexora-IA";

/// The public half of the key that signs the releases, in hexadecimal.
const PUBLIC_KEY: &str = include_str!("../../packaging/firma.pub");

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// A newer release for this platform.
#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub checksum_url: String,
    pub signature_url: String,
}

fn repository() -> String {
    std::env::var("NEXORA_UPDATE_REPO").unwrap_or_else(|_| REPOSITORY.into())
}

/// "NexoraIA-windows-x86_64.exe", "NexoraIA-macos-aarch64", "NexoraIA-linux-x86_64".
pub fn asset_name() -> String {
    format!(
        "NexoraIA-{}-{}{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::consts::EXE_SUFFIX
    )
}

/// "nexora-v1.2.3" / "v1.2.3" / "1.2.3" → (1, 2, 3).
fn parse_version(tag: &str) -> Option<(u64, u64, u64)> {
    let v = tag
        .trim()
        .trim_start_matches("nexora-")
        .trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
        parts.next().flatten().unwrap_or(0),
    ))
}

fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Looks for a release newer than this build that has an executable for this platform.
pub fn check() -> Result<Option<Release>> {
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page=10",
        repository()
    );
    let releases: serde_json::Value = download::agent()
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .context(
            "No se pudo consultar GitHub (sin conexión, o el repositorio es privado o aún no \
             tiene versiones publicadas)",
        )?
        .body_mut()
        .read_json()?;
    Ok(newest(&releases))
}

/// The first release of the list that this computer can install.
fn newest(releases: &serde_json::Value) -> Option<Release> {
    let wanted = asset_name();
    let checksum = format!("{wanted}.sha256");
    let signature = format!("{wanted}.sig");
    for release in releases.as_array().into_iter().flatten() {
        if release["draft"].as_bool() == Some(true) || release["prerelease"].as_bool() == Some(true)
        {
            continue;
        }
        let Some(tag) = release["tag_name"].as_str() else {
            continue;
        };
        if !(tag.starts_with("nexora-v") || tag.starts_with('v')) || !is_newer(tag, CURRENT) {
            continue;
        }
        let assets = release["assets"].as_array().cloned().unwrap_or_default();
        let find = |name: &str| {
            assets
                .iter()
                .find(|a| a["name"] == name)
                .and_then(|a| a["browser_download_url"].as_str())
                .map(str::to_string)
        };
        let (Some(url), Some(checksum_url), Some(signature_url)) =
            (find(&wanted), find(&checksum), find(&signature))
        else {
            continue;
        };
        let notes = whats_new(release["body"].as_str().unwrap_or_default());
        return Some(Release {
            version: parse_version(tag)
                .map(|(a, b, c)| format!("{a}.{b}.{c}"))
                .unwrap_or_else(|| tag.to_string()),
            notes,
            url,
            checksum_url,
            signature_url,
        });
    }
    None
}

/// What changed, without the welcome and the downloads that `.github/release.sh` adds for GitHub.
fn whats_new(body: &str) -> String {
    let body = body.replace("\r\n", "\n");
    let news = match body.split_once("\n## Novedades\n") {
        Some((_, rest)) => rest.rsplit_once("\n---\n").map_or(rest, |(news, _)| news),
        None => &body,
    };
    news.trim().chars().take(2000).collect()
}

fn sha256_of(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    crate::infra::hash::feed(&mut file, &mut hasher)?;
    Ok(crate::infra::hash::hex(hasher.finalize()))
}

/// The `.old` path the running executable is moved to.
fn old_path(exe: &Path) -> PathBuf {
    exe.with_file_name(format!("NexoraIA.old{}", std::env::consts::EXE_SUFFIX))
}

/// Deletes the previous version left by an update (call at start-up).
pub fn clean_previous() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_path(&exe);
        if old.exists() && std::fs::remove_file(&old).is_ok() {
            diagnostics::write("actualización: versión anterior eliminada");
        }
    }
}

/// Downloads, verifies and swaps the executable; returns the path to start.
pub fn install(release: &Release, progress: &dyn Fn(u64, u64)) -> Result<PathBuf> {
    let exe = std::env::current_exe()?.canonicalize()?;
    replace(exe, release, PUBLIC_KEY, progress)
}

/// Whether `signature` says that this is the program of that version for this platform. An
/// older program, or that of another system, cannot pass for it.
fn signed(version: &str, sha256: &str, signature: &[u8], key: &str) -> Result<()> {
    let key = (0..key.trim().len() / 2)
        .map(|i| u8::from_str_radix(&key[i * 2..i * 2 + 2], 16))
        .collect::<Result<Vec<u8>, _>>()?;
    let message = format!("nexora-v{version} {sha256} {}", asset_name());
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message.as_bytes(), signature)
        .ok()
        .context("La firma de la nueva versión no es la de Nexora; no se instaló nada")
}

/// The downloaded file against its checksum and its signature.
fn verify(release: &Release, file: &Path, key: &str) -> Result<()> {
    let agent = download::agent();
    let expected = agent
        .get(&release.checksum_url)
        .call()
        .context("No se pudo descargar la suma de verificación")?
        .body_mut()
        .read_to_string()?;
    let expected = expected
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let actual = sha256_of(file)?;
    ensure!(
        expected.len() == 64 && actual == expected,
        "El archivo descargado no coincide con su suma de verificación; no se instaló nada"
    );
    let signature = agent
        .get(&release.signature_url)
        .call()
        .context("No se pudo descargar la firma")?
        .body_mut()
        .read_to_vec()?;
    signed(&release.version, &actual, &signature, key)
}

fn replace(
    exe: PathBuf,
    release: &Release,
    key: &str,
    progress: &dyn Fn(u64, u64),
) -> Result<PathBuf> {
    let dir = exe.parent().context("Carpeta del programa desconocida")?;
    let new = dir.join(format!("NexoraIA.new{}", std::env::consts::EXE_SUFFIX));
    download::to_file(&release.url, &new, progress, None).context(
        "No se pudo descargar la nueva versión (¿tienes permiso de escritura en la carpeta del programa?)",
    )?;

    if let Err(e) = verify(release, &new, key) {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
    }

    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).context("No se pudo apartar la versión actual")?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        // Put the running version back.
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&new);
        return Err(e).context("No se pudo colocar la nueva versión");
    }
    Ok(exe)
}

fn check_in_background(session: Shared, ui: Ui, quiet: bool) {
    thread::spawn(move || {
        if quiet {
            // Let the window and hardware detection settle first.
            thread::sleep(Duration::from_secs(4));
        }
        ui.update(|st| {
            st.update.busy = true;
            st.update.status = "Buscando actualizaciones…".into();
        });
        let result = check();
        let (available, notes, toast) = match &result {
            Ok(Some(r)) => (
                Some(r.version.clone()),
                r.notes.clone(),
                Toast::info(format!("Hay una versión nueva: {}", r.version))
                    .act("Actualizar ahora", Action::InstallUpdate),
            ),
            Ok(None) => (None, String::new(), Toast::done("Tienes la última versión")),
            Err(e) => {
                diagnostics::write(&format!("actualización: {e:#}"));
                let toast = notice::failed("No se pudo buscar la actualización", e);
                (None, String::new(), toast)
            }
        };
        session.guard().pending_update = result.ok().flatten();
        ui.update(move |st| {
            st.update.busy = false;
            st.update.available = available;
            st.update.notes = notes;
            st.update.status.clear();
            // The one at the start is not asked for: the bar already tells if there is one.
            if !quiet {
                st.toast(toast);
            }
        });
    });
}

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    clean_previous();
    ui.update(|st| st.update.current = CURRENT.into());
    check_in_background(session.clone(), ui.clone(), true);

    bindings.on(move |action, state, ui| {
        match action {
            Action::CheckUpdate => check_in_background(session.clone(), ui.clone(), false),
            Action::InstallUpdate => {
                if state.update.busy {
                    return true;
                }
                let Some(release) = session.guard().pending_update.clone() else {
                    return true;
                };
                if session.guard().running {
                    let toast = notice::blocked("Espera a que terminen los clips para actualizar");
                    ui.update(move |st| st.toast(toast));
                    return true;
                }
                let ui = ui.clone();
                let name = format!("Nexora {}", release.version);
                let download = Download::working(name, "Conectando…");
                ui.update(move |st| {
                    st.update.busy = true;
                    st.update.status.clear();
                    st.update.download = Some(download);
                });
                thread::spawn(move || {
                    let progress = |mb: u64, total: u64| {
                        ui.update(move |st| {
                            if let Some(d) = &mut st.update.download {
                                d.measure(mb, total);
                            }
                        });
                    };
                    match install(&release, &progress) {
                        Ok(exe) => {
                            diagnostics::write(&format!("actualizado a {}", release.version));
                            ui.update(|st| {
                                st.update.download = None;
                                st.update.status = "Reiniciando Nexora…".into();
                            });
                            let args: Vec<String> = std::env::args().skip(1).collect();
                            if std::process::Command::new(&exe).args(args).spawn().is_ok() {
                                std::process::exit(0);
                            }
                            ui.update(|st| {
                                st.update.busy = false;
                                st.update.status.clear();
                                st.toast(Toast::need("Nexora ya está actualizada").text(
                                    "Ciérrala y vuelve a abrirla para usar la versión nueva",
                                ));
                            });
                        }
                        Err(e) => {
                            diagnostics::write(&format!("actualización: {e:#}"));
                            let toast = notice::failed("No se pudo actualizar", &e)
                                .act("Reintentar", Action::InstallUpdate);
                            ui.update(move |st| {
                                st.update.busy = false;
                                st.update.download = None;
                                st.update.status.clear();
                                st.toast(toast);
                            });
                        }
                    }
                });
            }
            _ => return false,
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(parse_version("nexora-v1.10.2"), Some((1, 10, 2)));
        assert_eq!(parse_version("v2"), Some((2, 0, 0)));
        assert!(is_newer("nexora-v0.10.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("latest", "0.2.0"));
    }

    #[test]
    fn the_app_shows_only_the_news() {
        let page = "## Hola\r\n\r\nDescargas\r\n\r\n## Novedades\r\n\r\n- Algo nuevo\r\n\r\n---\r\n\r\nGracias";
        assert_eq!(whats_new(page), "- Algo nuevo");
        assert_eq!(whats_new("Solo esto"), "Solo esto");
        let script = include_str!("../../.github/release.sh").replace("\r\n", "\n");
        assert_eq!(whats_new(&script), "$notes");
    }

    #[test]
    fn asset_name_matches_ci() {
        let name = asset_name();
        assert!(name.starts_with("NexoraIA-"));
        assert!(name.contains(std::env::consts::ARCH));
    }

    fn published(tag: &str, address: &str) -> serde_json::Value {
        let name = asset_name();
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false, "body": "Novedades",
            "assets": [
                { "name": "NexoraIA-otro", "browser_download_url": "http://no" },
                { "name": name, "browser_download_url": format!("{address}/app") },
                { "name": format!("{name}.sha256"), "browser_download_url": format!("{address}/sum") },
                { "name": format!("{name}.sig"), "browser_download_url": format!("{address}/sig") },
            ],
        })
    }

    #[test]
    fn only_a_newer_release_for_this_computer_is_offered() {
        let mut draft = published("nexora-v99.0.0", "http://d");
        draft["draft"] = true.into();
        let mut other = published("nexora-v98.0.0", "http://o");
        other["assets"].as_array_mut().unwrap().truncate(1);
        let good = published("nexora-v97.1.0", "http://g");
        let found = newest(&serde_json::json!([draft, other, good])).unwrap();
        assert_eq!(
            (found.version.as_str(), found.url.as_str()),
            ("97.1.0", "http://g/app")
        );
        assert_eq!(found.checksum_url, "http://g/sum");
        let mut unsigned = published("nexora-v97.0.0", "http://u");
        unsigned["assets"].as_array_mut().unwrap().truncate(3);
        assert!(newest(&serde_json::json!([unsigned])).is_none());

        let same = published(&format!("nexora-v{CURRENT}"), "http://s");
        assert!(newest(&serde_json::json!([same])).is_none());
        // What GitHub answers when it does not find the repository.
        assert!(newest(&serde_json::json!({ "message": "Not Found" })).is_none());
    }

    /// Serves a release from this computer: `/app`, `/sum` and `/sig`.
    fn server(app: &'static [u8], sum: String, signature: Vec<u8>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                let body = match &first {
                    f if f.contains("/app") => app,
                    f if f.contains("/sum") => sum.as_bytes(),
                    _ => &signature,
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        address
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn the_program_is_replaced_only_by_what_was_signed() {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
        let dir = std::env::temp_dir().join(format!("nexora-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(format!("NexoraIA{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&exe, b"vieja").unwrap();
        let ours = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let other = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        let public = hex(ours.public_key().as_ref());
        let right = hex(&Sha256::digest(b"nueva"));
        let update = |sum: &str, version: &str, pair: &Ed25519KeyPair| {
            let name = asset_name();
            let signature = pair.sign(format!("nexora-v{version} {right} {name}").as_bytes());
            // As `sha256sum` writes it on Windows.
            let sum = format!("{sum} *{name}\n");
            let address = server(b"nueva", sum, signature.as_ref().to_vec());
            let releases = serde_json::json!([published("nexora-v99.0.0", &address)]);
            replace(
                exe.clone(),
                &newest(&releases).unwrap(),
                &public,
                &|_, _| {},
            )
        };

        for (sum, version, pair, why) in [
            ("0".repeat(64), "99.0.0", &ours, "no coincide"),
            (right.clone(), "99.0.0", &other, "firma"),
            // An old one published again as new.
            (right.clone(), "98.0.0", &ours, "firma"),
        ] {
            let error = update(&sum, version, pair).unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
            assert_eq!(std::fs::read(&exe).unwrap(), b"vieja");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        }

        assert_eq!(update(&right, "99.0.0", &ours).unwrap(), exe);
        assert_eq!(std::fs::read(&exe).unwrap(), b"nueva");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"vieja");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What `packaging/firmar.sh` made, with the key of the releases:
    /// `NEXORA_SIG=<folder> cargo test the_script -- --ignored`.
    #[test]
    #[ignore = "needs the private key"]
    fn the_script_signs_what_the_app_checks() {
        let dir = PathBuf::from(std::env::var("NEXORA_SIG").unwrap());
        let signature = std::fs::read(dir.join(format!("{}.sig", asset_name()))).unwrap();
        signed("0.0.1", &"a".repeat(64), &signature, PUBLIC_KEY).unwrap();
        assert!(signed("0.0.2", &"a".repeat(64), &signature, PUBLIC_KEY).is_err());
    }
}
