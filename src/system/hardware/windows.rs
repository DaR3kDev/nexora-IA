//! GPUs on Windows: WMI for the list, the registry for real VRAM.
//!
//! WMI's AdapterRAM is a uint32 (capped at 4 GB), so `HardwareInformation.qwMemorySize`
//! from the display class registry key is preferred.

use super::{Gpu, LIMIT, Vendor, ignored_adapter, is_integrated};
use crate::infra::process::quick_output;

const SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue';
$reg=@{};
Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' | ForEach-Object { $q=$_.'HardwareInformation.qwMemorySize'; if($q -and $_.DriverDesc){ $reg[$_.DriverDesc]=[int64]$q } };
@(Get-CimInstance Win32_VideoController | ForEach-Object { [pscustomobject]@{ n=$_.Name; a=[int64]$_.AdapterRAM; p=$_.PNPDeviceID; q=$reg[$_.Name] } }) | ConvertTo-Json -Compress"#;

pub fn gpus() -> Vec<Gpu> {
    let Some(out) = quick_output(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", SCRIPT],
        LIMIT,
    ) else {
        return Vec::new();
    };
    parse(out.trim())
}

fn parse(json: &str) -> Vec<Gpu> {
    let items = match serde_json::from_str::<serde_json::Value>(json) {
        Ok(serde_json::Value::Array(a)) => a,
        Ok(other) => vec![other],
        Err(_) => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("n")?.as_str()?.trim().to_string();
            if name.is_empty() || ignored_adapter(&name) {
                return None;
            }
            let pnp = item
                .get("p")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_uppercase();
            let vendor = pnp
                .split("VEN_")
                .nth(1)
                .and_then(|r| u32::from_str_radix(r.get(..4)?, 16).ok())
                .map(Vendor::from_pci)
                .filter(|v| *v != Vendor::Other)
                .unwrap_or_else(|| Vendor::from_name(&name));
            let registry = item.get("q").and_then(|v| v.as_i64()).filter(|v| *v > 0);
            let wmi = item.get("a").and_then(|v| v.as_i64()).filter(|v| *v > 0);
            let vram_mb = registry.or(wmi).map(|b| b as u64 / (1024 * 1024));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wmi_with_registry_vram() {
        let json = r#"[{"n":"AMD Radeon RX 6700 XT","a":4293918720,"p":"PCI\\VEN_1002&DEV_73DF","q":12868124672},
                       {"n":"Microsoft Basic Display Adapter","a":0,"p":"ROOT\\BASICDISPLAY","q":null}]"#;
        let gpus = parse(json);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].vendor, Vendor::Amd);
        assert_eq!(gpus[0].vram_mb, Some(12272));
        assert!(!gpus[0].integrated);
    }

    #[test]
    fn single_object() {
        let gpus = parse(
            r#"{"n":"AMD Radeon(TM) Vega 11 Graphics","a":2147483648,"p":"PCI\\VEN_1002&DEV_15D8","q":null}"#,
        );
        assert_eq!(gpus.len(), 1);
        assert!(gpus[0].integrated);
    }
}
