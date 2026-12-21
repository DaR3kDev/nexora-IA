//! Logging: `<home>/logs/nexora.log`, rotated at 1 MiB.
//!
//! Hand-written on purpose (no log/tracing crates): tiny, and nothing buffers unbounded.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::infra::home;

const FILE_LIMIT: u64 = 1 << 20;

struct Log {
    path: PathBuf,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

pub fn start(file_name: &str) {
    let dir = home::logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = LOG.set(Mutex::new(Log {
        path: dir.join(file_name),
    }));
}

/// UTC timestamp `YYYY-MM-DDTHH:MM:SSZ` without a date crate.
fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub fn write(message: &str) {
    let line = format!("{}  {}", timestamp(), message);
    let Some(log) = LOG.get() else {
        eprintln!("{line}");
        return;
    };
    let log = log.lock().unwrap_or_else(PoisonError::into_inner);
    if std::fs::metadata(&log.path).map(|m| m.len()).unwrap_or(0) >= FILE_LIMIT {
        let rotated = log.path.with_extension("1.log");
        let _ = std::fs::rename(&log.path, rotated);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log.path) {
        let _ = writeln!(file, "{line}");
    }
}
