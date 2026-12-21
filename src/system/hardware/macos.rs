//! GPUs on macOS: Apple Silicon (unified memory) or `system_profiler` on Intel Macs.

use std::time::Duration;

use super::{Gpu, Vendor, is_integrated};
use crate::infra::process::quick_output;

pub fn gpus(ram_total_mb: u64, cpu: &str) -> Vec<Gpu> {
    if cfg!(target_arch = "aarch64") {
        // Metal lets the GPU use about two thirds of unified memory.
        return vec![Gpu {
            vendor: Vendor::Apple,
            name: format!("{} GPU", cpu.trim()),
            vram_mb: Some(ram_total_mb * 2 / 3),
            integrated: true,
        }];
    }
    let Some(out) = quick_output(
        "system_profiler",
        &["SPDisplaysDataType", "-json"],
        Duration::from_secs(10),
    ) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&out) else {
        return Vec::new();
    };
    value["SPDisplaysDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item["sppci_model"].as_str()?.to_string();
            let vendor = Vendor::from_name(&name);
            let vram_mb = item["spdisplays_vram"]
                .as_str()
                .or(item["spdisplays_vram_shared"].as_str())
                .and_then(|v| {
                    let n: u64 = v.split_whitespace().next()?.parse().ok()?;
                    Some(if v.contains("GB") { n * 1024 } else { n })
                });
            let integrated = is_integrated(vendor, &name, vram_mb);
            Some(Gpu {
                vendor,
                name,
                vram_mb,
                integrated,
            })
        })
        .collect()
}
