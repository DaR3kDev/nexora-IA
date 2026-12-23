//! Cross-platform hardware detection: AMD Ryzen / Intel / Apple CPUs and NVIDIA, AMD
//! Radeon, Intel (iGPU/Arc) and Apple GPUs, on Windows, Linux and macOS.
//!
//! Only system commands and `/sys` are used: no GPU library is loaded, so detection
//! costs almost no RAM and works even without drivers.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::time::Duration;

use serde::Serialize;

use crate::infra::process::quick_output;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Other,
}

impl Vendor {
    /// macOS does not give the PCI id, only the name.
    #[cfg(any(windows, target_os = "linux"))]
    pub fn from_pci(id: u32) -> Self {
        match id {
            0x10de => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            0x106b => Self::Apple,
            _ => Self::Other,
        }
    }

    pub fn from_name(name: &str) -> Self {
        let n = name.to_lowercase();
        if ["nvidia", "geforce", "quadro", "rtx", "gtx", "tesla"]
            .iter()
            .any(|k| n.contains(k))
        {
            Self::Nvidia
        } else if ["amd", "radeon", "ryzen", "vega", "firepro"]
            .iter()
            .any(|k| n.contains(k))
        {
            Self::Amd
        } else if n.contains("intel") {
            Self::Intel
        } else if n.contains("apple") {
            Self::Apple
        } else {
            Self::Other
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Apple => "Apple",
            Self::Other => "Otro",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Gpu {
    pub vendor: Vendor,
    pub name: String,
    /// Dedicated VRAM in MB (Apple Silicon: unified memory usable by the GPU).
    pub vram_mb: Option<u64>,
    /// Integrated graphics (Ryzen G Radeon Vega, Intel UHD/Iris, Apple…).
    pub integrated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hardware {
    pub os: &'static str,
    pub arch: &'static str,
    pub cpu: String,
    pub cpu_vendor: Vendor,
    pub physical_cores: usize,
    pub threads: usize,
    pub ram_total_mb: u64,
    pub ram_available_mb: u64,
    pub gpus: Vec<Gpu>,
}

impl Hardware {
    /// Strongest GPU: dedicated before integrated, then the one with most VRAM.
    pub fn main_gpu(&self) -> Option<&Gpu> {
        self.gpus.iter().max_by_key(|g| {
            (
                !g.integrated,
                g.vendor == Vendor::Nvidia,
                g.vram_mb.unwrap_or(0),
            )
        })
    }

    pub fn ram_total_gb(&self) -> f64 {
        self.ram_total_mb as f64 / 1024.0
    }

    pub fn describe(&self) -> Vec<String> {
        let mut lines = vec![
            format!("Sistema: {} ({})", self.os, self.arch),
            format!(
                "CPU: {} — {} núcleos / {} hilos",
                self.cpu, self.physical_cores, self.threads
            ),
            format!(
                "RAM: {:.1} GB total, {:.1} GB libre",
                self.ram_total_mb as f64 / 1024.0,
                self.ram_available_mb as f64 / 1024.0
            ),
        ];
        if self.gpus.is_empty() {
            lines.push("GPU: no detectada (se usará la CPU)".into());
        }
        for gpu in &self.gpus {
            let vram = gpu
                .vram_mb
                .map(|v| format!(", {:.1} GB", v as f64 / 1024.0))
                .unwrap_or_default();
            let kind = if gpu.integrated {
                "integrada"
            } else {
                "dedicada"
            };
            lines.push(format!(
                "GPU: {} ({} {kind}{vram})",
                gpu.name,
                gpu.vendor.label()
            ));
        }
        lines
    }
}

/// RAM free right now, in MB. `None` if the system does not tell.
pub fn free_ram_mb() -> Option<u64> {
    use sysinfo::{MemoryRefreshKind, RefreshKind, System};
    let memory = MemoryRefreshKind::nothing().with_ram();
    let sys = System::new_with_specifics(RefreshKind::nothing().with_memory(memory)).ok()?;
    Some(sys.available_memory() / (1024 * 1024)).filter(|mb| *mb > 0)
}

pub(crate) const LIMIT: Duration = Duration::from_secs(6);

/// Detects CPU, RAM and GPUs.
pub fn detect() -> Hardware {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

    let sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(MemoryRefreshKind::nothing().with_ram())
            .with_cpu(CpuRefreshKind::nothing()),
    )
    .ok();
    let cpu = sys
        .as_ref()
        .and_then(|s| s.cpus().first())
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "CPU desconocida".into());
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let physical_cores = System::physical_core_count()
        .unwrap_or(threads.div_ceil(2))
        .max(1);

    let cpu_vendor = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Vendor::Apple
    } else {
        match Vendor::from_name(&cpu) {
            Vendor::Nvidia => Vendor::Other,
            v => v,
        }
    };

    let ram_total_mb = sys.as_ref().map(|s| s.total_memory()).unwrap_or(8 << 30) / (1024 * 1024);
    let mut gpus = nvidia_smi();
    for gpu in system_gpus(ram_total_mb, &cpu) {
        // nvidia-smi already gave exact VRAM for NVIDIA cards.
        if gpu.vendor == Vendor::Nvidia && gpus.iter().any(|g| g.vendor == Vendor::Nvidia) {
            continue;
        }
        if !gpus.iter().any(|g| g.name == gpu.name) {
            gpus.push(gpu);
        }
    }

    Hardware {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        cpu,
        cpu_vendor,
        physical_cores,
        threads,
        ram_total_mb,
        ram_available_mb: sys.as_ref().map(|s| s.available_memory()).unwrap_or(0) / (1024 * 1024),
        gpus,
    }
}

#[cfg(windows)]
fn system_gpus(_ram_total_mb: u64, _cpu: &str) -> Vec<Gpu> {
    windows::gpus()
}

#[cfg(target_os = "linux")]
fn system_gpus(_ram_total_mb: u64, _cpu: &str) -> Vec<Gpu> {
    linux::gpus()
}

#[cfg(target_os = "macos")]
fn system_gpus(ram_total_mb: u64, cpu: &str) -> Vec<Gpu> {
    macos::gpus(ram_total_mb, cpu)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn system_gpus(_ram_total_mb: u64, _cpu: &str) -> Vec<Gpu> {
    Vec::new()
}

/// `nvidia-smi` works the same on Windows and Linux and reports real VRAM.
fn nvidia_smi() -> Vec<Gpu> {
    let Some(out) = quick_output(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ],
        LIMIT,
    ) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let (name, vram) = line.split_once(',')?;
            let name = name.trim();
            (!name.is_empty()).then(|| Gpu {
                vendor: Vendor::Nvidia,
                name: name.to_string(),
                vram_mb: vram.trim().parse::<f64>().ok().map(|v| v as u64),
                integrated: false,
            })
        })
        .collect()
}

/// Heuristic: is this GPU integrated?
pub(crate) fn is_integrated(vendor: Vendor, name: &str, vram_mb: Option<u64>) -> bool {
    let n = name.to_lowercase();
    match vendor {
        Vendor::Nvidia => false,
        Vendor::Apple => true,
        // Arc A/B series are dedicated; plain "Arc Graphics" (Core Ultra) is integrated.
        Vendor::Intel => {
            !(n.contains("arc")
                && (n.contains(" a") || n.contains(" b"))
                && !n.contains("arc(tm) graphics"))
        }
        Vendor::Amd => {
            let apu_names = [
                "radeon(tm) graphics",
                "vega 3",
                "vega 6",
                "vega 8",
                "vega 10",
                "vega 11",
                "radeon 610m",
                "radeon 660m",
                "radeon 680m",
                "radeon 740m",
                "radeon 760m",
                "radeon 780m",
                "radeon 880m",
                "radeon 890m",
            ];
            apu_names.iter().any(|k| n.contains(k))
                || n.trim_end().ends_with("radeon graphics")
                || vram_mb.is_some_and(|v| v < 2048)
        }
        Vendor::Other => n.contains("basic") || n.contains("virtual"),
    }
}

/// Virtual adapters that are not real GPUs.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn ignored_adapter(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "basic display",
        "basic render",
        "remote display",
        "virtual",
        "parsec",
        "dummy",
        "citrix",
    ]
    .iter()
    .any(|k| n.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrated_gpus() {
        assert!(is_integrated(
            Vendor::Amd,
            "AMD Radeon(TM) Vega 11 Graphics",
            None
        ));
        assert!(is_integrated(
            Vendor::Amd,
            "AMD Radeon(TM) Graphics",
            Some(512)
        ));
        assert!(!is_integrated(
            Vendor::Amd,
            "AMD Radeon RX 6600",
            Some(8176)
        ));
        assert!(is_integrated(
            Vendor::Intel,
            "Intel(R) UHD Graphics 630",
            None
        ));
        assert!(!is_integrated(
            Vendor::Intel,
            "Intel(R) Arc(TM) A770 Graphics",
            Some(16000)
        ));
        assert!(!is_integrated(
            Vendor::Nvidia,
            "NVIDIA GeForce GTX 1650",
            Some(4096)
        ));
    }

    #[test]
    fn vendors_by_name() {
        assert_eq!(Vendor::from_name("AMD Ryzen 5 3400G"), Vendor::Amd);
        assert_eq!(
            Vendor::from_name("Intel(R) Core(TM) i5-12400F"),
            Vendor::Intel
        );
        assert_eq!(Vendor::from_name("NVIDIA GeForce RTX 4060"), Vendor::Nvidia);
    }
}
