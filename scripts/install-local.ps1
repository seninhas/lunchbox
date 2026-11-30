# Sets this checkout up on a local Windows PC in one go: checks the machine, installs what building needs
# (the pinned Rust toolchain, the Visual Studio C++ build tools), writes victory.toml, installs the asset-policy
# git hook and builds target\release\victory.exe. Optionally fetches NVIDIA's DLSS files and, on Windows 10,
# Microsoft's newer Direct3D 12 runtime, through the same scripts Get-NVIDIA-DLSS.cmd and Get-D3D12.cmd run.
#
# Why a script: README's "How to run it" is six manual steps, and the two that fail most often on a fresh PC
# (no MSVC linker, so `cargo build` dies at link time; a game_dir inside the repository, which
# victory_core::ensure_outside_repo refuses) are cheap to check before a ten-minute build rather than after.
# shortcut: tools are installed with winget when it is there; without winget the script says what to install.
#
#   scripts\install-local.ps1 -GameDir 'D:\Games\MyDump'           # check, install, configure, build
#   scripts\install-local.ps1 -GameDir 'D:\Games\MyDump' -Dlss      # ...and fetch NVIDIA's DLSS files
#   scripts\install-local.ps1 -CheckOnly                            # report only; change nothing
param(
    # Your own dump's folder (the one holding game_scarlett_master.exe). Must be outside this repository.
    [string]$GameDir = '',
    # Also fetch NVIDIA's DLSS and frame generation files (about 70 MB) into nvidia-sdk\.
    [switch]$Dlss,
    # Also fetch AMD's FidelityFX DLLs (about 30 MB) for FSR 3 frame generation, into amd-sdk\.
    [switch]$Fsr,
    # Build the diagnostics profile (target\diag\victory.exe) as well as the release one.
    [switch]$Diag,
    # Install nothing and build nothing: print what is present and what is missing.
    [switch]$CheckOnly,
    # Skip the cargo build (for example to build later from an IDE).
    [switch]$SkipBuild,
    # Never ask; take the defaults (install what is missing, no downloads beyond those asked for).
    [switch]$Yes
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

$missing = New-Object System.Collections.Generic.List[string]
function Ok($m)   { Write-Host "  [ok]   $m" -ForegroundColor Green }
function Warn($m) { Write-Host "  [warn] $m" -ForegroundColor Yellow }
function Bad($m)  { Write-Host "  [miss] $m" -ForegroundColor Red; $missing.Add($m) }
function Step($m) { Write-Host ''; Write-Host "== $m" -ForegroundColor Cyan }
function Ask($q) {
    if ($Yes) { return $true }
    $a = Read-Host "$q [Y/n]"
    return ($a -eq '' -or $a -match '^[Yy]')
}
function Have($cmd) { [bool](Get-Command $cmd -ErrorAction SilentlyContinue) }
function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
}

# ---------------------------------------------------------------------------------------------------------
Step 'This PC'
if (-not [Environment]::Is64BitOperatingSystem) { Bad 'a 64-bit Windows (x64)'; } else { Ok '64-bit Windows' }
$build = [Environment]::OSVersion.Version.Build
$win10 = $build -lt 22000
if ($win10) { Warn "Windows 10 (build $build): the D3D12 Agility SDK is needed for shader model 6.6 (-D3D12 step below)" }
else { Ok "Windows 11 (build $build)" }

Add-Type -Namespace VictoryInstall -Name Cpu -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint f);'
# PF_AVX2_INSTRUCTIONS_AVAILABLE = 40
if ([VictoryInstall.Cpu]::IsProcessorFeaturePresent(40)) { Ok 'CPU has AVX2' } else { Bad 'a CPU with AVX2 (the title is compiled for it)' }

$ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
if ($ramGb -ge 31) { Ok "$ramGb GB of RAM" } else { Warn "$ramGb GB of RAM: 32 GB or more is recommended (docs/windows-memory.md)" }

$gpus = @(Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name)
if ($gpus -match 'NVIDIA') { Ok ("GPU: " + (($gpus -match 'NVIDIA') -join ', ')) }
else { Warn ("no NVIDIA GPU found (" + ($gpus -join ', ') + "): DLSS and DLSS frame generation will be unavailable") }

# ---------------------------------------------------------------------------------------------------------
Step 'Build tools'
$winget = Have 'winget'

if (Have 'git') { Ok ((git --version) -join '') } else { Bad 'Git (winget install Git.Git)' }

Refresh-Path
if (-not (Have 'rustup')) {
    if (-not $CheckOnly -and $winget -and (Ask 'Rust (rustup) is not installed. Install it with winget?')) {
        winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
        Refresh-Path
    }
}
if (Have 'rustup') { Ok ((rustup --version 2>$null) -join '') } else { Bad 'rustup (https://rustup.rs, or: winget install Rustlang.Rustup)' }

# The MSVC linker and Windows SDK: "Desktop development with C++" in the Visual Studio Build Tools.
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
function Find-Msvc {
    if (-not (Test-Path $vswhere)) { return $null }
    & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
}
$msvc = Find-Msvc
if (-not $msvc -and -not $CheckOnly -and $winget -and (Ask 'The Visual Studio C++ build tools are not installed (several GB). Install them with winget?')) {
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-source-agreements --accept-package-agreements `
        --override '--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    $msvc = Find-Msvc
}
if ($msvc) { Ok "MSVC build tools: $msvc" } else { Bad 'Visual Studio Build Tools with "Desktop development with C++"' }

if ((Have 'rustup') -and -not $CheckOnly) {
    # Reads rust-toolchain.toml: the pinned channel, the MSVC target, rustfmt and clippy.
    rustup toolchain install
    if ($LASTEXITCODE -ne 0) { Bad 'the pinned Rust toolchain (rustup toolchain install failed)' }
}
if (Have 'cargo') { Ok ((cargo --version 2>$null) -join '') } elseif (-not $CheckOnly) { Bad 'cargo' }

# ---------------------------------------------------------------------------------------------------------
Step 'Configuration'
$toml = Join-Path $repo 'victory.toml'
function Test-OutsideRepo($p) {
    $full = [IO.Path]::GetFullPath($p).TrimEnd('\') + '\'
    return -not $full.StartsWith($repo.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)
}
if ($GameDir) {
    if (-not (Test-OutsideRepo $GameDir)) { Bad "game_dir outside this repository (got $GameDir; Rule #1, docs/asset-policy.md)"; $GameDir = '' }
    elseif (-not (Test-Path (Join-Path $GameDir 'game_scarlett_master.exe'))) { Warn "no game_scarlett_master.exe in $GameDir (set the right folder in victory.toml later)" }
    else { Ok "game dump: $GameDir" }
}
if (Test-Path $toml) {
    Ok 'victory.toml exists (left as it is)'
} elseif (-not $CheckOnly) {
    $text = Get-Content (Join-Path $repo 'victory.example.toml') -Raw
    if ($GameDir) { $text = $text -replace "(?m)^game_dir = '.*'$", ("game_dir = '" + $GameDir.Replace("'", "''") + "'") }
    [IO.File]::WriteAllText($toml, $text)
    if ($GameDir) { Ok 'victory.toml written with your game_dir' } else { Warn 'victory.toml written from the example: set game_dir in it' }
} else { Warn 'no victory.toml yet' }

if ((Have 'git') -and -not $CheckOnly) {
    git config core.hooksPath .githooks   # what `cargo xtask install-hooks` does, without building xtask first
    Ok 'asset-policy pre-commit hook installed (.githooks)'
}

# ---------------------------------------------------------------------------------------------------------
if ($CheckOnly) {
    Step 'Summary'
    if ($missing.Count) { $missing | ForEach-Object { Write-Host "  missing: $_" -ForegroundColor Red }; exit 1 }
    Write-Host '  Everything needed to build is present.' -ForegroundColor Green; exit 0
}
if ($missing.Count) {
    Step 'Stopped'
    $missing | ForEach-Object { Write-Host "  missing: $_" -ForegroundColor Red }
    Write-Host '  Install the above, open a new terminal and run this script again.'
    exit 1
}

if (-not $SkipBuild) {
    Step 'Building victory.exe (the first build takes several minutes)'
    cargo build --release --locked -p victory
    if ($LASTEXITCODE -ne 0) { Write-Host '  cargo build failed: see the errors above.' -ForegroundColor Red; exit 1 }
    Ok 'target\release\victory.exe'
    if ($Diag) {
        cargo build --locked --profile diag -p victory --features diagnostics
        if ($LASTEXITCODE -ne 0) { Write-Host '  diagnostics build failed.' -ForegroundColor Red; exit 1 }
        Ok 'target\diag\victory.exe'
    }
}

# ---------------------------------------------------------------------------------------------------------
Step 'Vendor runtime files (not part of this repository; fetched from their makers)'
if ($Dlss -or (-not $Yes -and (Ask "Fetch NVIDIA's DLSS and frame generation files now (about 70 MB, NVIDIA's GitHub)?"))) {
    & (Join-Path $PSScriptRoot 'get-nvidia-sdks.ps1')
} else { Warn 'NVIDIA files skipped: Get-NVIDIA-DLSS.cmd fetches them later' }

if ($Fsr) { & (Join-Path $PSScriptRoot 'get-amd-fsr.ps1') }

if ($win10 -and -not (Test-Path (Join-Path $repo 'target\release\D3D12\D3D12Core.dll'))) {
    if (Ask "Windows 10: fetch Microsoft's D3D12 Agility SDK runtime now (about 22 MB, nuget.org)?") {
        & (Join-Path $PSScriptRoot 'get-d3d12.ps1')
    } else { Warn 'D3D12 runtime skipped: Get-D3D12.cmd fetches it later (without it the game closes within seconds)' }
}

Step 'Done'
Write-Host '  Start the game with:'
if ($GameDir) { Write-Host "    scripts\play-foxhound.ps1 -Exe '$(Join-Path $GameDir 'game_scarlett_master.exe')'" }
else { Write-Host "    scripts\play-foxhound.ps1 -Exe '<your dump>\game_scarlett_master.exe'" }
Write-Host '  or: target\release\victory.exe play   (see README.md, "How to run it")'
