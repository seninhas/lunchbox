//! What the source is, from `ffprobe -print_format json`: picture size, frame rate, length.
//!
//! The JSON parse is separate from running `ffprobe` so it is tested on literal output.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::tools::Tools;

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub width: u32,
    pub height: u32,
    /// As ffprobe gives it, e.g. `24000/1001`; handed back to FFmpeg unchanged.
    pub frame_rate: String,
    pub duration_seconds: Option<f64>,
    pub codec: String,
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    streams: Vec<Stream>,
    format: Option<Format>,
}

#[derive(Deserialize)]
struct Stream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
}

impl Media {
    pub fn probe(tools: &Tools, path: &Path) -> Result<Self> {
        let out = tools
            .ffprobe()
            .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
            .arg(path)
            .output()
            .with_context(|| format!("running {}", tools.ffprobe.display()))?;
        if !out.status.success() {
            bail!("ffprobe could not read {}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim());
        }
        Self::parse(&out.stdout).with_context(|| format!("reading ffprobe output for {}", path.display()))
    }

    pub fn parse(json: &[u8]) -> Result<Self> {
        let probe: Probe = serde_json::from_slice(json)?;
        let video = probe
            .streams
            .iter()
            .find(|s| s.codec_type.as_deref() == Some("video") && s.width.is_some())
            .context("no video stream")?;
        let usable = |r: &Option<String>| r.clone().filter(|r| r != "0/0" && !r.is_empty());
        let duration = video
            .duration
            .as_deref()
            .or(probe.format.as_ref().and_then(|f| f.duration.as_deref()))
            .and_then(|d| d.parse().ok());
        Ok(Self {
            width: video.width.unwrap_or(0),
            height: video.height.unwrap_or(0),
            frame_rate: usable(&video.avg_frame_rate).or(usable(&video.r_frame_rate)).unwrap_or_else(|| "30".into()),
            duration_seconds: duration,
            codec: video.codec_name.clone().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_video_stream() {
        let json = br#"{"streams":[
            {"codec_type":"audio","codec_name":"aac"},
            {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
             "avg_frame_rate":"24000/1001","r_frame_rate":"24000/1001"}],
            "format":{"duration":"12.5"}}"#;
        let m = Media::parse(json).unwrap();
        assert_eq!((m.width, m.height), (1920, 1080));
        assert_eq!(m.frame_rate, "24000/1001");
        assert_eq!(m.duration_seconds, Some(12.5));
        assert_eq!(m.codec, "h264");
    }

    #[test]
    fn falls_back_when_average_rate_is_unknown() {
        let json = br#"{"streams":[{"codec_type":"video","width":640,"height":360,
            "avg_frame_rate":"0/0","r_frame_rate":"25/1"}]}"#;
        let m = Media::parse(json).unwrap();
        assert_eq!(m.frame_rate, "25/1");
        assert_eq!(m.duration_seconds, None);
    }

    #[test]
    fn audio_only_files_are_refused() {
        assert!(Media::parse(br#"{"streams":[{"codec_type":"audio"}]}"#).is_err());
    }
}
