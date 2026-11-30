//! Finding the external programs and finding out what this machine's GPU can really do.
//!
//! Why probe by running: an FFmpeg build lists `hevc_nvenc` whether or not there is an NVIDIA
//! card (or a new-enough driver) in the machine, so `-encoders` alone says what was compiled
//! in, not what works. Each candidate is tried on a fraction of a second of generated frames;
//! only a backend whose whole chain (hardware decode/upload, scaler, encoder) succeeds counts.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::config::Config;
use crate::plan::{Backend, Codec, Encoder, Vendor};

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub realesrgan: Option<PathBuf>,
}

/// `cmd` with no console window of its own (we may be running from a tray/scheduler later),
/// and no inherited stdin so a confused child cannot wait on the terminal.
pub fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

/// `configured` if set; else `name` beside our own executable; else `name` found via `PATH`.
fn locate(configured: &Path, name: &str, also_beside: Option<&Path>) -> Option<PathBuf> {
    if !configured.as_os_str().is_empty() {
        return Some(configured.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = also_beside.and_then(Path::parent) {
        dirs.push(d.to_path_buf());
    }
    if let Ok(me) = std::env::current_exe()
        && let Some(d) = me.parent()
    {
        dirs.push(d.to_path_buf());
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter().map(|d| d.join(exe(name))).find(|p| p.is_file())
}

impl Tools {
    pub fn find(config: &Config) -> Result<Self> {
        let ffmpeg = locate(&config.ffmpeg, "ffmpeg", None)
            .context("ffmpeg not found: put ffmpeg.exe beside upscaler.exe, on PATH, or set `ffmpeg` in upscaler.toml")?;
        let ffprobe = locate(&config.ffprobe, "ffprobe", Some(&ffmpeg)).context("ffprobe not found next to ffmpeg or on PATH")?;
        let realesrgan = locate(&config.realesrgan, "realesrgan-ncnn-vulkan", None);
        Ok(Self { ffmpeg, ffprobe, realesrgan })
    }

    pub fn ffmpeg(&self) -> Command {
        command(&self.ffmpeg)
    }

    pub fn ffprobe(&self) -> Command {
        command(&self.ffprobe)
    }

    pub fn version(&self) -> Result<String> {
        let out = self.ffmpeg().arg("-version").output().with_context(|| format!("running {}", self.ffmpeg.display()))?;
        Ok(String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or_default().to_string())
    }

    /// Runs FFmpeg on 8 generated 320x180 frames through `backend` and `encoder`, discarding
    /// the result. Succeeds only if every piece of that chain works on this machine.
    pub fn try_chain(&self, backend: Backend, encoder: &Encoder) -> Result<()> {
        let mut cmd = self.ffmpeg();
        cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
        let scale = match backend {
            Backend::Nvidia => {
                cmd.args(["-init_hw_device", "cuda=gpu", "-filter_hw_device", "gpu"]);
                "format=nv12,hwupload,scale_cuda=w=640:h=360:interp_algo=lanczos:format=yuv420p"
            }
            Backend::Vulkan => {
                cmd.args(["-init_hw_device", "vulkan"]);
                "libplacebo=w=640:h=360:upscaler=ewa_lanczossharp:format=yuv420p"
            }
            Backend::RealEsrgan | Backend::Cpu => "scale=640:360:flags=lanczos,format=yuv420p",
        };
        cmd.args(["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=8:duration=1", "-frames:v", "8", "-vf", scale]);
        cmd.args(["-c:v", &encoder.name]).args(&encoder.args).args(["-f", "null", "-"]);
        let out = cmd.stdout(Stdio::null()).output()?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("failed").trim());
        }
        Ok(())
    }
}

/// One line of `upscaler probe` and the input to automatic backend choice.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub backend: Backend,
    pub encoder: Encoder,
    pub result: Result<(), String>,
}

/// Tries, in order of preference, the chains that make sense for `codec`: NVIDIA end to end,
/// Vulkan scaling with each vendor's encoder, then software. Stops trying further candidates
/// of a backend once one works, but keeps going through the list when `exhaustive`.
pub fn survey(tools: &Tools, codec: Codec, quality: u8, exhaustive: bool) -> Vec<Candidate> {
    let order = [
        (Backend::Nvidia, Vendor::Nvidia),
        (Backend::Vulkan, Vendor::Nvidia),
        (Backend::Vulkan, Vendor::Amd),
        (Backend::Vulkan, Vendor::Intel),
        (Backend::Vulkan, Vendor::Software),
        (Backend::Cpu, Vendor::Software),
    ];
    let mut out: Vec<Candidate> = Vec::new();
    for (backend, vendor) in order {
        if !exhaustive && out.iter().any(|c| c.backend == backend && c.result.is_ok()) {
            continue;
        }
        let encoder = Encoder::new(codec, vendor, quality);
        let result = tools.try_chain(backend, &encoder).map_err(|e| e.to_string());
        tracing::debug!(?backend, encoder = %encoder.name, ok = result.is_ok(), "probed");
        out.push(Candidate { backend, encoder, result });
        if !exhaustive && out.last().is_some_and(|c| c.result.is_ok()) && backend == Backend::Nvidia {
            break; // nothing below beats it
        }
    }
    out
}

/// The encoder to pair with a backend: the first working candidate for it, or for Real-ESRGAN
/// (which hands finished frames to FFmpeg) the first working encoder of any backend.
pub fn pick(candidates: &[Candidate], backend: Backend) -> Option<Encoder> {
    let ok = |c: &&Candidate| c.result.is_ok();
    match backend {
        Backend::RealEsrgan => candidates.iter().filter(ok).map(|c| c.encoder.clone()).next(),
        b => candidates.iter().filter(ok).find(|c| c.backend == b).map(|c| c.encoder.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(backend: Backend, vendor: Vendor, ok: bool) -> Candidate {
        Candidate { backend, encoder: Encoder::new(Codec::Hevc, vendor, 19), result: if ok { Ok(()) } else { Err("no".into()) } }
    }

    #[test]
    fn pick_skips_failed_chains() {
        let c = [cand(Backend::Nvidia, Vendor::Nvidia, false), cand(Backend::Vulkan, Vendor::Amd, true), cand(Backend::Cpu, Vendor::Software, true)];
        assert_eq!(pick(&c, Backend::Nvidia), None);
        assert_eq!(pick(&c, Backend::Vulkan).unwrap().name, "hevc_amf");
        assert_eq!(pick(&c, Backend::RealEsrgan).unwrap().name, "hevc_amf");
    }

    #[test]
    fn a_configured_path_is_taken_as_is() {
        assert_eq!(locate(Path::new("D:/tools/ffmpeg.exe"), "ffmpeg", None), Some(PathBuf::from("D:/tools/ffmpeg.exe")));
    }
}
