# Automated Setup Playbook (Windows 11 — Audited v5): Lunchbox + Claude Code + Gemini 4 Neon + Grok Build + Local Qwen 4

> **STEP 0 — YOU RUN THIS BOOTSTRAP YOURSELF (interactive Windows PowerShell window):**
> These are the steps that pipe a remote installer into PowerShell or need your sign-in. Claude Code's safety checks block an agent from running them for you, so do them once by hand. Skip any line whose tool already reports a version.
>
> ```powershell
> winget install --id Git.Git -e --source winget
> winget install --id Microsoft.PowerShell -e --source winget
> irm https://claude.ai/install.ps1 | iex              # skip if `claude --version` already works
> irm https://antigravity.google/cli/install.ps1 | iex  # Antigravity CLI (agy)  -> %LOCALAPPDATA%\agy\bin
> irm https://x.ai/cli/unified/install.ps1 | iex        # Grok Build CLI (grok)  -> %USERPROFILE%\.grok\bin
> claude                                                # sign in once, then /exit
> ```
>
> Install the **Lunchbox** desktop app by hand from https://mylunchbox.dev (or the GitHub releases page that site links to). Check the download comes from there before running it.
>
> Then open a **new `pwsh` (PowerShell 7) window** in your project folder and run:
> `claude "Read install-lunchbox-crew.md and carry out Phases 1 through 8"`

> **AGENT EXECUTION DIRECTIVE (FOR CLAUDE CODE ON WINDOWS 11):**
> You are running inside **Claude Code (`claude`)** on **Windows 11**. Your Bash tool runs **Git Bash**, not PowerShell. Run each PowerShell block in this playbook with your **PowerShell tool** if you have one. Otherwise save the block to a temporary `.ps1` file and run `pwsh -NoProfile -File <file>` (PowerShell 7's default execution policy, RemoteSigned, allows local scripts).
>
> * **Do not** pass `-ExecutionPolicy Bypass`, pipe remote scripts into `iex`, or edit your own permission settings.
> * If a command is denied or fails, **stop that step**, record what failed, carry on with steps that don't depend on it, and report every skipped step at the end. Never work around a denial.
> * Phases 3, 4 and 6 only **verify** tools you installed in Step 0. If one is missing, report it; don't install it.
>
> **Target Hardware Profile:**
>
> * **CPU:** AMD Ryzen 7 9800X3D (8C / 16T, Zen 5 3D V-Cache — asymmetric `-t 8 -tb 16` threading for host MoE routing & NVMe Engram lookups)
> * **GPU:** NVIDIA GeForce RTX 5070 Ti (16 GB GDDR7 VRAM, Blackwell `sm_120` CUDA architecture)
> * **RAM & Storage:** 32 GB DDR5 System Memory + PCIe NVMe SSD
> * **OS:** Windows 11 x64 (Native Win64 binaries throughout so the Lunchbox Electron desktop app spawns every tool directly)
>
> **Strict Guardrails (Audited v5):**
>
> 1. **NO OpenAI / ChatGPT / Codex:** Never install, configure, or reference `@openai/codex`, ChatGPT plans, or OpenAI cloud keys.
> 2. **NO Vulkan `winget` `llama.cpp` & NO `/releases/latest` Source-Tag Trap:** `winget install ggml.llamacpp` installs a Vulkan build, and `ggml-org/llama.cpp`'s semantic `/releases/latest` hosts source archives rather than prebuilt Windows zips. Query `/releases?per_page=15` and pull the newest **`b12977+`** release containing both `llama-*-bin-win-cuda-13.*-x64.zip` and `cudart-llama-bin-win-cuda-13.*-x64.zip`.
> 3. **NO Bogus `CUDA_DISABLE_UNIFIED_MEMORY` & NO 16 GB VRAM / 32 GB DDR5 Leaks:** `CUDA_DISABLE_UNIFIED_MEMORY` does not exist in CUDA or `llama.cpp`. Protect VRAM and DDR5 with `--fit on --fit-target 2048`, `--no-mmproj`, capped `--cache-ram`, NVMe streaming (`--load-mode mmap --lazy-mode on -ot per_layer_token_embd=CPU`), and MTP drafting (`--spec-type draft-mtp --spec-draft-n-max 2 --parallel 1`). **Phase 5.2 checks every one of these flags against the installed `llama-server --help` before the launcher is written.**
> 4. **NO `Orchestrator (Neon)` Inside Lunchbox:** Pin direct **`gemini-4-neon`** (`medium` / `high` / `xhigh`) instead, and configure a Google `GEMINI_API_KEY` inside Lunchbox Settings.
> 5. **NO UTF-8 BOM in JSON Configs & NO Interactive TUI Hang:** Always write JSON/scripts with `[System.IO.File]::WriteAllText($path, $text, [System.Text.UTF8Encoding]::new($false))`. Never run bare `agy`, `grok`, or `qwen` without `--version` or `--help` flags.

---

## Phase 1: Host Diagnostics, Prerequisites & Deterministic Windows `Path`

### 1.1 Hardware, Disk Space & Blackwell (`sm_120`) Sanity Check

```powershell
Write-Host "=== PHASE 1: HOST, STORAGE & RTX 5070 Ti CUDA CHECK ===" -ForegroundColor Cyan
[System.Environment]::OSVersion.VersionString
nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader

# Guard against NVIDIA tool bug setting CUDA_VISIBLE_DEVICES=-1 on Windows
if ($env:CUDA_VISIBLE_DEVICES -eq "-1") {
    Write-Warning "Detected CUDA_VISIBLE_DEVICES=-1 blocking GPU visibility! Clearing User/Process variable..."
    [Environment]::SetEnvironmentVariable("CUDA_VISIBLE_DEVICES", $null, "User")
    Remove-Item Env:\CUDA_VISIBLE_DEVICES -ErrorAction SilentlyContinue
}

$FreeGB = [math]::Round((Get-PSDrive C).Free / 1GB, 1)
Write-Host "C: Drive Free Space: $FreeGB GB (Need >= 32 GB for a single Qwen4-35B-A3B GGUF; >= 65 GB for multiple quants)"
```

### 1.2 Confirm Core Prerequisites (`Git`, `PowerShell 7`, `Node.js 22+`)

Step 0 should already have installed these. This block fills any gap with `winget` (no remote scripts). `@qwen-code/qwen-code` needs **Node.js 22 or newer**.

```powershell
if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    winget install --id Git.Git -e --source winget --accept-package-agreements --accept-source-agreements --silent
}
if (-not (Get-Command pwsh -ErrorAction SilentlyContinue)) {
    winget install --id Microsoft.PowerShell -e --source winget --accept-package-agreements --accept-source-agreements --silent
}

$NeedNode22 = $true
if (Get-Command node -ErrorAction SilentlyContinue) {
    $NodeVer = (node -v) -replace '^v',''
    if ([int]($NodeVer.Split('.')[0]) -ge 22) { $NeedNode22 = $false }
}
if ($NeedNode22) {
    winget install --id OpenJS.NodeJS.LTS -e --source winget --accept-package-agreements --accept-source-agreements --silent
}
```

### 1.3 Register CLI Directories in the Windows User `Path`

Lunchbox is an Electron app and reads the User + Machine `Path`. Register:

* `%USERPROFILE%\.local\bin` (`claude.exe` from the native installer + `Start-Qwen4Server.ps1`)
* `%LOCALAPPDATA%\agy\bin` (`agy.exe` — Antigravity CLI)
* `%USERPROFILE%\.grok\bin` (`grok.exe` — Grok Build CLI)
* `%LOCALAPPDATA%\llama.cpp-cuda` (`llama-server.exe` CUDA 13.x)
* `%APPDATA%\npm` (`qwen.cmd`, and `claude.cmd` if Claude Code was installed with npm)

```powershell
$RequiredPaths = @(
    "$env:USERPROFILE\.local\bin",
    "$env:LOCALAPPDATA\agy\bin",
    "$env:USERPROFILE\.grok\bin",
    "$env:LOCALAPPDATA\llama.cpp-cuda",
    "$env:APPDATA\npm"
)

foreach ($dir in $RequiredPaths) {
    if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
}

$CurrentUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathList = @(($CurrentUserPath -split ";") | Where-Object { $_ -ne "" })
$Updated = $false

foreach ($dir in $RequiredPaths) {
    if ($PathList -notcontains $dir) {
        $PathList += $dir
        $Updated = $true
        Write-Host "Registered in Windows User Path: $dir"
    }
}

if ($Updated) {
    [Environment]::SetEnvironmentVariable("Path", ($PathList -join ";"), "User")
}

$env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
```

---

## Phase 2: Pin Claude Code's Git Bash Path Safely

Find `bash.exe` from wherever Git is installed, and add `CLAUDE_CODE_GIT_BASH_PATH` to `%USERPROFILE%\.claude\settings.json` (BOM-free UTF-8). Works in Windows PowerShell 5.1 and PowerShell 7. **If the existing file can't be parsed, the block stops and leaves it untouched.**

```powershell
claude --version

$GitExe = (Get-Command git -ErrorAction SilentlyContinue).Source
$GitBashPath = if ($GitExe) { Join-Path (Split-Path (Split-Path $GitExe -Parent) -Parent) "bin\bash.exe" } else { "C:\Program Files\Git\bin\bash.exe" }
$ClaudeDir = Join-Path $env:USERPROFILE ".claude"
$ClaudeSettingsPath = Join-Path $ClaudeDir "settings.json"

if (-not (Test-Path $GitBashPath)) {
    Write-Warning "bash.exe not found at $GitBashPath; skipping Phase 2."
} else {
    if (-not (Test-Path $ClaudeDir)) { New-Item -ItemType Directory -Path $ClaudeDir -Force | Out-Null }

    $Settings = [pscustomobject]@{}
    if (Test-Path $ClaudeSettingsPath) {
        $Raw = [System.IO.File]::ReadAllText($ClaudeSettingsPath)
        if ($Raw.Trim()) {
            try {
                $Settings = $Raw | ConvertFrom-Json -ErrorAction Stop
            } catch {
                throw "~/.claude/settings.json is not valid JSON; left it unchanged. Fix it by hand, then re-run Phase 2."
            }
        }
    }

    if (-not $Settings.PSObject.Properties['env'] -or $null -eq $Settings.env) {
        $Settings | Add-Member -NotePropertyName env -NotePropertyValue ([pscustomobject]@{}) -Force
    }
    if ($Settings.env.PSObject.Properties['CLAUDE_CODE_GIT_BASH_PATH']) {
        Write-Host "CLAUDE_CODE_GIT_BASH_PATH already set to $($Settings.env.CLAUDE_CODE_GIT_BASH_PATH); leaving it."
    } else {
        Copy-Item $ClaudeSettingsPath "$ClaudeSettingsPath.bak" -Force -ErrorAction SilentlyContinue
        $Settings.env | Add-Member -NotePropertyName CLAUDE_CODE_GIT_BASH_PATH -NotePropertyValue $GitBashPath
        $JsonOut = $Settings | ConvertTo-Json -Depth 20
        [System.IO.File]::WriteAllText($ClaudeSettingsPath, $JsonOut, [System.Text.UTF8Encoding]::new($false))
        Write-Host "Pinned CLAUDE_CODE_GIT_BASH_PATH=$GitBashPath (backup: settings.json.bak)"
    }
}
```

---

## Phase 3: Verify Google Antigravity CLI (`agy` — Direct `gemini-4-neon`)

Installed by you in Step 0. Lunchbox supports **Antigravity (`agy`)**, exposing **Gemini 4 Neon** (`gemini-4-neon`, `-medium`, `-high`, `-xhigh`).

* Inside Lunchbox, pin `agy` directly to **`gemini-4-neon`** (`high` / `xhigh`), not `Orchestrator (Neon)`, and add a Google `GEMINI_API_KEY` in Lunchbox Settings.
* Do **not** pre-write keys into `~/.gemini/antigravity-cli/settings.json` before `agy`'s first-run wizard runs. Run **only** `agy --version` here.

```powershell
$Agy = "$env:LOCALAPPDATA\agy\bin\agy.exe"
if (Test-Path $Agy) { & $Agy --version }
else { Write-Warning "agy not found. Run Step 0's Antigravity line yourself: irm https://antigravity.google/cli/install.ps1 | iex" }
```

---

## Phase 4: Verify xAI Grok Build CLI (`grok`)

Installed by you in Step 0 from xAI's documented installer (`https://x.ai/cli/unified/install.ps1`, per docs.grok.com/build/overview). Headless auth variable: `XAI_API_KEY`. Run `--version` only so it doesn't block on browser sign-in.

```powershell
$env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
$GrokFound = Get-Command grok -ErrorAction SilentlyContinue
if ($GrokFound) {
    $GrokDir = Split-Path $GrokFound.Source -Parent
    $CurrentUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (($CurrentUserPath -split ";") -notcontains $GrokDir) {
        [Environment]::SetEnvironmentVariable("Path", "$CurrentUserPath;$GrokDir", "User")
    }
    grok --version
} else {
    Write-Warning "grok not found. Run Step 0's Grok line yourself: irm https://x.ai/cli/unified/install.ps1 | iex"
}
```

---

## Phase 5: Install Native CUDA 13.x `llama.cpp` (`b12977+`) + Local `Qwen4-35B-A3B` Engine

### Memory Plan (RTX 5070 Ti 16 GB + 9800X3D + 32 GB DDR5)

* `--fit on --fit-target 2048` reserves 2 GiB of VRAM for Windows DWM + Lunchbox + browser instead of a hardcoded `-ngl 99`.
* `--no-mmproj` skips the ~900 MB vision projector on coding runs (`-EnableVision` turns it back on).
* `--cache-ram 2048` (`0` on `max-quality-4bit`) overrides `llama-server`'s 8 GiB default host prompt cache.
* `--load-mode mmap --lazy-mode on -ot per_layer_token_embd=CPU` streams the per-layer embeddings from NVMe via `$env:LLAMA_CACHE`.
* `--spec-type draft-mtp --spec-draft-n-max 2 --parallel 1` uses the model's built-in MTP draft head. `--threads 8 --threads-batch 16` maps decoding to the 8 physical cores and prefill to all 16 threads.

The accuracy percentages quoted for each quant below come from the original playbook and have not been independently checked.

### 5.1 Download Official Prebuilt Windows x64 CUDA `llama.cpp` + `cudart` DLLs (checksum-verified)

```powershell
$LlamaDir = "$env:LOCALAPPDATA\llama.cpp-cuda"
$LlamaExe = Join-Path $LlamaDir "llama-server.exe"

if (-not (Test-Path $LlamaExe)) {
    New-Item -ItemType Directory -Path $LlamaDir -Force | Out-Null
    $TempZipDir = Join-Path $env:TEMP "llamacpp-cuda-dl"
    New-Item -ItemType Directory -Path $TempZipDir -Force | Out-Null

    Write-Host "Scanning ggml-org/llama.cpp releases for build >= b12977 with Windows x64 CUDA binaries..." -ForegroundColor Cyan
    $Releases = Invoke-RestMethod -Uri "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=15" -Headers @{ "User-Agent" = "Lunchbox-Win11-Setup" }

    # Releases ship several CUDA builds side by side (e.g. 12.4 AND 13.5), so the asset
    # pick below must use the same CUDA major that selected the release.
    $CudaMajor = 13
    $TargetRelease = $Releases | Where-Object {
        ($_.tag_name -match '^b(\d+)$' -and [int]$Matches[1] -ge 12977) -and
        ($_.assets.name -match '^llama-.*-bin-win-cuda-13\..*-x64\.zip$') -and
        ($_.assets.name -match '^cudart-llama-bin-win-cuda-13\..*-x64\.zip$')
    } | Select-Object -First 1

    if (-not $TargetRelease) {
        Write-Warning "No CUDA 13.x build found; falling back to CUDA 12.x (Blackwell sm_120 needs CUDA 12.8+; 12.4 builds may not use the GPU properly)."
        $CudaMajor = 12
        $TargetRelease = $Releases | Where-Object {
            ($_.tag_name -match '^b(\d+)$' -and [int]$Matches[1] -ge 12977) -and
            ($_.assets.name -match '^llama-.*-bin-win-cuda-12\..*-x64\.zip$') -and
            ($_.assets.name -match '^cudart-llama-bin-win-cuda-12\..*-x64\.zip$')
        } | Select-Object -First 1
    }

    if (-not $TargetRelease) {
        throw "No prebuilt Windows CUDA release >= b12977 found on ggml-org/llama.cpp."
    }

    $BinAsset    = $TargetRelease.assets | Where-Object { $_.name -match "^llama-.*-bin-win-cuda-$CudaMajor\..*-x64\.zip$" } | Sort-Object name -Descending | Select-Object -First 1
    $CudartAsset = $TargetRelease.assets | Where-Object { $_.name -match "^cudart-llama-bin-win-cuda-$CudaMajor\..*-x64\.zip$" } | Sort-Object name -Descending | Select-Object -First 1
    Write-Host "Selected CUDA $CudaMajor assets: $($BinAsset.name) + $($CudartAsset.name)"

    foreach ($Asset in @($CudartAsset, $BinAsset)) {
        $ZipPath = Join-Path $TempZipDir $Asset.name
        Write-Host "Downloading $($Asset.name) from $($TargetRelease.tag_name)..."
        Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $ZipPath

        # GitHub publishes a sha256 digest per release asset; refuse a mismatch
        if ($Asset.PSObject.Properties['digest'] -and "$($Asset.digest)" -like 'sha256:*') {
            $Want = $Asset.digest.Substring(7).ToLower()
            $Got  = (Get-FileHash $ZipPath -Algorithm SHA256).Hash.ToLower()
            if ($Got -ne $Want) { Remove-Item $ZipPath -Force; throw "SHA-256 mismatch for $($Asset.name); download discarded." }
            Write-Host "  SHA-256 verified."
        } else {
            Write-Warning "  No digest published for $($Asset.name); checksum not verified."
        }

        Unblock-File -Path $ZipPath -ErrorAction SilentlyContinue
        Expand-Archive -Path $ZipPath -DestinationPath $LlamaDir -Force
    }

    if (-not (Test-Path $LlamaExe)) {
        $NestedServer = Get-ChildItem -Path $LlamaDir -Filter "llama-server.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($NestedServer) {
            Get-ChildItem -Path $NestedServer.DirectoryName -File | Move-Item -Destination $LlamaDir -Force
        }
    }

    if (-not (Test-Path $LlamaExe)) {
        throw "llama-server.exe missing after extraction! Check Windows Security -> Protection History for a false-positive quarantine on $LlamaDir."
    }
}

& $LlamaExe --version
```

### 5.2 Check the Launcher's Flags Against This `llama-server` Build

The launcher depends on newer flags. Confirm the installed build has all of them **before** writing it. If any are missing, stop here and report them instead of writing a launcher that fails at startup.

```powershell
$LlamaExe = "$env:LOCALAPPDATA\llama.cpp-cuda\llama-server.exe"
$Help = (& $LlamaExe --help 2>&1 | Out-String)

$Flags = @(
    "--fit", "--fit-target", "--no-mmproj", "--cache-ram", "--load-mode", "--lazy-mode",
    "--spec-type", "--spec-draft-n-max", "--moe-cache-mib", "-cmoe", "-ot",
    "--flash-attn", "--chat-template-kwargs", "--jinja", "-hf", "--alias", "--parallel"
)
$Missing = @($Flags | Where-Object { $Help -notmatch ('(^|[\s,])' + [regex]::Escape($_) + '([\s,=]|$)') })
if ($Help -notmatch 'draft-mtp') { $Missing += "--spec-type value 'draft-mtp'" }

if ($Missing.Count) {
    throw "This llama-server build lacks: $($Missing -join ', '). Don't write the launcher; report this to the user."
}
Write-Host "All launcher flags present in this llama-server build." -ForegroundColor Green
```

### 5.3 Create `Start-Qwen4Server.ps1` Launcher (3 Presets)

Create `%USERPROFILE%\.local\bin\Start-Qwen4Server.ps1`. The preset parameter is **`-Preset`** (renamed from `-Profile`, which collides with PowerShell's built-in `$PROFILE` variable). Run it from `pwsh`.

* **`hybrid-moe-cache` (default — `UD-IQ3_XXS`):** attention/shared weights on the GPU, routed experts in DDR5 (`-cmoe`) + a 5 GiB GPU MoE cache, about 13.8 GB of VRAM in total.
* **`vram-fit` (`UD-IQ2_XS`, 13.0 GB weights):** `--fit` packs as many layers as possible into 16 GB.
* **`max-quality-4bit` (`UD-IQ4_XS`, 20.5 GB weights):** `-cmoe --moe-cache-mib 5120 --cache-ram 0` across VRAM + DDR5 (close heavy apps first).

```powershell
$LauncherCode = @'
param(
    [ValidateSet("vram-fit", "hybrid-moe-cache", "max-quality-4bit")]
    [string]$Preset = "hybrid-moe-cache",

    [ValidateSet("thinking", "non-thinking")]
    [string]$Mode = "thinking",

    [ValidateSet("high", "medium", "low")]
    [string]$ReasoningEffort = "high",

    [int]$CtxSize = 65536,
    [int]$Port = 8080,
    [string]$CacheDir = "$env:LOCALAPPDATA\llama.cpp-models",
    [switch]$EnableVision
)

$LlamaServer = "$env:LOCALAPPDATA\llama.cpp-cuda\llama-server.exe"
if (-not (Test-Path $LlamaServer)) {
    Write-Error "llama-server.exe not found at $LlamaServer"
    exit 1
}

New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null
$env:LLAMA_CACHE = $CacheDir
$env:CUDA_VISIBLE_DEVICES = "0"

switch ($Preset) {
    "vram-fit" {
        $Quant = "UD-IQ2_XS"
        $MemArgs = @("--fit", "on", "--fit-target", "2048", "--cache-ram", "2048")
    }
    "hybrid-moe-cache" {
        $Quant = "UD-IQ3_XXS"
        $MemArgs = @("-cmoe", "--moe-cache-mib", "5120", "--fit", "on", "--fit-target", "2048", "--cache-ram", "2048")
    }
    "max-quality-4bit" {
        $Quant = "UD-IQ4_XS"
        $MemArgs = @("-cmoe", "--moe-cache-mib", "5120", "--fit", "on", "--fit-target", "2048", "--cache-ram", "0")
    }
}

# Qwen4-35B-A3B sampling regimes (Thinking vs Non-Thinking)
if ($Mode -eq "thinking") {
    $SampleArgs = @(
        "--temp", "1.0", "--top-p", "0.95", "--top-k", "20",
        "--min-p", "0.0", "--presence-penalty", "0.0",
        "--chat-template-kwargs", "{`"reasoning_effort`":`"$ReasoningEffort`"}"
    )
} else {
    $SampleArgs = @(
        "--temp", "0.7", "--top-p", "0.80", "--top-k", "20",
        "--min-p", "0.0", "--presence-penalty", "1.5",
        "--chat-template-kwargs", '{"enable_thinking":false}'
    )
}

Write-Host "Starting Qwen4-35B-A3B ($Quant | Preset=$Preset | Mode=$Mode | Ctx=$CtxSize | Cache=$CacheDir) on http://127.0.0.1:$Port/v1 ..." -ForegroundColor Cyan

$CommonArgs = @(
    "-hf", "unsloth/Qwen4-35B-A3B-GGUF:$Quant",
    "--alias", "qwen4-35b-a3b",
    "--host", "127.0.0.1",
    "--port", "$Port",
    "-c", "$CtxSize",
    "--parallel", "1",
    "--flash-attn", "on",
    "-ctk", "q8_0", "-ctv", "q8_0",
    "--load-mode", "mmap",
    "--lazy-mode", "on",
    "-ot", "per_layer_token_embd=CPU",
    "--spec-type", "draft-mtp",
    "--spec-draft-n-max", "2",
    "--threads", "8",
    "--threads-batch", "16",
    "--jinja"
)

if (-not $EnableVision) {
    $CommonArgs += "--no-mmproj"
}

& $LlamaServer @CommonArgs @MemArgs @SampleArgs
'@

$LauncherPath = Join-Path $env:USERPROFILE ".local\bin\Start-Qwen4Server.ps1"
[System.IO.File]::WriteAllText($LauncherPath, $LauncherCode, [System.Text.UTF8Encoding]::new($false))
Write-Host "Created Qwen 4 server launcher: $LauncherPath"
```

### 5.4 Install Optional `Qwen Code` CLI (`qwen`) Pre-Wired to `127.0.0.1:8080/v1`

Lunchbox connects straight to `llama.cpp` (`http://127.0.0.1:8080/v1`) as a Local Model. `qwen` is installed as well, for standalone terminal sessions.

```powershell
if (-not (Get-Command qwen -ErrorAction SilentlyContinue)) {
    npm install -g @qwen-code/qwen-code@latest
    $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
}
qwen --version

$QwenDir = Join-Path $env:USERPROFILE ".qwen"
$QwenSettings = Join-Path $QwenDir "settings.json"
if (-not (Test-Path $QwenDir)) { New-Item -ItemType Directory -Path $QwenDir -Force | Out-Null }

if (-not (Test-Path $QwenSettings)) {
    $QwenConfig = [ordered]@{
        env = @{
            LOCAL_LLAMACPP_KEY = "local"
        }
        security = @{
            auth = @{
                selectedType = "openai"
            }
        }
        model = @{
            name = "qwen4-35b-a3b"
        }
        modelProviders = @{
            openai = @(
                @{
                    id = "qwen4-35b-a3b"
                    name = "Qwen4-35B-A3B Local CUDA (llama-server :8080)"
                    envKey = "LOCAL_LLAMACPP_KEY"
                    baseUrl = "http://127.0.0.1:8080/v1"
                    capabilities = @{
                        reasoning = @{
                            profile = "qwen-chat-template"
                        }
                    }
                    generationConfig = @{
                        timeout = 300000
                        contextWindowSize = 65536
                    }
                }
            )
        }
    }
    $JsonText = $QwenConfig | ConvertTo-Json -Depth 8
    [System.IO.File]::WriteAllText($QwenSettings, $JsonText, [System.Text.UTF8Encoding]::new($false))
} else {
    Write-Host "~/.qwen/settings.json already exists; left unchanged."
}
```

> Note: `selectedType = "openai"` here is Qwen Code's name for its **OpenAI-compatible API protocol**, pointed at your local `llama-server`. No OpenAI account or key is involved, so guardrail 1 still holds.

---

## Phase 6: Verify the Lunchbox Desktop App

You installed Lunchbox by hand in Step 0. The agent only checks it's there and **never** downloads or silently runs an installer.

```powershell
$LunchboxCandidates = @(
    "$env:LOCALAPPDATA\Programs\lunchbox\Lunchbox.exe",
    "$env:LOCALAPPDATA\Programs\Lunchbox\Lunchbox.exe",
    "$env:LOCALAPPDATA\lunchbox\Lunchbox.exe",
    "$env:ProgramFiles\Lunchbox\Lunchbox.exe"
)
$InstalledLunchbox = $LunchboxCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1

if ($InstalledLunchbox) {
    Write-Host "Lunchbox installed at: $InstalledLunchbox" -ForegroundColor Green
} else {
    Write-Warning "Lunchbox not found in the usual locations. Install it yourself from https://mylunchbox.dev."
}
```

---

## Phase 7: Write Workspace `AGENTS.md` Crew Rules (Git Bash + Win11 Aware)

Write `AGENTS.md` (or `LUNCHBOX_CREW.md` if `AGENTS.md` already exists in the current repo) as BOM-free UTF-8:

```markdown
# Shared Agent Room Crew Configuration (Windows 11 — Cloud + Local Qwen 4)

This project runs a 4-part agent crew inside **Lunchbox** on Windows 11 (Ryzen 7 9800X3D · RTX 5070 Ti 16GB · 32GB DDR5 — **Zero OpenAI / Codex**):

1. **Lead (`@claude` — Claude Code):**
   - Owns task planning, architecture, structured handoff briefings, critical edits, and final test verification.
   - Note: On Windows with Git for Windows installed, Claude Code's Bash tool runs inside **Git Bash (`bash.exe`)**. Use POSIX syntax in Bash calls, or the PowerShell tool / `pwsh -NoProfile -Command "..."` for Windows-specific cmdlets.

2. **Deep Reasoning & Repo-Scale Refactors (`@agy` — Direct Gemini 4 Neon via Antigravity CLI):**
   - Pin directly to **`gemini-4-neon`** (`-medium` / `-high` / `-xhigh`) for deep cross-file reasoning and web grounding.
   - Do **not** switch `agy` into `Orchestrator (Neon)` mode inside Lunchbox rooms (Lunchbox already orchestrates handoffs).

3. **Live X / Ecosystem Research & Fast Diffs (`@grok` — Grok Build):**
   - Owns real-time X developer search, SDK/library verification, parallel codebase scouting, and rapid second-opinion patches (`XAI_API_KEY` supported alongside browser login).

4. **Local Zero-Cost Failover & Private Coding (`llama.cpp` `qwen4-35b-a3b`):**
   - Runs locally on the RTX 5070 Ti (`http://127.0.0.1:8080/v1`), started with `Start-Qwen4Server.ps1 -Preset <name>`.
   - Connect via Lunchbox's **`llama.cpp` Local Model** slot for automatic quota failover (`qwen` CLI is also configured on `:8080/v1`).
```

---

## Phase 8: Non-Interactive Verification Sweep & Final User Handoff

Run a final check (strictly `--version` flags, plus a read-only check that the model repo and quants exist on Hugging Face):

```powershell
Write-Host "`n=== AUDITED v5 WINDOWS 11 LUNCHBOX + QWEN 4 STATUS ===" -ForegroundColor Cyan
Write-Host ("Claude Code   : " + ($(try { claude --version } catch { "MISSING" })))
Write-Host ("Antigravity   : " + ($(try { & "$env:LOCALAPPDATA\agy\bin\agy.exe" --version } catch { "MISSING" })))
Write-Host ("Grok Build    : " + ($(try { grok --version } catch { "MISSING" })))
Write-Host ("llama.cpp CUDA: " + ($(try { & "$env:LOCALAPPDATA\llama.cpp-cuda\llama-server.exe" --version 2>&1 | Select-Object -First 1 } catch { "MISSING" })))
Write-Host ("Qwen Code CLI : " + ($(try { qwen --version } catch { "MISSING" })))
Write-Host ("Codex (banned): " + $(if (Get-Command codex -ErrorAction SilentlyContinue) { "PRESENT - remove with: npm uninstall -g @openai/codex" } else { "absent" }))
Write-Host ("RTX 5070 Ti   : " + ($(try { nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader } catch { "CHECK DRIVER" })))

try {
    $Model = Invoke-RestMethod -Uri "https://huggingface.co/api/models/unsloth/Qwen4-35B-A3B-GGUF" -Headers @{ "User-Agent" = "Lunchbox-Win11-Setup" }
    foreach ($q in "UD-IQ2_XS", "UD-IQ3_XXS", "UD-IQ4_XS") {
        $hit = @($Model.siblings.rfilename | Where-Object { $_ -match [regex]::Escape($q) }).Count -gt 0
        Write-Host ("HF quant {0,-11}: {1}" -f $q, $(if ($hit) { "available" } else { "NOT FOUND - update the launcher preset" }))
    }
} catch {
    Write-Warning "Hugging Face repo unsloth/Qwen4-35B-A3B-GGUF not reachable or not found; check the model name before starting the server."
}
```

Then present this 4-step checklist to the user, **followed by every step that was skipped or failed and why**:

1. **One-Time NVIDIA Driver Setting Against Shared-Memory Fallback (30 Seconds):**
   * Open **NVIDIA Control Panel** → **Manage 3D Settings** → **Program Settings** → **Add** `%LOCALAPPDATA%\llama.cpp-cuda\llama-server.exe`, and set **CUDA - Sysmem Fallback Policy** to **Prefer No Sysmem Fallback** *(stops Windows silently spilling VRAM to system RAM over PCIe)*.

2. **Complete One-Time Interactive CLI Logins (fresh `pwsh` tab in your project folder):**
   * **Gemini 4 Neon (`agy`):** Run `agy` once to finish first-run setup, use `/model` to pin **`gemini-4-neon`** (`high` or `xhigh`, **not** `Orchestrator (Neon)`), and add your Google AI Studio **`GEMINI_API_KEY`** in Lunchbox **Settings → API Keys → Google**.
   * **Grok Build (`grok`):** Run `grok` once to complete browser sign-in (headless alternative: set `XAI_API_KEY`).

3. **Start Your Local Qwen 4 Server (`http://127.0.0.1:8080/v1`)** from `pwsh` (add `-CacheDir "D:\Models"` to keep models on a faster NVMe drive with ≥ 35 GB free):
   * **Daily driver:** `Start-Qwen4Server.ps1 -Preset hybrid-moe-cache` *(`UD-IQ3_XXS`, ~13.8 GB VRAM)*
   * **Lightest:** `Start-Qwen4Server.ps1 -Preset vram-fit` *(`UD-IQ2_XS`)*
   * **Max quality:** `Start-Qwen4Server.ps1 -Preset max-quality-4bit` *(`UD-IQ4_XS`; close heavy apps first)*

4. **Assemble Your Lunchbox Room** in failover order:
   **1. Claude Code (Lead)** → **2. Antigravity (`agy`, `gemini-4-neon` + Google API key)** → **3. Grok Build (`grok`)** → **4. Local `llama.cpp` (`http://127.0.0.1:8080/v1`, model `qwen4-35b-a3b`)**.

---

## Changes from v4

* **Step 0 (new):** the remote-script installers (Claude Code, Antigravity, Grok) and the Lunchbox app now run by hand. Claude Code's safety checks block an agent from piping remote scripts into `iex`.
* **Directive:** dropped `-ExecutionPolicy Bypass`. Blocks now run through the PowerShell tool or `pwsh -File`. Denied steps are reported, never worked around.
* **Phase 2:** works in Windows PowerShell 5.1 (v4's `ConvertFrom-Json -AsHashtable` needs PowerShell 7). Finds `bash.exe` from wherever Git is installed, and stops instead of overwriting `settings.json` when it can't be parsed.
* **Phases 3, 4 and 6:** verify only.
* **Phase 4:** Grok installer address corrected to `x.ai/cli/unified/install.ps1`, xAI's documented address. The unconfirmed `winget xAI.GrokBuild` fallback is removed.
* **Phase 5.1:** checks each download's SHA-256 against GitHub's published digest.
* **Phase 5.2 (new):** checks every launcher flag against the installed `llama-server --help` before writing the launcher.
* **Launcher:** `-Profile` renamed to `-Preset`, because the old name shadowed PowerShell's `$PROFILE`.
* **Phase 6:** no longer silently installs an `.exe` downloaded from GitHub with `/S`.
* **Phase 8:** also checks that Codex is absent and that the Hugging Face model and quants exist. It reports skipped or failed steps alongside the checklist.
