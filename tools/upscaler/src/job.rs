//! Running one upscale: plan it, run FFmpeg (or the Real-ESRGAN frame pipeline), report
//! progress, and leave either a finished output or nothing.
//!
//! Output is written to `<name>.partial.<ext>` and renamed when FFmpeg exits cleanly, so a
//! crash, a cancelled job or a full disk never leaves something that looks finished; the
//! watcher relies on "output exists" meaning "done".

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::config::Config;
use crate::media::Media;
use crate::plan::{self, Backend, BackendChoice, Plan};
use crate::tools::{self, Candidate, Tools};

/// Turns the configured choice into a backend that `probe` found working on this machine.
pub fn resolve(choice: BackendChoice, tools: &Tools, candidates: &[Candidate]) -> Result<Backend> {
    let working = |b: Backend| tools::pick(candidates, b).is_some();
    Ok(match choice {
        BackendChoice::Auto => [Backend::Nvidia, Backend::Vulkan, Backend::Cpu]
            .into_iter()
            .find(|&b| working(b))
            .context("no working FFmpeg chain at all; run `upscaler probe --all` to see why")?,
        BackendChoice::Nvidia if working(Backend::Nvidia) => Backend::Nvidia,
        BackendChoice::Vulkan if working(Backend::Vulkan) => Backend::Vulkan,
        BackendChoice::Cpu if working(Backend::Cpu) => Backend::Cpu,
        BackendChoice::Realesrgan if tools.realesrgan.is_none() => {
            bail!("backend realesrgan needs realesrgan-ncnn-vulkan.exe beside upscaler.exe, on PATH, or `realesrgan` in upscaler.toml")
        }
        BackendChoice::Realesrgan => Backend::RealEsrgan,
        other => bail!("backend {other:?} does not work on this machine; run `upscaler probe --all` to see why"),
    })
}

pub fn plan(config: &Config, backend: Backend, candidates: &[Candidate], media: &Media, input: &Path, out_dir: &Path) -> Result<Plan> {
    let (width, height) = plan::output_size(media.width, media.height, config.target)?;
    let encoder = tools::pick(candidates, backend).context("no working encoder for that backend")?;
    let output = plan::output_path(input, out_dir, width, height, &config.container);
    Ok(Plan { backend, width, height, encoder, output })
}

/// `out.mkv` → `out.partial.mkv`.
fn partial_path(output: &Path) -> PathBuf {
    let ext = output.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    output.with_extension(format!("partial.{ext}"))
}

pub fn run(config: &Config, tools: &Tools, media: &Media, input: &Path, plan: &Plan) -> Result<()> {
    if let Some(dir) = plan.output.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let partial = partial_path(&plan.output);
    tracing::info!(input = %input.display(), output = %plan.output.display(), "{}", plan.describe(media));
    let started = Instant::now();
    let result = match plan.backend {
        Backend::RealEsrgan => esrgan(config, tools, media, input, plan, &partial),
        b => {
            let args = plan::ffmpeg_args(b, input, &partial, plan.width, plan.height, &plan.encoder);
            ffmpeg(tools.ffmpeg().args(&args), media.duration_seconds, "upscaling")
        }
    };
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    std::fs::rename(&partial, &plan.output).with_context(|| format!("renaming {} into place", partial.display()))?;
    tracing::info!(output = %plan.output.display(), seconds = started.elapsed().as_secs(), "done");
    Ok(())
}

/// Runs FFmpeg started with `-progress pipe:1` and logs progress every 5 %.
fn ffmpeg(cmd: &mut Command, duration: Option<f64>, what: &str) -> Result<()> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().context("starting ffmpeg")?;
    // stderr is drained on its own thread so a chatty FFmpeg cannot fill the pipe and stall.
    let stderr = child.stderr.take().map(|e| {
        std::thread::Builder::new()
            .name("upscaler-ffmpeg-stderr".into())
            .spawn(move || std::io::read_to_string(e).unwrap_or_default())
    });
    let mut last = -5.0;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let (Some(us), Some(total)) = (line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()), duration)
                && total > 0.0
            {
                let pct = (us / 1e6 / total * 100.0).clamp(0.0, 100.0);
                if pct - last >= 5.0 {
                    last = pct;
                    tracing::info!("{what}: {pct:.0}%");
                }
            }
        }
    }
    let status = child.wait()?;
    let errors = stderr.and_then(|t| t.ok()).and_then(|t| t.join().ok()).unwrap_or_default();
    if !status.success() {
        bail!("ffmpeg failed ({status}): {}", errors.trim());
    }
    Ok(())
}

/// Smallest factor Real-ESRGAN offers that reaches the target; FFmpeg scales the rest.
/// shortcut: the general-photo models (`realesrgan-x4plus*`) only do 4x; the anime video
/// models do 2, 3 and 4.
fn esrgan_factor(model: &str, source_h: u32, target_h: u32) -> u32 {
    if model.contains("x4plus") {
        return 4;
    }
    [2, 3, 4].into_iter().find(|&s| source_h * s >= target_h).unwrap_or(4)
}

/// Decode to PNGs, upscale the directory with Real-ESRGAN, encode the frames back with the
/// source's audio and subtitles.
/// shortcut: assumes constant frame rate; variable-rate sources come out at their average.
fn esrgan(config: &Config, tools: &Tools, media: &Media, input: &Path, plan: &Plan, output: &Path) -> Result<()> {
    let esrgan = tools.realesrgan.as_ref().context("realesrgan-ncnn-vulkan not found")?;
    let base = if config.work_dir.as_os_str().is_empty() { std::env::temp_dir() } else { config.work_dir.clone() };
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let work = base.join(format!("upscaler-{}-{stamp}", std::process::id()));
    let (frames, upscaled) = (work.join("in"), work.join("out"));
    std::fs::create_dir_all(&frames).and_then(|()| std::fs::create_dir_all(&upscaled)).with_context(|| format!("creating {}", work.display()))?;
    let _cleanup = RemoveOnDrop(work.clone());

    let duration = media.duration_seconds;
    ffmpeg(
        tools
            .ffmpeg()
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-progress", "pipe:1", "-nostats", "-i"])
            .arg(input)
            .args(["-map", "0:v:0", "-fps_mode", "passthrough"])
            .arg(frames.join("%08d.png")),
        duration,
        "extracting frames",
    )?;

    let factor = esrgan_factor(&config.realesrgan_model, media.height, plan.height);
    tracing::info!(model = %config.realesrgan_model, factor, "running Real-ESRGAN (slow; no progress until it finishes)");
    let status = tools::command(esrgan)
        .arg("-i")
        .arg(&frames)
        .arg("-o")
        .arg(&upscaled)
        .args(["-n", &config.realesrgan_model, "-s", &factor.to_string(), "-f", "png"])
        .stdout(Stdio::null())
        .status()
        .with_context(|| format!("running {}", esrgan.display()))?;
    if !status.success() {
        bail!("Real-ESRGAN failed ({status})");
    }
    let _ = std::fs::remove_dir_all(&frames); // half the disk back before encoding

    let mut cmd = tools.ffmpeg();
    cmd.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"])
        .args(["-framerate", &media.frame_rate, "-i"])
        .arg(upscaled.join("%08d.png"))
        .arg("-i")
        .arg(input)
        .args(["-map", "0:v:0", "-map", "1:a?", "-map", "1:s?"])
        .args(["-vf", &format!("scale={}:{}:flags=lanczos,format=yuv420p", plan.width, plan.height)])
        .args(["-c:v", &plan.encoder.name])
        .args(&plan.encoder.args)
        .args(["-c:a", "copy", "-c:s", "copy", "-shortest"])
        .arg(output);
    ffmpeg(&mut cmd, duration, "encoding")
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(dir = %self.0.display(), error = %e, "could not remove scratch directory");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_files_keep_their_container() {
        assert_eq!(partial_path(Path::new("out/a.upscaled-3840x2160.mkv")), Path::new("out/a.upscaled-3840x2160.partial.mkv"));
    }

    #[test]
    fn esrgan_picks_the_smallest_sufficient_factor() {
        assert_eq!(esrgan_factor("realesr-animevideov3", 1080, 2160), 2);
        assert_eq!(esrgan_factor("realesr-animevideov3", 720, 2160), 3);
        assert_eq!(esrgan_factor("realesr-animevideov3", 480, 2160), 4);
        assert_eq!(esrgan_factor("realesrgan-x4plus", 1080, 2160), 4);
    }
}
