//! Free space on disk.

use std::path::Path;

use anyhow::{Result, ensure};
use sysinfo::Disks;

/// Left free for the system and for the clips.
const RESERVE: u64 = 2_000_000_000;

/// Free bytes on the disk that holds `path`; `None` if it is not known (network folders).
pub fn free(path: &Path) -> Option<u64> {
    Disks::new_with_refreshed_list()
        .ok()?
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().components().count())
        .map(|d| d.available_space())
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9).replace('.', ",")
}

/// Fails, saying how much is missing, if `needed` bytes do not fit comfortably.
pub fn ensure_free(path: &Path, needed: u64) -> Result<()> {
    if let Some(free) = free(path) {
        ensure!(
            free >= needed.saturating_add(RESERVE),
            "No hay espacio suficiente en el disco: hacen falta {} y quedan {}. Libera espacio o \
             elige menos calidad o un tramo más corto",
            gigabytes(needed.saturating_add(RESERVE)),
            gigabytes(free)
        );
    }
    Ok(())
}

/// Fails if the clips, which take about `needed` bytes, do not fit in `dir`.
pub fn ensure_clips_fit(dir: &Path, needed: u64) -> Result<()> {
    if let Some(free) = free(&std::path::absolute(dir)?) {
        ensure!(
            free >= needed,
            "No hay espacio para los clips en {}: hacen falta unos {} y quedan {}. Libera espacio \
             o elige otra carpeta de salida",
            dir.display(),
            gigabytes(needed),
            gigabytes(free)
        );
    }
    Ok(())
}

#[test]
fn clips_that_do_not_fit_are_refused() {
    let here = std::env::temp_dir();
    if free(&here).is_none() {
        return;
    }
    assert!(ensure_clips_fit(&here, 1).is_ok());
    let error = ensure_clips_fit(&here, u64::MAX).unwrap_err().to_string();
    assert!(error.contains("otra carpeta"), "{error}");
}

#[test]
fn a_huge_download_is_refused() {
    let here = std::env::temp_dir();
    let Some(space) = free(&here) else { return };
    assert!(space > 0);
    let error = ensure_free(&here, space).unwrap_err().to_string();
    assert!(
        error.contains("hacen falta") && error.contains("GB"),
        "{error}"
    );
}
