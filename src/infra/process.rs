//! External tools (ffmpeg, ffprobe, whisper-cli, nvidia-smi…): lookup and execution.
//!
//! Every heavy step runs as a child process, so its memory goes back to the system as
//! soon as it exits. Output is read with a bounded buffer: a tool that prints megabytes
//! of log never grows our RAM.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};

/// Only the tail of stderr is kept, for error messages.
const STDERR_TAIL: usize = 8 * 1024;

/// Returned (inside `anyhow::Error`) when the user cancels a job.
#[derive(Debug, Clone, Copy)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Proceso cancelado por el usuario")
    }
}

impl std::error::Error for Cancelled {}

pub fn is_cancelled(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Cancelled>().is_some()
}

pub fn check(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        bail!(Cancelled);
    }
    Ok(())
}

/// Folder of the running executable (portable distributions ship tools next to it).
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

fn executable(path: PathBuf) -> Option<PathBuf> {
    #[cfg(windows)]
    if path.extension().is_none() {
        for ext in ["exe", "cmd", "bat"] {
            let with_ext = path.with_extension(ext);
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
    }
    path.is_file().then_some(path)
}

/// Finds a tool, in this order:
/// 1. `NEXORA_<NAME>` environment variable (e.g. `NEXORA_FFMPEG`).
/// 2. Next to the executable (`./bin/<name>` or `./<name>`), for portable builds.
/// 3. The system `PATH`.
pub fn find(name: &str) -> Option<PathBuf> {
    let var = format!("NEXORA_{}", name.to_uppercase().replace('-', "_"));
    if let Some(value) = std::env::var_os(&var)
        && let Some(path) = executable(PathBuf::from(value))
    {
        return Some(path);
    }
    if let Some(dir) = exe_dir() {
        for base in [dir.join("bin"), dir.clone()] {
            if let Some(path) = executable(base.join(name)) {
                return Some(path);
            }
        }
    }
    if let Some(path) = executable(crate::infra::home::bin_dir().join(name)) {
        return Some(path);
    }
    if let Some(path) = std::env::var_os("PATH")
        && let Some(found) = std::env::split_paths(&path).find_map(|dir| executable(dir.join(name)))
    {
        return Some(found);
    }
    install_dirs()
        .into_iter()
        .find_map(|dir| executable(dir.join(name)))
}

/// Where package managers put programs. A program installed while the app is open is not
/// in this process's PATH yet, so these folders are searched too.
fn install_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
            dirs.push(local.join("Programs").join("Ollama"));
        }
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    dirs
}

pub fn find_any(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|n| find(n))
}

pub fn require(name: &str) -> Result<PathBuf> {
    find(name).ok_or_else(|| {
        anyhow!("No se encontró '{name}'. Instálalo y asegúrate de que esté en el PATH (o junto al ejecutable).")
    })
}

/// A `Command` that never opens a console window on Windows (the app is a GUI program).
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn read_tail(mut reader: impl Read, max: usize) -> Vec<u8> {
    let mut tail: Vec<u8> = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > max * 2 {
            tail.drain(..tail.len() - max);
        }
    }
    if tail.len() > max {
        tail.drain(..tail.len() - max);
    }
    tail
}

/// Runs a process that the user can cancel. Returns stdout when `capture_stdout`.
pub fn run(
    mut cmd: Command,
    tool: &str,
    cancel: Option<&AtomicBool>,
    capture_stdout: bool,
) -> Result<String> {
    check(cancel)?;
    cmd.stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(if capture_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        });

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            anyhow!("No se encontró '{tool}'. Instálalo y asegúrate de que esté en el PATH.")
        } else {
            anyhow!("No se pudo iniciar {tool}: {e}")
        }
    })?;

    let stderr = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        stderr
            .map(|s| read_tail(s, STDERR_TAIL))
            .unwrap_or_default()
    });
    let stdout = child.stdout.take();
    let out_thread = std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(mut s) = stdout {
            // What we capture (ffprobe, -encoders) is small.
            let _ = s.read_to_end(&mut out);
        }
        out
    });

    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = err_thread.join();
            let _ = out_thread.join();
            bail!(Cancelled);
        }
        std::thread::sleep(Duration::from_millis(50));
    };

    let err = err_thread.join().unwrap_or_default();
    let out = out_thread.join().unwrap_or_default();
    if !status.success() {
        let detail = String::from_utf8_lossy(&err).trim().to_string();
        let detail = if detail.is_empty() {
            format!("código de salida {status}")
        } else {
            detail
        };
        bail!("{tool} falló: {detail}");
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Short command with a deadline, for hardware detection. `None` on any failure.
pub fn quick_output(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut cmd = command(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = reader.join().ok()?;
                return status.success().then_some(text);
            }
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
