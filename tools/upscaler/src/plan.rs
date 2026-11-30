//! What one job will do, decided before anything runs: output size, backend, encoder and the
//! exact FFmpeg arguments. Pure functions of the inputs, so all of it is unit-tested without
//! a GPU or an FFmpeg install.
//!
//! The backends, from fastest to best-looking:
//!
//! - `nvidia`: decode on NVDEC, resize with `scale_cuda` (Lanczos), encode on NVENC. Frames
//!   never leave video memory, so a 1080p→4K HEVC job runs at many times real time.
//! - `vulkan`: `libplacebo` (EWA Lanczos, "sharp" variant) on any Vulkan GPU, then the
//!   vendor's hardware encoder (NVENC, AMF or Quick Sync) or x265.
//! - `realesrgan`: a neural upscaler, run frame by frame through `realesrgan-ncnn-vulkan`.
//!   Far better on animation and low-quality sources, far slower, and needs scratch disk.
//! - `cpu`: `scale` with Lanczos and a software encoder. Exists so the tool always works.
//!
//! shortcut: all four keep the source's frame rate and 8-bit 4:2:0 output; no HDR
//! passthrough, interpolation or denoise yet.

use std::path::Path;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::media::Media;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum BackendChoice {
    /// The best backend `upscaler probe` found working.
    Auto,
    Nvidia,
    Vulkan,
    Realesrgan,
    Cpu,
}

/// A backend actually chosen for a job (`Auto` resolved).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Nvidia,
    Vulkan,
    RealEsrgan,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// Multiply both dimensions.
    Scale(u32),
    /// Output height in pixels, width following the aspect ratio.
    Height(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

/// The vendor a hardware encoder belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Software,
}

/// An encoder name plus the arguments that give it constant quality `q`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoder {
    pub name: String,
    pub args: Vec<String>,
}

impl Encoder {
    pub fn new(codec: Codec, vendor: Vendor, q: u8) -> Self {
        let q = q.to_string();
        let (name, args): (&str, Vec<&str>) = match (vendor, codec) {
            (Vendor::Nvidia, c) => (
                match c {
                    Codec::H264 => "h264_nvenc",
                    Codec::Hevc => "hevc_nvenc",
                    Codec::Av1 => "av1_nvenc",
                },
                vec!["-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", &q, "-b:v", "0"],
            ),
            (Vendor::Amd, c) => (
                match c {
                    Codec::H264 => "h264_amf",
                    Codec::Hevc => "hevc_amf",
                    Codec::Av1 => "av1_amf",
                },
                vec!["-quality", "quality", "-rc", "cqp", "-qp_i", &q, "-qp_p", &q],
            ),
            (Vendor::Intel, c) => (
                match c {
                    Codec::H264 => "h264_qsv",
                    Codec::Hevc => "hevc_qsv",
                    Codec::Av1 => "av1_qsv",
                },
                vec!["-preset", "slower", "-global_quality", &q],
            ),
            (Vendor::Software, Codec::H264) => ("libx264", vec!["-preset", "medium", "-crf", &q]),
            (Vendor::Software, Codec::Hevc) => ("libx265", vec!["-preset", "medium", "-crf", &q]),
            (Vendor::Software, Codec::Av1) => ("libsvtav1", vec!["-preset", "6", "-crf", &q]),
        };
        Self { name: name.into(), args: args.into_iter().map(String::from).collect() }
    }
}

/// Output size for `target`, rounded to even numbers (4:2:0 needs them).
pub fn output_size(width: u32, height: u32, target: Target) -> Result<(u32, u32)> {
    if width == 0 || height == 0 {
        bail!("source has no picture size");
    }
    let (w, h) = match target {
        Target::Scale(0) => bail!("scale must be at least 1"),
        Target::Scale(s) => (width * s, height * s),
        Target::Height(0) => bail!("height must be at least 2"),
        Target::Height(h) => ((u64::from(width) * u64::from(h)).div_ceil(u64::from(height)) as u32, h),
    };
    let even = |v: u32| (v + 1) & !1;
    let (w, h) = (even(w), even(h));
    if w > 8192 || h > 8192 {
        bail!("{w}x{h} is beyond what hardware encoders accept (8192 per side)");
    }
    Ok((w, h))
}

/// `name.ext` → `<dir>/name.<suffix>.<container>`.
pub fn output_path(input: &Path, dir: &Path, w: u32, h: u32, container: &str) -> std::path::PathBuf {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
    dir.join(format!("{stem}.upscaled-{w}x{h}.{container}"))
}

/// FFmpeg arguments for a single-pass backend (everything but Real-ESRGAN).
pub fn ffmpeg_args(backend: Backend, input: &Path, output: &Path, w: u32, h: u32, encoder: &Encoder) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"]
        .map(String::from)
        .into();
    match backend {
        Backend::Nvidia => {
            a.extend(["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"].map(String::from));
        }
        Backend::Vulkan => {
            a.extend(["-init_hw_device", "vulkan"].map(String::from));
        }
        Backend::RealEsrgan | Backend::Cpu => {}
    }
    a.push("-i".into());
    a.push(input.display().to_string());
    // First video stream, every audio and subtitle stream if there are any.
    a.extend(["-map", "0:v:0", "-map", "0:a?", "-map", "0:s?"].map(String::from));
    a.push("-vf".into());
    a.push(match backend {
        Backend::Nvidia => format!("scale_cuda=w={w}:h={h}:interp_algo=lanczos:format=yuv420p"),
        Backend::Vulkan => format!("libplacebo=w={w}:h={h}:upscaler=ewa_lanczossharp:format=yuv420p"),
        Backend::RealEsrgan | Backend::Cpu => format!("scale={w}:{h}:flags=lanczos,format=yuv420p"),
    });
    a.push("-c:v".into());
    a.push(encoder.name.clone());
    a.extend(encoder.args.iter().cloned());
    a.extend(["-c:a", "copy", "-c:s", "copy"].map(String::from));
    a.push(output.display().to_string());
    a
}

/// Everything decided for one input.
#[derive(Debug, Clone)]
pub struct Plan {
    pub backend: Backend,
    pub width: u32,
    pub height: u32,
    pub encoder: Encoder,
    pub output: std::path::PathBuf,
}

impl Plan {
    pub fn describe(&self, media: &Media) -> String {
        format!(
            "{}x{} -> {}x{} via {:?}, encoder {}",
            media.width, media.height, self.width, self.height, self.backend, self.encoder.name
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn scale_doubles_and_height_keeps_aspect() {
        assert_eq!(output_size(1920, 1080, Target::Scale(2)).unwrap(), (3840, 2160));
        assert_eq!(output_size(1920, 1080, Target::Height(2160)).unwrap(), (3840, 2160));
        assert_eq!(output_size(720, 480, Target::Height(1080)).unwrap(), (1620, 1080));
    }

    #[test]
    fn odd_sizes_round_up_to_even() {
        assert_eq!(output_size(853, 480, Target::Height(721)).unwrap(), (1282, 722));
    }

    #[test]
    fn oversized_and_degenerate_targets_are_refused() {
        assert!(output_size(3840, 2160, Target::Scale(4)).is_err());
        assert!(output_size(1920, 1080, Target::Scale(0)).is_err());
        assert!(output_size(0, 1080, Target::Scale(2)).is_err());
    }

    #[test]
    fn output_names_carry_the_new_size() {
        let p = output_path(Path::new("in/holiday.mp4"), Path::new("out"), 3840, 2160, "mkv");
        assert_eq!(p, Path::new("out").join("holiday.upscaled-3840x2160.mkv"));
    }

    #[test]
    fn nvidia_args_keep_frames_on_the_gpu() {
        let enc = Encoder::new(Codec::Hevc, Vendor::Nvidia, 19);
        let a = ffmpeg_args(Backend::Nvidia, &PathBuf::from("in.mp4"), &PathBuf::from("out.mkv"), 3840, 2160, &enc);
        let joined = a.join(" ");
        assert!(joined.contains("-hwaccel cuda -hwaccel_output_format cuda -i in.mp4"));
        assert!(joined.contains("scale_cuda=w=3840:h=2160:interp_algo=lanczos"));
        assert!(joined.contains("-c:v hevc_nvenc -preset p5 -tune hq -rc vbr -cq 19 -b:v 0"));
        assert_eq!(a.last().unwrap(), "out.mkv");
    }

    #[test]
    fn cpu_args_use_software_scaling() {
        let enc = Encoder::new(Codec::H264, Vendor::Software, 18);
        let a = ffmpeg_args(Backend::Cpu, &PathBuf::from("in.mp4"), &PathBuf::from("out.mkv"), 1280, 720, &enc);
        assert!(!a.iter().any(|s| s == "-hwaccel"));
        assert!(a.iter().any(|s| s == "scale=1280:720:flags=lanczos,format=yuv420p"));
        assert!(a.iter().any(|s| s == "libx264"));
    }

    #[test]
    fn every_vendor_has_an_encoder_for_every_codec() {
        for vendor in [Vendor::Nvidia, Vendor::Amd, Vendor::Intel, Vendor::Software] {
            for codec in [Codec::H264, Codec::Hevc, Codec::Av1] {
                let e = Encoder::new(codec, vendor, 20);
                assert!(!e.name.is_empty() && e.args.iter().any(|a| a == "20"), "{vendor:?} {codec:?}");
            }
        }
    }
}
