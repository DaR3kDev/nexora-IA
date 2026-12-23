//! One window per data folder: two would follow the same streamers, do the work twice and
//! overwrite each other's settings.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::infra::{diagnostics, home};

/// The system frees the lock when the app ends, even if it crashes.
pub struct Lock(#[allow(dead_code)] Option<File>);

/// `None` if another window is open. Waits a little, because an update opens the new
/// version while the old one is closing.
pub fn lock(dir: &Path, patience: Duration) -> Option<Lock> {
    let start = Instant::now();
    let file = std::fs::create_dir_all(dir)
        .and_then(|()| File::create(dir.join("nexora.lock")))
        .inspect_err(|e| diagnostics::write(&format!("sin bloqueo de ventana: {e}")));
    let Ok(file) = file else {
        return Some(Lock(None));
    };
    loop {
        match file.try_lock() {
            Ok(()) => return Some(Lock(Some(file))),
            Err(TryLockError::WouldBlock) if start.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(TryLockError::WouldBlock) => return None,
            // Some network folders have no locks: better two windows than none.
            Err(TryLockError::Error(e)) => {
                diagnostics::write(&format!("sin bloqueo de ventana: {e}"));
                return Some(Lock(None));
            }
        }
    }
}

/// Process id in the name of a temporary folder: "run-<pid>-<time>-<n>".
fn owner(name: &str) -> Option<u32> {
    name.strip_prefix("run-")?.split('-').next()?.parse().ok()
}

/// Deletes the temporary folders of runs that ended without cleaning up.
pub fn clean_temp() {
    let left: Vec<_> = std::fs::read_dir(home::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((owner(&e.file_name().to_string_lossy())?, e.path())))
        .collect();
    if left.is_empty() {
        return;
    }
    let Ok(mut system) = System::new() else {
        return;
    };
    system.refresh_processes(ProcessesToUpdate::All, true);
    for (pid, path) in left {
        // The console mode may be working at the same time.
        if system.process(Pid::from_u32(pid)).is_none() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[test]
fn only_one_window_per_folder() {
    let dir = std::env::temp_dir().join(format!("nexora-lock-{}", std::process::id()));
    let first = lock(&dir, Duration::ZERO);
    assert!(first.is_some());
    assert!(lock(&dir, Duration::from_millis(200)).is_none());
    drop(first);
    assert!(lock(&dir, Duration::ZERO).is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn temporary_folders_say_whose_they_are() {
    assert_eq!(owner("run-123-1700000000-0"), Some(123));
    assert_eq!(owner("otra-cosa"), None);
}
