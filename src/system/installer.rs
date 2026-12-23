//! One-click installation of the external tools Nexora needs.
//!
//! | Tool        | Windows                          | macOS                 | Linux                          |
//! |-------------|----------------------------------|-----------------------|--------------------------------|
//! | FFmpeg      | `winget install Gyan.FFmpeg`     | `brew install ffmpeg` | `pkexec apt/dnf/pacman/zypper` |
//! | whisper.cpp | official zip (CUDA or CPU)       | `brew install whisper-cpp` | official `tar.gz`         |
//! | Ollama      | `winget install Ollama.Ollama`   | download page         | download page                  |
//!
//! Whatever cannot be done automatically opens the official download page instead, so the
//! user is always taken to the next step. whisper.cpp goes to `<data>/bin`, which
//! `process::find` searches, so no PATH change or restart is needed.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::ai::{Ollama, whisper};
use crate::infra::{download, home, process};
use crate::system::profile::{Accel, Profile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Ffmpeg,
    Whisper,
    Ollama,
}

/// What an install attempt did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    /// Ollama was installed but stopped; it is running now.
    Started,
    /// Could not be done here: the download page was opened.
    OpenedPage(&'static str),
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "FFmpeg",
            Tool::Whisper => "whisper.cpp",
            Tool::Ollama => "Ollama",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "https://ffmpeg.org/download.html",
            Tool::Whisper => "https://github.com/ggml-org/whisper.cpp/releases",
            Tool::Ollama if cfg!(target_os = "macos") => "https://ollama.com/download/mac",
            Tool::Ollama if cfg!(target_os = "linux") => "https://ollama.com/download/linux",
            Tool::Ollama => "https://ollama.com/download",
        }
    }

    /// Label of the button for this tool when it is missing.
    pub fn fix_label(self) -> &'static str {
        if self == Tool::Ollama && process::find("ollama").is_some() {
            "Iniciar"
        } else if can_install(self) {
            "Instalar"
        } else {
            "Ir a descargar"
        }
    }
}

fn has(program: &str) -> bool {
    process::find(program).is_some()
}

/// Linux package manager: (program, install arguments).
fn linux_package_manager() -> Option<(&'static str, &'static [&'static str])> {
    [
        ("apt-get", &["install", "-y"][..]),
        ("dnf", &["install", "-y"][..]),
        ("pacman", &["-S", "--noconfirm"][..]),
        ("zypper", &["install", "-y"][..]),
    ]
    .into_iter()
    .find(|(pm, _)| has(pm))
}

/// Whether this tool can be installed without leaving the app.
pub fn can_install(tool: Tool) -> bool {
    match tool {
        Tool::Ffmpeg if cfg!(windows) => has("winget"),
        Tool::Ffmpeg if cfg!(target_os = "macos") => has("brew"),
        Tool::Ffmpeg => has("pkexec") && linux_package_manager().is_some(),
        Tool::Whisper if cfg!(target_os = "macos") => has("brew"),
        Tool::Whisper => whisper_asset(false).is_some(),
        Tool::Ollama => cfg!(windows) && has("winget"),
    }
}

/// Installs one tool, or opens its download page when that is not possible.
/// `progress(mb_done, mb_total)` is only called for what is downloaded here.
pub fn install(
    tool: Tool,
    profile: &Profile,
    log: &dyn Fn(String),
    progress: &dyn Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<Outcome> {
    if tool == Tool::Ollama && has("ollama") {
        start_ollama(log)?;
        return Ok(Outcome::Started);
    }
    if !can_install(tool) {
        open_page(tool);
        return Ok(Outcome::OpenedPage(tool.page()));
    }
    match tool {
        Tool::Ffmpeg => install_ffmpeg(log)?,
        Tool::Whisper => install_whisper(profile, log, progress, cancel)?,
        Tool::Ollama => {
            winget("Ollama.Ollama", log)?;
            start_ollama(log)?;
        }
    }
    Ok(Outcome::Installed)
}

fn open_page(tool: Tool) {
    let _ = open::that_detached(tool.page());
}

/// Runs an installer command; its output goes to the log.
fn run(program: &str, args: &[&str], log: &dyn Fn(String)) -> Result<()> {
    log(format!("$ {program} {}", args.join(" ")));
    let path = process::find(program).unwrap_or_else(|| PathBuf::from(program));
    let output = process::command(path)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .with_context(|| format!("No se pudo ejecutar {program}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines().filter(|l| !l.trim().is_empty()).rev().take(3) {
        crate::infra::diagnostics::write(line.trim());
    }
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let tail: String = err
            .chars()
            .rev()
            .take(400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        bail!(
            "{program} terminó con error ({}): {}",
            output.status,
            tail.trim()
        );
    }
    Ok(())
}

fn winget(id: &str, log: &dyn Fn(String)) -> Result<()> {
    run(
        "winget",
        &[
            "install",
            "--exact",
            "--id",
            id,
            "--silent",
            "--accept-source-agreements",
            "--accept-package-agreements",
            "--disable-interactivity",
        ],
        log,
    )
}

fn install_ffmpeg(log: &dyn Fn(String)) -> Result<()> {
    if cfg!(windows) {
        winget("Gyan.FFmpeg", log)
    } else if cfg!(target_os = "macos") {
        run("brew", &["install", "ffmpeg"], log)
    } else {
        let (pm, args) = linux_package_manager().context("No hay gestor de paquetes conocido")?;
        // pkexec shows the system's own password dialog; Nexora never sees the password.
        let mut all = vec![pm];
        all.extend_from_slice(args);
        all.push("ffmpeg");
        run("pkexec", &all, log)
    }
}

// ------------------------------------------------------------------ whisper.cpp

/// Release asset for this platform; `cpu_only` skips the CUDA build.
fn whisper_asset(cpu_only: bool) -> Option<&'static str> {
    if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            Some("whisper-bin-win-cpu-arm64.zip")
        } else if cpu_only {
            Some("whisper-bin-x64.zip")
        } else {
            Some("whisper-bin-win-cuda-12.4.0-x64.zip")
        }
    } else if cfg!(target_os = "linux") {
        if cfg!(target_arch = "aarch64") {
            Some("whisper-bin-ubuntu-arm64.tar.gz")
        } else if cfg!(target_arch = "x86_64") {
            Some("whisper-bin-ubuntu-x64.tar.gz")
        } else {
            None
        }
    } else {
        None
    }
}

/// Finds the newest release that ships `asset` (binary builds are published in their own
/// releases, not always the latest one), and its SHA-256 if GitHub gives it.
fn find_asset(asset: &str) -> Result<(String, Option<String>)> {
    let releases: serde_json::Value = download::agent()
        .get("https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15")
        .header("Accept", "application/vnd.github+json")
        .call()
        .context("No se pudo consultar las versiones de whisper.cpp")?
        .body_mut()
        .read_json()?;
    releases
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| r["assets"].as_array().into_iter().flatten())
        .find(|a| a["name"] == asset)
        .and_then(|a| {
            let sum = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"));
            let url = a["browser_download_url"].as_str()?;
            Some((url.to_string(), sum.map(str::to_string)))
        })
        .with_context(|| format!("No hay una versión publicada con {asset}"))
}

fn install_whisper(
    profile: &Profile,
    log: &dyn Fn(String),
    progress: &dyn Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    if cfg!(target_os = "macos") {
        return run("brew", &["install", "whisper-cpp"], log);
    }
    let gpu = profile.accel == Accel::Cuda;
    let first = whisper_asset(!gpu).context("No hay binario de whisper.cpp para este sistema")?;
    match download_whisper_build(first, log, progress, cancel) {
        Ok(()) if whisper_runs() => Ok(()),
        // Stopped by the user: the other version is not what they want either.
        Err(e) if process::is_cancelled(&e) => Err(e),
        result => {
            if let Err(e) = &result {
                log(format!("   {e:#}"));
            }
            let cpu = whisper_asset(true).unwrap_or(first);
            if cpu == first {
                result?;
                bail!("whisper.cpp se descargó pero no arranca en este equipo");
            }
            log("   La versión para GPU no funcionó; instalando la versión para CPU…".into());
            download_whisper_build(cpu, log, progress, cancel)?;
            if !whisper_runs() {
                bail!("whisper.cpp se descargó pero no arranca en este equipo");
            }
            Ok(())
        }
    }
}

fn whisper_runs() -> bool {
    whisper::locate().is_some_and(|exe| {
        process::command(exe)
            .arg("--help")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            // Usage errors are fine; a missing DLL or library is not (Windows reports it
            // as a large negative code, Unix as 127).
            .is_ok_and(|s| matches!(s.code(), Some(0..=2)))
    })
}

fn download_whisper_build(
    asset: &str,
    log: &dyn Fn(String),
    progress: &dyn Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<()> {
    let (url, sum) = find_asset(asset)?;
    let archive = home::temp_dir().join(asset);
    log(format!("   Descargando {asset}…"));
    download::to_file_checked(
        &url,
        &archive,
        sum.as_deref(),
        &|mb, total| {
            progress(mb, total);
            if mb % 10 == 0 {
                log(format!("   {mb} / {total} MB"));
            }
        },
        cancel,
    )?;
    let bin = home::bin_dir();
    std::fs::create_dir_all(&bin)?;
    let extracted = if asset.ends_with(".zip") {
        extract_zip(&archive, &bin)
    } else {
        extract_tar_gz(&archive, &bin)
    };
    let _ = std::fs::remove_file(&archive);
    let count = extracted?;
    log(format!(
        "   {count} archivo(s) instalados en {}",
        bin.display()
    ));
    Ok(())
}

/// Only the file name is kept (archives put the binaries in a sub-folder); DLLs and
/// shared libraries end up next to the executable, where the loader finds them.
fn flat_target(dir: &Path, entry: &Path) -> Option<PathBuf> {
    let name = entry.file_name()?;
    let name = Path::new(name);
    // Never write outside `dir`.
    (name.components().count() == 1).then(|| dir.join(name))
}

fn extract_zip(archive: &Path, dir: &Path) -> Result<usize> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    let mut count = 0;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        if file.is_dir() {
            continue;
        }
        let Some(entry) = file.enclosed_name() else {
            continue;
        };
        let Some(target) = flat_target(dir, &entry) else {
            continue;
        };
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut file, &mut out)?;
        count += 1;
    }
    Ok(count)
}

fn extract_tar_gz(archive: &Path, dir: &Path) -> Result<usize> {
    let gz = flate2::read::GzDecoder::new(std::fs::File::open(archive)?);
    let mut tar = tar::Archive::new(gz);
    let mut count = 0;
    for entry in tar.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path()?.into_owned();
        let Some(target) = flat_target(dir, &path) else {
            continue;
        };
        entry.unpack(&target)?;
        count += 1;
    }
    Ok(count)
}

// ------------------------------------------------------------------ Ollama

/// Starts Ollama if it is installed but stopped, and waits until it answers.
fn start_ollama(log: &dyn Fn(String)) -> Result<()> {
    let ollama = Ollama::new();
    if ollama.is_running() {
        return Ok(());
    }
    log("   Iniciando Ollama…".into());
    let desktop_app = std::env::var_os("LOCALAPPDATA")
        .map(|d| {
            PathBuf::from(d)
                .join("Programs")
                .join("Ollama")
                .join("ollama app.exe")
        })
        .filter(|p| cfg!(windows) && p.is_file());
    let spawned = match desktop_app {
        Some(app) => process::command(app).spawn(),
        None => {
            let exe = process::find("ollama").context("No se encontró ollama")?;
            process::command(exe)
                .arg("serve")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        }
    };
    spawned.context("No se pudo iniciar Ollama")?;
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        if ollama.is_running() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(750));
    }
    bail!("Ollama no respondió tras iniciarlo; ábrelo desde el menú de inicio")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_entries_are_flattened_inside_the_folder() {
        let dir = Path::new("bin");
        assert_eq!(
            flat_target(dir, Path::new("Release/whisper-cli.exe")),
            Some(dir.join("whisper-cli.exe"))
        );
        assert_eq!(flat_target(dir, Path::new("..")), None);
    }

    #[test]
    fn every_platform_has_a_page() {
        for tool in [Tool::Ffmpeg, Tool::Whisper, Tool::Ollama] {
            assert!(tool.page().starts_with("https://"));
        }
    }
}

#[cfg(test)]
mod extract_tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn zip_is_extracted_flat() {
        let dir = std::env::temp_dir().join(format!("nexora-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("a.zip");
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.add_directory("Release/", opts).unwrap();
            zip.start_file("Release/whisper-cli.exe", opts).unwrap();
            zip.write_all(b"exe").unwrap();
            zip.start_file("Release/ggml.dll", opts).unwrap();
            zip.write_all(b"dll").unwrap();
            zip.finish().unwrap();
        }
        let out = dir.join("bin");
        std::fs::create_dir_all(&out).unwrap();
        assert_eq!(extract_zip(&archive, &out).unwrap(), 2);
        assert_eq!(std::fs::read(out.join("whisper-cli.exe")).unwrap(), b"exe");
        assert_eq!(std::fs::read(out.join("ggml.dll")).unwrap(), b"dll");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
