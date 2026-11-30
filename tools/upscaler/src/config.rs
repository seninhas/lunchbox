//! Settings: `upscaler.toml` (or the file `UPSCALER_CONFIG` names) over built-in defaults,
//! with command-line flags over both.
//!
//! Why a file at all: the point of this tool is to run unattended (`upscaler watch`), and an
//! unattended job has nobody to pass it flags. Every field has a default so an empty file, or
//! no file, is a working configuration; `upscaler init-config` writes the defaults out to edit.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::plan::{BackendChoice, Codec, Target};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `ffmpeg` executable. Empty: beside `upscaler.exe`, then `PATH`.
    pub ffmpeg: PathBuf,
    /// `ffprobe` executable. Empty: beside `ffmpeg`, then `PATH`.
    pub ffprobe: PathBuf,
    /// Real-ESRGAN (`realesrgan-ncnn-vulkan.exe`). Only needed for `backend = "realesrgan"`.
    pub realesrgan: PathBuf,
    /// The Real-ESRGAN model name, as the ncnn build spells it.
    pub realesrgan_model: String,
    pub backend: BackendChoice,
    pub target: Target,
    pub codec: Codec,
    /// Constant-quality value handed to the encoder (CQ/CRF/QP, lower is better). 19 is close
    /// to visually lossless for HEVC at 4K.
    pub quality: u8,
    /// Container of the output. Matroska by default because it takes every audio and
    /// subtitle codec the source might carry, so streams can be copied without re-encoding.
    pub container: String,
    /// Scratch space for the frame-by-frame backend (Real-ESRGAN). Empty: the system temp
    /// directory. A 2-hour 1080p film is several hundred GB of PNGs, so point it at a big disk.
    pub work_dir: PathBuf,
    pub watch: Watch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Watch {
    pub input: PathBuf,
    pub output: PathBuf,
    /// Seconds between scans of `input`.
    pub poll_seconds: u64,
    /// File extensions (lower case, no dot) picked up from `input`.
    pub extensions: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ffmpeg: PathBuf::new(),
            ffprobe: PathBuf::new(),
            realesrgan: PathBuf::new(),
            realesrgan_model: "realesr-animevideov3".into(),
            backend: BackendChoice::Auto,
            target: Target::Scale(2),
            codec: Codec::Hevc,
            quality: 19,
            container: "mkv".into(),
            work_dir: PathBuf::new(),
            watch: Watch::default(),
        }
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            input: PathBuf::new(),
            output: PathBuf::new(),
            poll_seconds: 10,
            extensions: ["mp4", "mkv", "mov", "avi", "webm", "m4v", "ts", "wmv"].map(String::from).into(),
        }
    }
}

impl Config {
    /// First found wins: `explicit` (from `--config`), `UPSCALER_CONFIG`, `upscaler.toml`
    /// beside the executable, `upscaler.toml` in the current directory, else the defaults.
    /// Only an explicitly named file is an error when missing.
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        let named = explicit.map(Path::to_path_buf).or_else(|| std::env::var_os("UPSCALER_CONFIG").map(PathBuf::from));
        if let Some(path) = named {
            return Self::read(&path);
        }
        for candidate in Self::default_locations() {
            if candidate.is_file() {
                return Self::read(&candidate);
            }
        }
        tracing::debug!("no upscaler.toml found, using defaults");
        Ok(Self::default())
    }

    pub fn default_locations() -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            out.push(dir.join("upscaler.toml"));
        }
        out.push(PathBuf::from("upscaler.toml"));
        out
    }

    fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let config = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        tracing::info!(path = %path.display(), "loaded configuration");
        Ok(config)
    }

    pub fn to_toml(&self) -> Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_the_defaults() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.quality, 19);
        assert_eq!(config.target, Target::Scale(2));
        assert_eq!(config.watch.poll_seconds, 10);
    }

    #[test]
    fn defaults_round_trip_through_toml() {
        let text = Config::default().to_toml().unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.codec, Codec::Hevc);
        assert_eq!(back.watch.extensions.len(), 8);
    }

    #[test]
    fn targets_parse_from_toml() {
        let config: Config = toml::from_str("target = { height = 2160 }\nbackend = \"nvidia\"").unwrap();
        assert_eq!(config.target, Target::Height(2160));
        assert_eq!(config.backend, BackendChoice::Nvidia);
    }

    #[test]
    fn the_shipped_example_parses() {
        let config: Config = toml::from_str(include_str!("../upscaler.example.toml")).unwrap();
        assert_eq!(config.watch.input, PathBuf::from(r"D:\Videos\to-upscale"));
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(toml::from_str::<Config>("qualty = 3").is_err());
    }
}
