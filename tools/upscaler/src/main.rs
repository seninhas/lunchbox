//! `upscaler`: automated GPU video upscaling for Windows 11.
//!
//! The groundwork for a local app: a command-line core that a GUI or tray front end can later
//! drive (or replace `main` for) without changing how jobs are planned and run.
//!
//! - `probe` finds FFmpeg and tries every GPU chain on this machine (`tools.rs`).
//! - `run` upscales the files given (`plan.rs` decides, `job.rs` does).
//! - `watch` upscales whatever settles in a folder, forever (`watch.rs`).
//! - `init-config` writes `upscaler.toml` with every default spelled out (`config.rs`).
//!
//! Why FFmpeg as the engine rather than our own D3D12/CUDA pipeline: decode, colour handling,
//! containers, audio and subtitle passthrough are the bulk of a video tool and FFmpeg already
//! has them all, with NVDEC/NVENC, AMF and Quick Sync. What is ours is choosing a chain that
//! really works on this GPU, and running it unattended. A neural backend (Real-ESRGAN) plugs
//! in as an external frame stage; later ones (NVIDIA RTX Video, a DirectML model) go the
//! same way, as another `Backend`.

mod config;
mod job;
mod media;
mod plan;
mod tools;
mod watch;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use config::Config;
use media::Media;
use plan::{BackendChoice, Codec, Target};
use tools::Tools;

#[derive(Parser)]
#[command(version, about = "Automated GPU video upscaling (FFmpeg + NVENC/AMF/QSV/Vulkan, optional Real-ESRGAN)")]
struct Cli {
    /// Settings file (default: UPSCALER_CONFIG, then upscaler.toml beside the exe or here).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(clap::Args, Default)]
struct Overrides {
    /// Which upscaler to use; `auto` takes the best one that works here.
    #[arg(long, value_enum)]
    backend: Option<BackendChoice>,
    /// Multiply width and height by this.
    #[arg(long, conflicts_with = "height")]
    scale: Option<u32>,
    /// Output height in pixels (width follows the aspect ratio), e.g. 2160.
    #[arg(long)]
    height: Option<u32>,
    #[arg(long, value_enum)]
    codec: Option<Codec>,
    /// Constant quality, lower is better (CQ for NVENC, CRF for software).
    #[arg(long)]
    quality: Option<u8>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Find FFmpeg and test which GPU upscaling chains work on this machine.
    Probe {
        /// Try every chain instead of stopping at the best.
        #[arg(long)]
        all: bool,
    },
    /// Upscale the given videos.
    Run {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Where outputs go (default: beside each input).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Plan and print, run nothing.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        overrides: Overrides,
    },
    /// Upscale every video that settles in a folder, until stopped (Ctrl+C).
    Watch {
        /// Folder to watch (default: `watch.input` in upscaler.toml).
        #[arg(long)]
        input: Option<PathBuf>,
        /// Folder for outputs (default: `watch.output` in upscaler.toml).
        #[arg(long)]
        output: Option<PathBuf>,
        #[command(flatten)]
        overrides: Overrides,
    },
    /// Write upscaler.toml with every setting at its default.
    InitConfig {
        #[arg(default_value = "upscaler.toml")]
        path: PathBuf,
        #[arg(long)]
        force: bool,
    },
}

impl Overrides {
    fn apply(&self, config: &mut Config) {
        if let Some(b) = self.backend {
            config.backend = b;
        }
        if let Some(s) = self.scale {
            config.target = Target::Scale(s);
        }
        if let Some(h) = self.height {
            config.target = Target::Height(h);
        }
        if let Some(c) = self.codec {
            config.codec = c;
        }
        if let Some(q) = self.quality {
            config.quality = q;
        }
    }
}

fn main() -> ExitCode {
    let filter = tracing_subscriber::EnvFilter::try_from_env("UPSCALER_LOG").unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let mut config = Config::load(cli.config.as_deref())?;
    match cli.command {
        Cmd::InitConfig { path, force } => {
            if path.exists() && !force {
                bail!("{} exists; pass --force to overwrite it", path.display());
            }
            std::fs::write(&path, Config::default().to_toml()?).with_context(|| format!("writing {}", path.display()))?;
            println!("wrote {}", path.display());
            Ok(())
        }
        Cmd::Probe { all } => probe(&config, all),
        Cmd::Run { inputs, output, dry_run, overrides } => {
            overrides.apply(&mut config);
            let (tools, candidates, backend) = prepare(&config)?;
            let mut failures = 0;
            for input in &inputs {
                let dir = output.clone().unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_default());
                if let Err(e) = one(&config, &tools, &candidates, backend, input, &dir, dry_run) {
                    tracing::error!(input = %input.display(), "{e:#}");
                    failures += 1;
                }
            }
            if failures > 0 {
                bail!("{failures} of {} inputs failed", inputs.len());
            }
            Ok(())
        }
        Cmd::Watch { input, output, overrides } => {
            overrides.apply(&mut config);
            let input = input.unwrap_or_else(|| config.watch.input.clone());
            let output = output.unwrap_or_else(|| config.watch.output.clone());
            if input.as_os_str().is_empty() || output.as_os_str().is_empty() {
                bail!("watch needs an input and an output folder (--input/--output or [watch] in upscaler.toml)");
            }
            std::fs::create_dir_all(&output).with_context(|| format!("creating {}", output.display()))?;
            if same_dir(&input, &output) {
                bail!("the watched folder and the output folder must differ, or outputs would be upscaled again");
            }
            watch_loop(&config, &input, &output)
        }
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Finds the tools, surveys the chains and resolves the configured backend.
fn prepare(config: &Config) -> Result<(Tools, Vec<tools::Candidate>, plan::Backend)> {
    let tools = Tools::find(config)?;
    let candidates = tools::survey(&tools, config.codec, config.quality, false);
    let backend = job::resolve(config.backend, &tools, &candidates)?;
    tracing::info!(?backend, "backend chosen");
    Ok((tools, candidates, backend))
}

fn one(config: &Config, tools: &Tools, candidates: &[tools::Candidate], backend: plan::Backend, input: &Path, dir: &Path, dry_run: bool) -> Result<()> {
    let media = Media::probe(tools, input)?;
    let plan = job::plan(config, backend, candidates, &media, input, dir)?;
    if dry_run {
        println!("{} -> {}: {}", input.display(), plan.output.display(), plan.describe(&media));
        return Ok(());
    }
    if plan.output.exists() {
        tracing::info!(output = %plan.output.display(), "already done, skipping");
        return Ok(());
    }
    job::run(config, tools, &media, input, &plan)
}

fn probe(config: &Config, all: bool) -> Result<()> {
    let tools = Tools::find(config)?;
    println!("ffmpeg:     {} ({})", tools.ffmpeg.display(), tools.version().unwrap_or_else(|e| e.to_string()));
    println!("ffprobe:    {}", tools.ffprobe.display());
    match &tools.realesrgan {
        Some(p) => println!("realesrgan: {}", p.display()),
        None => println!("realesrgan: not found (only needed for --backend realesrgan)"),
    }
    println!();
    let candidates = tools::survey(&tools, config.codec, config.quality, all);
    for c in &candidates {
        let verdict = match &c.result {
            Ok(()) => "works".to_string(),
            Err(e) => format!("no: {e}"),
        };
        println!("{:<8} + {:<12} {verdict}", format!("{:?}", c.backend).to_lowercase(), c.encoder.name);
    }
    match job::resolve(BackendChoice::Auto, &tools, &candidates) {
        Ok(b) => println!("\nauto picks: {}", format!("{b:?}").to_lowercase()),
        Err(e) => println!("\n{e}"),
    }
    Ok(())
}

/// True if any finished output for `input` is already in `dir`, whatever size it was made at.
fn already_done(input: &Path, dir: &Path) -> bool {
    let Some(stem) = input.file_stem().map(|s| s.to_string_lossy().into_owned()) else { return false };
    let prefix = format!("{stem}.upscaled-");
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.starts_with(&prefix) && !name.contains(".partial.")
    })
}

fn watch_loop(config: &Config, input: &Path, output: &Path) -> Result<()> {
    let (tools, candidates, backend) = prepare(config)?;
    let mut watcher = watch::Watcher::default();
    tracing::info!(input = %input.display(), output = %output.display(), every = config.watch.poll_seconds, "watching");
    loop {
        let ready = match watcher.settled(input, &config.watch.extensions) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("{e:#}");
                Vec::new()
            }
        };
        for file in ready.into_iter().filter(|f| !already_done(f, output)) {
            if let Err(e) = one(config, &tools, &candidates, backend, &file, output, false) {
                tracing::error!(input = %file.display(), "{e:#}; will not retry unless the file changes");
                watcher.mark_failed(&file);
            }
        }
        watch::sleep(config.watch.poll_seconds);
    }
}
