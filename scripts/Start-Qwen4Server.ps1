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
    [switch]$EnableVision,

    # Load a GGUF you downloaded yourself instead of fetching from Hugging Face.
    # For split models pass the -00001-of-0000N file; the other parts must sit in the same folder.
    [string]$ModelPath,

    # Open the server in its own PowerShell window, so it keeps running when the
    # terminal (or app) that launched it is closed.
    [switch]$Detached
)

if ($Detached) {
    $Forward = @("-NoProfile", "-File", "`"$PSCommandPath`"")
    foreach ($kv in $PSBoundParameters.GetEnumerator()) {
        if ($kv.Key -eq "Detached") { continue }
        if ($kv.Value -is [System.Management.Automation.SwitchParameter]) {
            if ($kv.Value) { $Forward += "-$($kv.Key)" }
        } else {
            $Forward += @("-$($kv.Key)", "`"$($kv.Value)`"")
        }
    }
    $Shell = (Get-Process -Id $PID).Path
    $Proc = Start-Process $Shell -ArgumentList $Forward -PassThru
    Write-Host "Started Qwen4 server in a separate window (PID $($Proc.Id)). Close that window or press Ctrl+C in it to stop."
    exit 0
}

# Physical threads: SMT is off on this machine, so batch threads = logical CPUs.
$CpuThreads = [Environment]::ProcessorCount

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
        $MemArgs = @("--fit", "on", "--fit-target", "2048", "--cache-ram", "2048", "--load-mode", "mmap", "--lazy-mode", "on")
    }
    "hybrid-moe-cache" {
        # Benchmarked 2026-12-05 on RTX 5070 Ti 16GB + 9800X3D (8 threads), UD-IQ3_XXS, 64k ctx:
        #   old (-cmoe, 5 GiB MoE cache, mmap):           ~900 tok/s prompt,  ~88 tok/s gen, 16.5 GB RAM
        #   this (30 CPU expert layers, 3 GiB cache,
        #         ubatch 2048, no mmap):                  ~3000 tok/s prompt, ~114 tok/s gen, 12.3 GB RAM, ~15 GB VRAM
        # The rest of each MoE layer and the first 10 layers' experts live on the GPU.
        $Quant = "UD-IQ3_XXS"
        $MemArgs = @("-ncmoe", "30", "--moe-cache-mib", "3072", "-ub", "2048", "--fit", "off", "-ngl", "all",
                     "--cache-ram", "2048", "--load-mode", "none")
    }
    "max-quality-4bit" {
        # Not re-benchmarked: still the original all-experts-on-CPU layout.
        $Quant = "UD-IQ4_XS"
        $MemArgs = @("-cmoe", "--moe-cache-mib", "5120", "--fit", "on", "--fit-target", "2048", "--cache-ram", "0", "--load-mode", "mmap", "--lazy-mode", "on")
    }
}

# Use a local copy of this preset's quant if one was downloaded manually
if (-not $ModelPath) {
    $Found = Get-ChildItem -Path $CacheDir, "$HOME\Downloads" -Recurse -File -Filter "*$Quant-00001-of-*.gguf" -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($Found) { $ModelPath = $Found.FullName; Write-Host "Using local model file $ModelPath" }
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

if ($ModelPath) {
    if (-not (Test-Path -LiteralPath $ModelPath -PathType Leaf) -or $ModelPath -notmatch '\.gguf$') {
        Write-Error "ModelPath must be an existing .gguf file: $ModelPath"
        exit 1
    }
    $ModelPath = (Resolve-Path -LiteralPath $ModelPath).Path
    $ModelFile = Split-Path $ModelPath -Leaf
    if ($ModelFile -match '-(\d{5})-of-(\d{5})\.gguf$') {
        if ($Matches[1] -ne '00001') {
            Write-Error "Pass the first part (-00001-of-$($Matches[2])) of a split model, not $ModelFile"
            exit 1
        }
        $Total = [int]$Matches[2]
        $Prefix = $ModelFile -replace '-\d{5}-of-\d{5}\.gguf$', ''
        $Dir = Split-Path $ModelPath -Parent
        $Missing = 1..$Total | ForEach-Object { "{0}-{1:D5}-of-{2:D5}.gguf" -f $Prefix, $_, $Total } |
            Where-Object { -not (Test-Path -LiteralPath (Join-Path $Dir $_)) }
        if ($Missing) {
            Write-Error "Missing split part(s) next to ${ModelFile}: $($Missing -join ', ')"
            exit 1
        }
    }
    if ($ModelFile -notmatch [regex]::Escape($Quant)) {
        Write-Warning "$ModelFile does not look like $Quant; preset '$Preset' memory settings are tuned for $Quant."
    }
    $ModelArgs = @("-m", $ModelPath)
    $Source = $ModelFile
} else {
    $ModelArgs = @("-hf", "unsloth/Qwen4-35B-A3B-GGUF:$Quant")
    $Source = "$Quant | Cache=$CacheDir"
}

Write-Host "Starting Qwen4-35B-A3B ($Source | Preset=$Preset | Mode=$Mode | Ctx=$CtxSize) on http://127.0.0.1:$Port/v1 ..." -ForegroundColor Cyan

$CommonArgs = $ModelArgs + @(
    "--alias", "qwen4-35b-a3b",
    "--host", "127.0.0.1",
    "--port", "$Port",
    "-c", "$CtxSize",
    "--parallel", "1",
    "--flash-attn", "on",
    "-ctk", "q8_0", "-ctv", "q8_0",
    "-ot", "per_layer_token_embd=CPU",
    "--spec-type", "draft-mtp",
    "--spec-draft-n-max", "2",
    "--threads", "$CpuThreads",
    "--threads-batch", "$CpuThreads",
    "--jinja"
)

if (-not $EnableVision) {
    $CommonArgs += "--no-mmproj"
} elseif ($ModelPath) {
    # -hf fetches the vision projector automatically; with a local model look for one beside it
    $Mmproj = Get-ChildItem -LiteralPath (Split-Path $ModelPath -Parent) -Filter "mmproj*.gguf" -File | Select-Object -First 1
    if ($Mmproj) {
        $CommonArgs += @("--mmproj", $Mmproj.FullName)
    } else {
        Write-Warning "-EnableVision: no mmproj*.gguf next to the model; starting without vision."
        $CommonArgs += "--no-mmproj"
    }
}

& $LlamaServer @CommonArgs @MemArgs @SampleArgs