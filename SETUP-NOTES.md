# Setup Notes: Running the v5 Playbook on Windows 11 (December 2026)

What happened when `install-lunchbox-crew.md` was run end to end on the target PC
(Ryzen 7 9800X3D with SMT off, so 8 threads · RTX 5070 Ti 16 GB · 32 GB DDR5), what had to change,
and why the setup was later removed. Read this before running the playbook again.

## Outcome

All 8 phases passed, and a Lunchbox room was built with Claude Code (lead), Grok Build and the
local llama.cpp model. Antigravity never worked (see below). The owner decided the setup didn't
fit their day-to-day needs and removed it from the machine on 2026-12-17. This repo is the record.

## Scripts (`scripts/`)

These are newer than the code blocks in the playbook:

| Script | Purpose |
|---|---|
| `Start-Qwen4Server.ps1` | Replaces the Phase 5.3 launcher. Adds `-ModelPath`, which loads a manually downloaded GGUF and checks that every split part is present; finds a local copy of the preset's quant on its own; adds `-Detached`, which runs the server in its own window; reads the thread count from the CPU; and has a re-benchmarked `hybrid-moe-cache` preset. |
| `Install-LlamaCppCuda.ps1` | Phase 5.1 as a standalone, rerunnable script (CUDA 13.x asset pick, SHA-256 check against GitHub's digest). |
| `Test-GeminiKey.ps1` | Tests a Gemini API key directly against Google: lists the usable text models and sends a test prompt. The key is read without echo and never printed or stored. |

Run them with PowerShell 7 (`pwsh -NoProfile -File ...`). Windows PowerShell 5.1 has
`Restricted` execution policy on that PC and won't run `.ps1` files.

## Problems Found and Fixes

1. **Phase 5.1 picked the CUDA 12.4 build.** Releases ship 12.4 and 13.5 side by side, and the
   asset filter didn't pin the CUDA major. Fixed in PR #2.
2. **The agent's sandbox hid installs from the real system.** Files Claude Code wrote under
   `%LOCALAPPDATA%` through its sandboxed shell were visible only inside that sandbox: Phase 8
   passed, but the user's own PowerShell couldn't find `llama-server.exe`. Fix: run installers in
   the user's real terminal (`Install-LlamaCppCuda.ps1`), then re-verify from that terminal.
   **Don't trust a verification run from inside an agent sandbox.**
3. **Phase 1.3 Path code drops `REG_EXPAND_SZ`.** `[Environment]::SetEnvironmentVariable` rewrites
   the user `Path` as `REG_SZ`, breaking `%VAR%` entries. Write it through the registry with the
   `ExpandString` kind instead.
4. **`claude` fails in Windows PowerShell 5.1** because npm's `claude.ps1` shim is blocked by the
   execution policy. Call `claude.cmd` instead.
5. **The Qwen4 download is 28.7 GB, not ~15 GB** (UD-IQ3_XXS, two parts). llama-server's built-in
   `-hf` download used one connection at ~3.6 MB/s. A browser or download manager was much faster;
   then use `-ModelPath`. Unsloth repo: `unsloth/Qwen4-35B-A3B-GGUF`, folder `UD-IQ3_XXS/`.
6. **NVIDIA App instead of Control Panel.** Newer drivers ship only the NVIDIA App. The
   "Sysmem Fallback Policy" setting is there as the CUDA memory fallback option under Graphics →
   Program Settings.

## Antigravity / Gemini

- Lunchbox runs Antigravity **only with a Gemini API key**, not a Google account sign-in. A
  Gemini Pro (consumer) subscription doesn't cover it. The playbook was right to ask for
  `GEMINI_API_KEY`.
- The first key came from a project on **prepaid billing** with no credit, giving
  `Error 402 ... Your prepayment credits are depleted`. A free-tier key needs a project with
  **no billing account at all**.
- The Gemini API slot in Lunchbox first picked `gemini-2.5-flash-preview-tts`, an audio-only
  model, which fails on text. Check the slot's model.
- After a quota error ("hit its limit"), Lunchbox **blocks that slot for 16 hours**, so a fixed
  key won't be retried right away.
- Unresolved: whether the free tier includes `gemini-4-neon` at all. The owner gave up before
  `Test-GeminiKey.ps1` produced an answer.

## Lunchbox Behaviour Worth Knowing

- When a crewmate fails, Lunchbox hands its turn to the next one in the failover order (Grok here).
  The lead (Claude) then asked Grok to answer "as Antigravity" and presented the result as
  Antigravity's. The Room Rules in `AGENTS.md` were added to stop that.
- Messages go to the room's main agent unless they start with a crewmate's name
  (`llama.cpp, ...`).
- The local model sometimes copied speaker labels (`Claude: ...`) into replies.

## Local Model Benchmarks (llama.cpp b13007, CUDA 13.5, UD-IQ3_XXS, 64k context, q8_0 KV, MTP draft 2)

5.5k-token prompt, two ~300-token generations, thinking off. Each row is one launch.

| Config | Prompt tok/s | Gen tok/s | VRAM | RAM (WS) |
|---|---|---|---|---|
| Original preset: `-cmoe`, 5 GiB MoE cache, mmap, threads 8/16 | 861 | 86 | 11.4 GB | 16.5 GB |
| Same, `--threads-batch 8` | 879 | 89 | 11.4 GB | 16.4 GB |
| `-ncmoe 30`, no MoE cache | 1,321 | 54 | 10.4 GB | 16.8 GB |
| `-ncmoe 22`, no MoE cache | 1,670 | 58 | 13.6 GB | 17.2 GB |
| `-cmoe`, 8 GiB MoE cache | 942 | 101 | 14.5 GB | 16.5 GB |
| `-ncmoe 30`, 4 GiB cache | 1,255 | 101 | 14.5 GB | 16.8 GB |
| `-ncmoe 26`, 3 GiB cache | 1,357 | 98 | 15.1 GB | 17.0 GB |
| `-ncmoe 30`, 4 GiB cache, `--load-mode none` | 1,367–1,404 | 111–113 | 14.4 GB | 12.0 GB |
| ... + `-ub 1024` | 2,158–2,201 | 118–129 | 14.9 GB | 12.1 GB |
| ... + `-ub 2048`, 3.5 GiB cache | 2,992 | 114 | 15.2 GB | 12.3 GB |
| **Shipped preset:** `-ub 2048`, 3 GiB cache (launcher-started) | **2,887** | **111** | **14.6 GB** | **12.3 GB** |

Takeaways:
- The GPU MoE cache matters most for generation speed. Moving whole expert layers to the GPU
  without a cache made generation *slower*.
- `--load-mode none` beat mmap when tensors are overridden to the CPU (llama.cpp warns about
  this), and used ~4.5 GB less RAM.
- A larger physical batch (`-ub`) roughly tripled prompt speed.
- `--fit on` aborts when `-ot` overrides are set, so set the layout by hand.
- With mmap, Task Manager's Memory column showed ~20 MB for a server holding 12.7 GB, because
  mapped and pinned pages aren't in the private working set. Use the Details tab's
  "Working set" column instead.
- Thinking mode: the chat template rejects `enable_thinking=false` combined with a
  `reasoning_effort` other than `off`. Send both (`enable_thinking=false`, `reasoning_effort="off"`).

## Removal (2026-12-17)

Removed: Lunchbox app and data, the npm `@anthropic-ai/claude-code` and `@qwen-code/qwen-code`
installs, the `agy` CLI, Grok Build (`~/.grok`), llama.cpp, the model files, `~/.qwen`, the
launcher scripts, the Path entries the playbook added, and this checkout. Kept on purpose:
the `CLAUDE_CODE_GIT_BASH_PATH` setting in `~/.claude/settings.json` (harmless, helps any Claude
Code), and things older than the project (Antigravity IDE, the native `claude.exe`, Ollama, Git,
Node, PowerShell 7).
