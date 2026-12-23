//! H.264 encoder selection: NVENC (NVIDIA), AMF (AMD on Windows), Quick Sync (Intel),
//! VideoToolbox (macOS) and VAAPI (AMD/Intel on Linux), confirmed with a real test
//! encode, with libx264 as the fallback that works everywhere.

use std::path::Path;

use serde::Serialize;

use crate::infra::process::{command, run};
use crate::system::hardware::Vendor;
use crate::system::profile::{Profile, Tier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoder {
    Nvenc,
    Amf,
    Qsv,
    VideoToolbox,
    Vaapi,
    Software,
}

impl Encoder {
    pub fn ffmpeg_name(&self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Amf => "h264_amf",
            Self::Qsv => "h264_qsv",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::Vaapi => "h264_vaapi",
            Self::Software => "libx264",
        }
    }

    pub fn is_hardware(&self) -> bool {
        *self != Self::Software
    }
}

const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

#[derive(Debug, Clone, Serialize)]
pub struct EncoderConfig {
    pub encoder: Encoder,
    pub x264_preset: &'static str,
    pub threads: usize,
}

impl EncoderConfig {
    pub fn software(profile: &Profile) -> Self {
        Self {
            encoder: Encoder::Software,
            x264_preset: if profile.tier <= Tier::Low {
                "veryfast"
            } else {
                "fast"
            },
            threads: profile.ffmpeg_threads,
        }
    }

    pub fn as_software(&self) -> Self {
        Self {
            encoder: Encoder::Software,
            ..self.clone()
        }
    }

    /// Arguments that go before `-i` (hardware device).
    pub fn input_args(&self) -> Vec<String> {
        match self.encoder {
            Encoder::Vaapi => vec!["-vaapi_device".into(), VAAPI_DEVICE.into()],
            _ => Vec::new(),
        }
    }

    /// Arguments right before the `-i` of a long video. An NVIDIA card also reads it: 40 %
    /// less CPU, and FFmpeg goes on without it if it cannot. The same through Direct3D
    /// gained nothing. Fewer threads need fewer frames in RAM.
    pub fn read_args(&self) -> Vec<String> {
        match self.encoder {
            Encoder::Nvenc => vec!["-hwaccel".into(), "cuda".into()],
            _ if self.threads > 0 => vec!["-threads".into(), self.threads.to_string()],
            _ => Vec::new(),
        }
    }

    /// Last filter of the chain: pixel format (or upload to the GPU for VAAPI).
    pub fn final_filter(&self) -> &'static str {
        match self.encoder {
            Encoder::Vaapi => "format=nv12,hwupload",
            _ => "format=yuv420p",
        }
    }

    /// Video encoder arguments, quality close to CRF 19: the networks compress it again.
    pub fn video_args(&self, (width, height): (u32, u32)) -> Vec<String> {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mut args = match self.encoder {
            Encoder::Nvenc => s(&[
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p5",
                "-rc",
                "vbr",
                "-cq",
                "19",
                "-spatial-aq",
                "1",
                "-b:v",
                "0",
            ]),
            Encoder::Amf => s(&[
                "-c:v", "h264_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "19", "-qp_p",
                "21",
            ]),
            Encoder::Qsv => s(&[
                "-c:v",
                "h264_qsv",
                "-preset",
                "medium",
                "-global_quality",
                "20",
            ]),
            Encoder::VideoToolbox => {
                // About 12 Mb/s in 1080p and 50 in 4K.
                let rate = format!("{}k", (width as u64 * height as u64 * 6 / 1000).max(2000));
                s(&["-c:v", "h264_videotoolbox", "-b:v", &rate, "-allow_sw", "1"])
            }
            Encoder::Vaapi => s(&["-c:v", "h264_vaapi", "-qp", "20"]),
            Encoder::Software => s(&["-c:v", "libx264", "-preset", self.x264_preset, "-crf", "19"]),
        };
        if self.threads > 0 {
            args.extend(["-threads".into(), self.threads.to_string()]);
        }
        args
    }
}

/// Preference order from the GPU vendor and the OS.
fn candidates(profile: &Profile) -> Vec<Encoder> {
    let mut list = Vec::new();
    let linux = cfg!(target_os = "linux");
    let windows = cfg!(windows);
    match profile.gpu.as_ref().map(|g| g.vendor) {
        Some(Vendor::Nvidia) => list.push(Encoder::Nvenc),
        Some(Vendor::Amd) if windows => list.push(Encoder::Amf),
        Some(Vendor::Amd) if linux => list.push(Encoder::Vaapi),
        Some(Vendor::Intel) => {
            list.push(Encoder::Qsv);
            if linux {
                list.push(Encoder::Vaapi);
            }
        }
        _ => {}
    }
    if cfg!(target_os = "macos") {
        list.push(Encoder::VideoToolbox);
    }
    // An NVIDIA card can sit next to an Intel/AMD iGPU: try those too.
    let extra: &[Encoder] = if windows {
        &[Encoder::Nvenc, Encoder::Amf, Encoder::Qsv]
    } else if linux {
        &[Encoder::Nvenc, Encoder::Vaapi]
    } else {
        &[]
    };
    for e in extra {
        if !list.contains(e) {
            list.push(*e);
        }
    }
    list
}

fn built_in_encoders(ffmpeg: &Path) -> String {
    let mut cmd = command(ffmpeg);
    cmd.args(["-hide_banner", "-encoders"]);
    run(cmd, "ffmpeg", None, true).unwrap_or_default()
}

/// A few black frames through the encoder: proves the driver really works.
fn test_encode(ffmpeg: &Path, config: &EncoderConfig) -> bool {
    let mut cmd = command(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error"])
        .args(config.input_args())
        .args([
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:r=30:d=0.3",
            "-vf",
            config.final_filter(),
            "-frames:v",
            "5",
        ])
        .args(config.video_args((320, 240)))
        .args(["-f", "null", "-"]);
    run(cmd, "ffmpeg", None, false).is_ok()
}

/// Best encoder that actually works on this machine (`software_only` forces libx264).
pub fn choose(profile: &Profile, software_only: bool) -> EncoderConfig {
    let software = EncoderConfig::software(profile);
    if software_only {
        return software;
    }
    let Ok(ffmpeg) = super::ffmpeg() else {
        return software;
    };
    let available = built_in_encoders(&ffmpeg);
    for encoder in candidates(profile) {
        if !available.contains(encoder.ffmpeg_name()) {
            continue;
        }
        if encoder == Encoder::Vaapi && !Path::new(VAAPI_DEVICE).exists() {
            continue;
        }
        let config = EncoderConfig {
            encoder,
            threads: 0,
            ..software.clone()
        };
        if test_encode(&ffmpeg, &config) {
            return config;
        }
    }
    software
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::hardware::{Gpu, Hardware};

    fn profile(vendor: Option<Vendor>) -> Profile {
        let mut profile = Profile::for_hardware(&Hardware {
            os: "windows",
            arch: "x86_64",
            cpu: "prueba".into(),
            cpu_vendor: Vendor::Amd,
            physical_cores: 4,
            threads: 8,
            ram_total_mb: 16 * 1024,
            ram_available_mb: 8 * 1024,
            gpus: Vec::new(),
        });
        profile.gpu = vendor.map(|vendor| Gpu {
            vendor,
            name: "prueba".into(),
            vram_mb: Some(8192),
            integrated: false,
        });
        profile
    }

    #[test]
    fn the_card_of_the_computer_is_tried_first_and_only_once() {
        let nvidia = candidates(&profile(Some(Vendor::Nvidia)));
        assert_eq!(nvidia[0], Encoder::Nvenc);
        for vendor in [
            None,
            Some(Vendor::Nvidia),
            Some(Vendor::Amd),
            Some(Vendor::Intel),
        ] {
            let list = candidates(&profile(vendor));
            // The processor is what is left when all of them fail.
            assert!(!list.contains(&Encoder::Software));
            for e in &list {
                assert_eq!(list.iter().filter(|x| *x == e).count(), 1, "{list:?}");
            }
        }
        #[cfg(windows)]
        assert_eq!(candidates(&profile(Some(Vendor::Amd)))[0], Encoder::Amf);
        #[cfg(target_os = "linux")]
        assert_eq!(candidates(&profile(Some(Vendor::Amd)))[0], Encoder::Vaapi);
    }

    #[test]
    fn forcing_the_processor_needs_no_card() {
        let mut profile = profile(Some(Vendor::Nvidia));
        profile.ffmpeg_threads = 2;
        let config = choose(&profile, true);
        assert_eq!(config.encoder, Encoder::Software);
        let args = config.video_args((1080, 1920)).join(" ");
        assert!(
            args.starts_with("-c:v libx264") && args.ends_with("-threads 2"),
            "{args}"
        );
        assert!(config.input_args().is_empty());
        assert_eq!(config.read_args(), ["-threads", "2"]);
    }

    #[test]
    fn a_card_that_fails_gives_way_to_the_processor() {
        let card = EncoderConfig {
            encoder: Encoder::Vaapi,
            ..EncoderConfig::software(&profile(None))
        };
        assert!(card.final_filter().contains("hwupload"));
        assert_eq!(card.input_args()[0], "-vaapi_device");
        let software = card.as_software();
        assert_eq!(software.final_filter(), "format=yuv420p");
        assert!(software.input_args().is_empty());
    }

    #[test]
    fn apple_gets_more_data_for_bigger_videos() {
        let config = EncoderConfig {
            encoder: Encoder::VideoToolbox,
            ..EncoderConfig::software(&profile(None))
        };
        let rate = |size| config.video_args(size)[3].clone();
        assert_eq!(rate((320, 240)), "2000k");
        assert_eq!(rate((1920, 1080)), "12441k");
    }
}
