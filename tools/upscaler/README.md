# upscaler

Automated GPU video upscaling for Windows 11. This is the groundwork for a local app: a
command-line core that plans and runs upscale jobs and can watch a folder unattended. A GUI or
tray front end can sit on top later without changing how jobs work.

It is a **standalone crate**, not part of the VIctory workspace: its dependencies stay out of
the root `Cargo.lock`, which is hashed into every user's shader-cache key.

## What it does

FFmpeg does decoding, containers, audio and subtitles. This tool picks the GPU chain that
really works on the machine, by running each one on a second of generated frames, then runs it:

| Backend | Scaling | Encoder | Notes |
|---|---|---|---|
| `nvidia` | `scale_cuda` (Lanczos) after NVDEC | NVENC | Frames stay in video memory. The fastest. |
| `vulkan` | `libplacebo` (EWA Lanczos, sharp) | NVENC / AMF / Quick Sync / x265 | Any Vulkan GPU. |
| `realesrgan` | Real-ESRGAN, frame by frame | the best working one | Neural network. The best quality on animation and soft sources. Slow, and needs scratch disk space. |
| `cpu` | `scale` (Lanczos) | x264/x265/SVT-AV1 | Used when no GPU chain works. |

`auto` takes the first of `nvidia`, `vulkan`, `cpu` that works. It never picks `realesrgan`,
because that backend is slower by orders of magnitude.

Outputs are named `<name>.upscaled-<W>x<H>.mkv`. Each one is written as `.partial.mkv` and
renamed when it is complete, so a finished name always means a finished file.

## Setup (Windows 11)

1. Install Rust: `rustup` picks up the pinned toolchain from the repository root.
2. Get an FFmpeg build with NVENC/CUDA and libplacebo, such as a "full" build from gyan.dev or
   BtbN. Put `ffmpeg.exe` and `ffprobe.exe` beside `upscaler.exe` or on `PATH`.
3. Optional: download `realesrgan-ncnn-vulkan` (from the Real-ESRGAN releases, with its
   `models` folder) and put it beside `upscaler.exe` or on `PATH`.
4. Build:
   ```
   cargo build --release --locked --manifest-path tools\upscaler\Cargo.toml
   ```
   The executable is `tools\upscaler\target\release\upscaler.exe`.

## Use

```
upscaler probe --all                             # which chains work on this PC
upscaler run clip.mp4 --height 2160              # one file, 4K output beside it
upscaler run *.mkv -o D:\out --backend realesrgan --scale 2
upscaler run clip.mp4 --dry-run                  # print the plan, run nothing
upscaler init-config                             # write upscaler.toml with defaults
upscaler watch --input D:\in --output D:\out     # unattended, until Ctrl+C
```

Settings come from `upscaler.toml`, found in this order: `--config`, `UPSCALER_CONFIG`,
beside the exe, the current directory. Flags override the file. `upscaler.example.toml` lists
every key. Logging is controlled with `UPSCALER_LOG` (for example `UPSCALER_LOG=debug`).

To run watch mode at logon, create a Task Scheduler task that runs
`upscaler.exe watch` at logon. Child processes start without console windows.

## Layout

| File | Role |
|---|---|
| `src/main.rs` | the CLI and the watch loop |
| `src/config.rs` | `upscaler.toml` and its defaults |
| `src/tools.rs` | finding FFmpeg and Real-ESRGAN, and probing which chains work |
| `src/plan.rs` | output size, encoder settings and FFmpeg arguments (pure, unit-tested) |
| `src/media.rs` | `ffprobe` JSON to picture size, frame rate and duration |
| `src/job.rs` | running a job: progress, partial-then-rename, the Real-ESRGAN frame pipeline |
| `src/watch.rs` | "settled file" detection for the watched folder |

## Not done yet (next steps)

- A GUI or tray front end with a queue view (the `job` and `watch` modules are ready to be
  driven from one).
- HDR/10-bit passthrough. Output is 8-bit 4:2:0 for now.
- Further backends, each as another `Backend`: NVIDIA RTX Video Super Resolution (Maxine VFX
  SDK) and a DirectML/ONNX model running in process.
- Cancelling a running job, and streaming Real-ESRGAN progress.
- Variable-frame-rate sources in the Real-ESRGAN path.

## Checks

```
cargo clippy --manifest-path tools/upscaler/Cargo.toml --all-targets --locked -- -D warnings
cargo test   --manifest-path tools/upscaler/Cargo.toml --locked
```

The tests need no GPU and no FFmpeg.
