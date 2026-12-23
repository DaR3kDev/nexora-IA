//! Adaptive performance profile: from the detected hardware, choose models, threads,
//! block size and LLM context so a job fits in the RAM/VRAM of any class of machine.

use serde::Serialize;

use crate::system::hardware::{Gpu, Hardware, Vendor};

/// Machine class, from least to most capable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Less than 7 GB of RAM and no good GPU.
    Entry,
    /// 8 GB of RAM, integrated graphics only.
    Low,
    /// 12-16 GB RAM or a GPU with < 6 GB VRAM.
    Mid,
    /// GPU with ≥ 6 GB VRAM, or Apple Silicon with ≥ 16 GB.
    High,
    /// GPU with ≥ 12 GB VRAM, or Apple Silicon with ≥ 32 GB.
    Ultra,
}

impl Tier {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Entry => "de entrada",
            Self::Low => "Baja",
            Self::Mid => "Media",
            Self::High => "Alta",
            Self::Ultra => "Ultra",
        }
    }
}

/// Acceleration backend whisper.cpp and Ollama can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Accel {
    /// NVIDIA.
    Cuda,
    /// Dedicated AMD Radeon (ROCm/HIP or Vulkan).
    Rocm,
    /// Any Vulkan GPU (Intel Arc, AMD/Intel integrated with enough RAM).
    Vulkan,
    /// Apple Silicon.
    Metal,
    /// CPU only (AVX2/NEON).
    Cpu,
}

impl Accel {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Cuda => "CUDA",
            Self::Rocm => "ROCm/Vulkan",
            Self::Vulkan => "Vulkan",
            Self::Metal => "Metal",
            Self::Cpu => "CPU",
        }
    }
}

/// Model every machine can run; used when the recommended one is missing or fails.
pub const FALLBACK_OLLAMA_MODEL: &str = "qwen2.5:3b";

/// Local models from best to lightest, with the MB they take while they work.
const LLMS: [(&str, u64); 5] = [
    ("qwen2.5:14b", 10_500),
    ("qwen2.5:7b", 5_600),
    ("qwen3.5:4b", 4_200),
    (FALLBACK_OLLAMA_MODEL, 2_700),
    ("qwen2.5:1.5b", 1_600),
];
const VOICES: [(&str, u64); 4] = [
    ("large-v3-turbo-q5_0", 1_700),
    ("medium-q5_0", 1_500),
    ("small-q5_1", 800),
    ("base-q5_1", 400),
];
/// Left for the system and the other programs.
const SPARE_MB: u64 = 500;

/// The best model that is installed, not above the `wanted` one, and fits in the free
/// memory; the lightest installed if none fits. A better one is used only when there is
/// nothing else. `None` without any of the list.
fn best(
    list: &[(&'static str, u64)],
    wanted: &str,
    installed: &dyn Fn(&str) -> bool,
    free_mb: Option<u64>,
) -> Option<&'static str> {
    let from = list.iter().position(|(name, _)| *name == wanted)?;
    let has = |(name, _): &&(&'static str, u64)| installed(name);
    let fits = |(_, mb): &&(&'static str, u64)| free_mb.is_none_or(|free| mb + SPARE_MB <= free);
    let usual = || list[from..].iter().filter(has);
    usual()
        .find(fits)
        .or_else(|| usual().next_back())
        .or_else(|| list[..from].iter().rev().find(has))
        .map(|(name, _)| *name)
}

/// Whether whisper.cpp runs on the GPU: the CUDA build on Windows (NVIDIA) and Metal on
/// macOS; on AMD and Intel with Windows, through Ollama's Vulkan (`vulkan`). The official
/// Linux build is CPU only. Someone who
/// compiled whisper.cpp with Vulkan, ROCm or CUDA sets `NEXORA_WHISPER_GPU=1`.
fn whisper_on_gpu(accel: Accel, os: &str, vulkan: bool) -> bool {
    if let Ok(value) = std::env::var("NEXORA_WHISPER_GPU") {
        return matches!(value.trim(), "1" | "true" | "si" | "sí");
    }
    match accel {
        Accel::Cuda => os == "windows",
        Accel::Metal => true,
        Accel::Rocm | Accel::Vulkan => vulkan,
        Accel::Cpu => false,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Profile {
    pub tier: Tier,
    pub accel: Accel,
    pub gpu: Option<Gpu>,
    /// whisper.cpp ggml model name (e.g. `small-q5_1`).
    pub whisper_model: String,
    pub whisper_threads: usize,
    pub whisper_gpu: bool,
    /// It does so through Ollama's Vulkan.
    pub whisper_vulkan: bool,
    pub ollama_model: String,
    /// `None` = let Ollama decide; `Some(0)` = force CPU.
    pub ollama_num_gpu: Option<i32>,
    /// Fixing the context stops Ollama from reserving a huge KV cache in RAM.
    pub ollama_num_ctx: u32,
    /// Tokens of a conversation with the assistant: its tools alone take some 2000.
    pub chat_ctx: u32,
    pub ollama_threads: usize,
    /// Transcript characters sent to the LLM per block.
    pub prompt_chars: usize,
    /// Length of each audio block (transcription and analysis).
    pub block_secs: f64,
    /// FFmpeg threads (limiting them on low-end machines lowers encoder RAM). 0 = auto.
    pub ffmpeg_threads: usize,
}

impl Profile {
    /// The one for this computer, with what is installed in it.
    pub fn for_this(hw: &Hardware) -> Self {
        Self::with(hw, crate::ai::whisper::vulkan::usable())
    }

    #[cfg(test)]
    pub fn for_hardware(hw: &Hardware) -> Self {
        Self::with(hw, false)
    }

    fn with(hw: &Hardware, vulkan: bool) -> Self {
        let ram_gb = hw.ram_total_gb();
        let gpu = hw.main_gpu().cloned();
        let dedicated = gpu.as_ref().filter(|g| !g.integrated);
        let vram_mb = dedicated.and_then(|g| g.vram_mb).unwrap_or(0);
        let vram_gb = vram_mb as f64 / 1024.0;
        let apple = gpu.as_ref().is_some_and(|g| g.vendor == Vendor::Apple);

        // `NEXORA_VULKAN=1` tries it on NVIDIA too, in place of CUDA.
        let forced = vulkan && std::env::var_os("NEXORA_VULKAN").is_some();
        let accel = match (&gpu, dedicated) {
            (Some(_), _) if forced => Accel::Vulkan,
            (Some(g), _) if g.vendor == Vendor::Apple => Accel::Metal,
            (_, Some(g)) if g.vendor == Vendor::Nvidia => Accel::Cuda,
            (_, Some(g)) if g.vendor == Vendor::Amd => Accel::Rocm,
            (_, Some(_)) => Accel::Vulkan,
            // An iGPU with plenty of shared RAM helps a little; with little RAM the CPU is better.
            (Some(_), None) if ram_gb >= 15.0 => Accel::Vulkan,
            _ => Accel::Cpu,
        };

        let tier = if apple {
            match ram_gb {
                r if r >= 31.0 => Tier::Ultra,
                r if r >= 15.0 => Tier::High,
                r if r >= 11.0 => Tier::Mid,
                r if r >= 7.0 => Tier::Low,
                _ => Tier::Entry,
            }
        } else if vram_gb >= 11.5 && ram_gb >= 15.0 {
            Tier::Ultra
        } else if vram_gb >= 5.5 && ram_gb >= 11.0 {
            Tier::High
        } else if ram_gb >= 11.0 || (vram_gb >= 3.5 && ram_gb >= 7.0) {
            Tier::Mid
        } else if ram_gb >= 7.0 {
            Tier::Low
        } else {
            Tier::Entry
        };

        let uses_gpu = accel != Accel::Cpu;
        // Ollama uses Vulkan on its own, but not with the graphics inside a processor.
        let strong_gpu = matches!(accel, Accel::Cuda | Accel::Rocm | Accel::Metal)
            || (accel == Accel::Vulkan && dedicated.is_some());
        // Ollama brings its own GPU support, whisper.cpp does not: the GPU decides the
        // voice model only where the build Nexora installs can use it.
        let whisper_gpu = whisper_on_gpu(accel, hw.os, vulkan);

        // Quantized ggml models: much less RAM for almost the same accuracy.
        let whisper_model = match tier {
            Tier::Entry => "base-q5_1",
            Tier::Low => "small-q5_1",
            Tier::Mid if whisper_gpu && vram_gb >= 3.5 => "medium-q5_0",
            Tier::Mid if !uses_gpu && ram_gb >= 31.0 => "medium-q5_0",
            Tier::Mid => "small-q5_1",
            Tier::High | Tier::Ultra if whisper_gpu => "large-v3-turbo-q5_0",
            Tier::High | Tier::Ultra => "medium-q5_0",
        };

        // Any GPU Ollama accelerates well (CUDA, ROCm, Vulkan, Metal) with ~8 GB fits the 7B model.
        // With 16 GB the 14B one does, with its context and the desktop beside it.
        let ollama_model = if (apple && ram_gb >= 31.0)
            || (strong_gpu && !apple && vram_mb >= 15_500 && ram_gb >= 15.0)
        {
            "qwen2.5:14b"
        } else if (apple && ram_gb >= 15.0) || (strong_gpu && !apple && vram_mb >= 7500) {
            "qwen2.5:7b"
        } else if strong_gpu && vram_mb >= 4000 {
            "qwen3.5:4b"
        } else if tier == Tier::Entry {
            "qwen2.5:1.5b"
        } else {
            FALLBACK_OLLAMA_MODEL
        };

        // On low-end machines one core stays free so the desktop does not freeze.
        let cores = hw.physical_cores.max(1);
        let work_threads = if tier <= Tier::Low {
            cores.saturating_sub(1).max(1)
        } else {
            cores
        };

        Self {
            tier,
            accel,
            gpu,
            whisper_model: whisper_model.into(),
            whisper_threads: work_threads.clamp(1, 8),
            whisper_gpu,
            whisper_vulkan: whisper_gpu && vulkan && matches!(accel, Accel::Rocm | Accel::Vulkan),
            ollama_model: ollama_model.into(),
            ollama_num_gpu: if uses_gpu { None } else { Some(0) },
            ollama_num_ctx: if tier <= Tier::Low { 3072 } else { 4096 },
            chat_ctx: match tier {
                Tier::Entry | Tier::Low => 6144,
                Tier::Mid => 8192,
                Tier::High | Tier::Ultra => 16_384,
            },
            ollama_threads: work_threads,
            prompt_chars: if tier <= Tier::Low { 5000 } else { 7000 },
            block_secs: if tier <= Tier::Low { 300.0 } else { 600.0 },
            ffmpeg_threads: match tier {
                Tier::Entry | Tier::Low => work_threads.clamp(1, 4),
                Tier::Mid => work_threads.clamp(2, 8),
                _ => 0,
            },
        }
    }

    /// Whether the local AI lives in the computer's RAM and not in a graphics card.
    fn llm_in_ram(&self) -> bool {
        self.gpu.as_ref().is_none_or(|g| g.integrated)
    }

    /// The local AI for a job now, from the installed ones and the free RAM.
    pub fn best_llm(
        &self,
        installed: &dyn Fn(&str) -> bool,
        free_mb: Option<u64>,
    ) -> Option<&'static str> {
        let free = free_mb.filter(|_| self.llm_in_ram());
        best(&LLMS, &self.ollama_model, installed, free)
    }

    /// The voice model for a job now. `None` if there is not any yet.
    pub fn best_voice(
        &self,
        installed: &dyn Fn(&str) -> bool,
        free_mb: Option<u64>,
    ) -> Option<&'static str> {
        let free = free_mb.filter(|_| !self.whisper_gpu || self.llm_in_ram());
        best(&VOICES, &self.whisper_model, installed, free)
    }

    /// MB missing for `model` to work without the disk standing in for the RAM.
    pub fn short_of_ram(&self, model: &str, free_mb: Option<u64>) -> Option<u64> {
        let (_, mb) = LLMS.iter().find(|(name, _)| *name == model)?;
        let free = free_mb.filter(|_| self.llm_in_ram())?;
        (mb + SPARE_MB).checked_sub(free).filter(|mb| *mb > 0)
    }

    pub fn summary(&self) -> String {
        let gpu = self
            .gpu
            .as_ref()
            .map(|g| {
                let vram = g
                    .vram_mb
                    .map(|v| format!(" {:.1} GB", v as f64 / 1024.0))
                    .unwrap_or_default();
                let kind = if g.integrated { " integrada" } else { "" };
                format!("{}{vram}{kind}", g.name)
            })
            .unwrap_or_else(|| "sin GPU".into());
        format!(
            "Gama {} | {gpu} | Aceleración: {} | Whisper: {} ({} hilos{}) | IA: {}",
            self.tier.label(),
            self.accel.label(),
            self.whisper_model,
            self.whisper_threads,
            if self.whisper_gpu { ", GPU" } else { "" },
            self.ollama_model,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(ram_gb: u64, gpus: Vec<Gpu>) -> Hardware {
        Hardware {
            os: "windows",
            arch: "x86_64",
            cpu: "AMD Ryzen 5 3400G".into(),
            cpu_vendor: Vendor::Amd,
            physical_cores: 4,
            threads: 8,
            ram_total_mb: ram_gb * 1024,
            ram_available_mb: ram_gb * 512,
            gpus,
        }
    }

    fn gpu(vendor: Vendor, name: &str, vram_mb: u64, integrated: bool) -> Gpu {
        Gpu {
            vendor,
            name: name.into(),
            vram_mb: Some(vram_mb),
            integrated,
        }
    }

    #[test]
    fn ryzen_apu_16gb_is_mid() {
        let p = Profile::for_hardware(&hw(
            16,
            vec![gpu(
                Vendor::Amd,
                "AMD Radeon(TM) Vega 11 Graphics",
                2048,
                true,
            )],
        ));
        assert_eq!(p.tier, Tier::Mid);
        assert_eq!(p.accel, Accel::Vulkan);
        assert_eq!(p.whisper_model, "small-q5_1");
        assert_eq!(p.ollama_model, FALLBACK_OLLAMA_MODEL);
    }

    #[test]
    fn rtx_8gb_is_high() {
        let p = Profile::for_hardware(&hw(16, vec![gpu(Vendor::Nvidia, "RTX 4060", 8188, false)]));
        assert_eq!(p.tier, Tier::High);
        assert_eq!(p.accel, Accel::Cuda);
        assert_eq!(p.ollama_model, "qwen2.5:7b");
        assert_eq!(p.whisper_model, "large-v3-turbo-q5_0");
        assert!(p.whisper_gpu);
    }

    #[test]
    fn four_gb_machine_is_light() {
        let p = Profile::for_hardware(&hw(4, vec![]));
        assert_eq!(p.tier, Tier::Entry);
        assert_eq!(p.accel, Accel::Cpu);
        assert_eq!(p.whisper_model, "base-q5_1");
        assert_eq!(p.ollama_model, "qwen2.5:1.5b");
        assert_eq!(p.ollama_num_gpu, Some(0));
        assert_eq!(p.whisper_threads, 3);
    }

    #[test]
    fn dedicated_radeon_uses_rocm() {
        let p = Profile::for_hardware(&hw(
            32,
            vec![gpu(Vendor::Amd, "AMD Radeon RX 7900 XTX", 24560, false)],
        ));
        assert_eq!(p.tier, Tier::Ultra);
        assert_eq!(p.accel, Accel::Rocm);
        // Ollama uses the Radeon; whisper.cpp runs on the CPU, so a lighter voice model.
        assert_eq!(p.ollama_model, "qwen2.5:14b");
        assert!(!p.whisper_gpu);
        assert_eq!(p.whisper_model, "medium-q5_0");
    }

    /// Whatever the computer, its models fit in the memory they will use.
    #[test]
    fn every_tier_fits_in_its_memory() {
        let nvidia = |vram| vec![gpu(Vendor::Nvidia, "RTX", vram, false)];
        let machines = [
            (4, vec![], Tier::Entry),
            (8, vec![], Tier::Low),
            (16, vec![], Tier::Mid),
            (16, nvidia(4096), Tier::Mid),
            (16, nvidia(8188), Tier::High),
            (32, nvidia(12_282), Tier::Ultra),
            (64, nvidia(24_564), Tier::Ultra),
        ];
        for (ram, gpus, tier) in machines {
            let memory = gpus.first().and_then(|g| g.vram_mb).unwrap_or(ram * 1024);
            let p = Profile::for_hardware(&hw(ram, gpus));
            assert_eq!(p.tier, tier, "{ram} GB");
            let need = |list: &[(&str, u64)], name: &str| {
                list.iter().find(|(n, _)| *n == name).expect("known").1
            };
            // Ollama leaves in RAM what does not fit in a small card.
            let room = memory * 9 / 8;
            assert!(need(&LLMS, &p.ollama_model) <= room, "{}", p.summary());
            assert!(need(&VOICES, &p.whisper_model) <= room, "{}", p.summary());
        }
    }

    #[test]
    fn a_busy_computer_uses_a_lighter_model() {
        let p = Profile::for_hardware(&hw(16, vec![]));
        assert_eq!(p.ollama_model, FALLBACK_OLLAMA_MODEL);
        let all = |_: &str| true;
        assert_eq!(p.best_llm(&all, Some(9000)), Some(FALLBACK_OLLAMA_MODEL));
        assert_eq!(p.best_llm(&all, Some(2500)), Some("qwen2.5:1.5b"));
        assert_eq!(p.best_voice(&all, Some(1000)), Some("base-q5_1"));
        // Nothing lighter at home: the same one, and the user is told.
        let only = |m: &str| m == FALLBACK_OLLAMA_MODEL;
        assert_eq!(p.best_llm(&only, Some(1000)), Some(FALLBACK_OLLAMA_MODEL));
        assert_eq!(
            p.short_of_ram(FALLBACK_OLLAMA_MODEL, Some(1000)),
            Some(2200)
        );
        assert_eq!(p.short_of_ram(FALLBACK_OLLAMA_MODEL, Some(9000)), None);
        assert_eq!(p.best_llm(&|_| false, None), None);
    }

    #[test]
    fn without_the_recommended_model_the_next_best_is_used() {
        let card = vec![gpu(Vendor::Nvidia, "RTX 4090", 24_564, false)];
        let p = Profile::for_hardware(&hw(32, card));
        let some = |m: &str| m == "qwen2.5:7b" || m == FALLBACK_OLLAMA_MODEL;
        // The model is in the card: the free RAM does not matter.
        assert_eq!(p.best_llm(&some, Some(500)), Some("qwen2.5:7b"));
        let small = Profile::for_hardware(&hw(8, vec![]));
        assert_eq!(
            small.best_llm(&|m| m == "qwen2.5:7b", None),
            Some("qwen2.5:7b")
        );
    }

    #[test]
    fn vulkan_gives_amd_and_intel_the_best_voice() {
        let radeon = vec![gpu(Vendor::Amd, "AMD Radeon RX 6700 XT", 12_272, false)];
        let p = Profile::with(&hw(16, radeon), true);
        assert!(p.whisper_gpu && p.whisper_vulkan);
        assert_eq!(p.whisper_model, "large-v3-turbo-q5_0");
        // The one inside the processor is slower: the same model as before, faster.
        let vega = vec![gpu(
            Vendor::Amd,
            "AMD Radeon(TM) Vega 11 Graphics",
            2048,
            true,
        )];
        let p = Profile::with(&hw(16, vega), true);
        assert!(p.whisper_vulkan);
        assert_eq!(p.whisper_model, "small-q5_1");
        assert_eq!(p.best_voice(&|_| true, Some(1000)), Some("base-q5_1"));
        // NVIDIA has CUDA, and without any card there is nothing to use.
        let nvidia = vec![gpu(Vendor::Nvidia, "RTX 4060", 8188, false)];
        assert!(!Profile::with(&hw(16, nvidia), true).whisper_vulkan);
        assert!(!Profile::with(&hw(16, vec![]), true).whisper_gpu);
    }

    #[test]
    fn small_radeon_gets_the_4b_model() {
        let p = Profile::for_hardware(&hw(
            16,
            vec![gpu(Vendor::Amd, "AMD Radeon RX 6500 XT", 4096, false)],
        ));
        assert_eq!(p.ollama_model, "qwen3.5:4b");
        assert_eq!(p.whisper_model, "small-q5_1");
    }

    #[test]
    fn nvidia_on_linux_transcribes_on_cpu() {
        let mut machine = hw(16, vec![gpu(Vendor::Nvidia, "RTX 4060", 8188, false)]);
        machine.os = "linux";
        let p = Profile::for_hardware(&machine);
        assert!(!p.whisper_gpu);
        assert_eq!(p.whisper_model, "medium-q5_0");
        assert_eq!(p.ollama_model, "qwen2.5:7b");
    }

    #[test]
    fn apple_silicon_uses_metal_for_everything() {
        let mut machine = hw(16, vec![gpu(Vendor::Apple, "Apple M2", 16384, true)]);
        machine.os = "macos";
        let p = Profile::for_hardware(&machine);
        assert_eq!(p.accel, Accel::Metal);
        assert!(p.whisper_gpu);
        assert_eq!(p.ollama_model, "qwen2.5:7b");
    }

    #[test]
    fn intel_arc_uses_vulkan() {
        let p = Profile::for_hardware(&hw(
            16,
            vec![gpu(
                Vendor::Intel,
                "Intel(R) Arc(TM) A750 Graphics",
                8096,
                false,
            )],
        ));
        assert_eq!(p.accel, Accel::Vulkan);
        assert_eq!(p.tier, Tier::High);
        assert_eq!(p.whisper_model, "medium-q5_0");
        assert_eq!(p.ollama_model, "qwen2.5:7b");
    }
}
