//! GPUs on Linux: `/sys/class/drm/cardN/device` (vendor id, amdgpu VRAM) and `lspci` names.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{Gpu, Vendor, ignored_adapter, is_integrated};
use crate::infra::process::quick_output;

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub fn gpus() -> Vec<Gpu> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut seen = Vec::new();
    let mut gpus = Vec::new();
    for entry in entries.flatten() {
        let dir_name = entry.file_name().to_string_lossy().to_string();
        // Only "cardN", not connectors like "card0-HDMI-A-1".
        if !dir_name
            .strip_prefix("card")
            .is_some_and(|n| n.parse::<u32>().is_ok())
        {
            continue;
        }
        let dev = entry.path().join("device");
        let Some(vendor_id) = read(&dev.join("vendor"))
            .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        else {
            continue;
        };
        let slot = read(&dev.join("uevent"))
            .and_then(|u| {
                u.lines()
                    .find_map(|l| l.strip_prefix("PCI_SLOT_NAME=").map(str::to_string))
            })
            .unwrap_or_default();
        if !slot.is_empty() {
            if seen.contains(&slot) {
                continue;
            }
            seen.push(slot.clone());
        }
        let vendor = Vendor::from_pci(vendor_id);
        let name = lspci_name(&slot).unwrap_or_else(|| format!("GPU {}", vendor.label()));
        if ignored_adapter(&name) {
            continue;
        }
        // amdgpu exposes real VRAM; i915/xe do not.
        let vram_mb = read(&dev.join("mem_info_vram_total"))
            .and_then(|v| v.parse::<u64>().ok())
            .map(|b| b / (1024 * 1024));
        let integrated = is_integrated(vendor, &name, vram_mb);
        gpus.push(Gpu {
            vendor,
            name,
            vram_mb,
            integrated,
        });
    }
    gpus
}

fn lspci_name(slot: &str) -> Option<String> {
    if slot.is_empty() {
        return None;
    }
    let out = quick_output("lspci", &["-s", slot], Duration::from_secs(3))?;
    // "03:00.0 VGA compatible controller: Advanced Micro Devices, Inc. [AMD/ATI] Navi 23 [Radeon RX 6600]"
    Some(
        out.lines()
            .next()?
            .splitn(3, ':')
            .nth(2)?
            .trim()
            .to_string(),
    )
}
