# Installs the newest ggml-org/llama.cpp Windows x64 CUDA 13.x build (b12977+) into
# %LOCALAPPDATA%\llama.cpp-cuda, verifying each asset's GitHub sha256 digest.
# Same logic as Phase 5.1 of install-lunchbox-crew.md. Rerun to repair a missing install.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$LlamaDir = "$env:LOCALAPPDATA\llama.cpp-cuda"
$LlamaExe = Join-Path $LlamaDir "llama-server.exe"

if (-not (Test-Path $LlamaExe)) {
    New-Item -ItemType Directory -Path $LlamaDir -Force | Out-Null
    $TempZipDir = Join-Path $env:TEMP "llamacpp-cuda-dl"
    New-Item -ItemType Directory -Path $TempZipDir -Force | Out-Null

    Write-Host "Scanning ggml-org/llama.cpp releases for build >= b12977 with Windows x64 CUDA binaries..." -ForegroundColor Cyan
    $Releases = Invoke-RestMethod -Uri "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=15" -Headers @{ "User-Agent" = "Lunchbox-Win11-Setup" }

    $CudaMajor = 13
    $TargetRelease = $Releases | Where-Object {
        ($_.tag_name -match '^b(\d+)$' -and [int]$Matches[1] -ge 12977) -and
        ($_.assets.name -match '^llama-.*-bin-win-cuda-13\..*-x64\.zip$') -and
        ($_.assets.name -match '^cudart-llama-bin-win-cuda-13\..*-x64\.zip$')
    } | Select-Object -First 1

    if (-not $TargetRelease) {
        Write-Warning "No CUDA 13.x build found; falling back to CUDA 12.x (Blackwell sm_120 needs CUDA 12.8+)."
        $CudaMajor = 12
        $TargetRelease = $Releases | Where-Object {
            ($_.tag_name -match '^b(\d+)$' -and [int]$Matches[1] -ge 12977) -and
            ($_.assets.name -match '^llama-.*-bin-win-cuda-12\..*-x64\.zip$') -and
            ($_.assets.name -match '^cudart-llama-bin-win-cuda-12\..*-x64\.zip$')
        } | Select-Object -First 1
    }
    if (-not $TargetRelease) { throw "No prebuilt Windows CUDA release >= b12977 found on ggml-org/llama.cpp." }

    $BinAsset    = $TargetRelease.assets | Where-Object { $_.name -match "^llama-.*-bin-win-cuda-$CudaMajor\..*-x64\.zip$" } | Sort-Object name -Descending | Select-Object -First 1
    $CudartAsset = $TargetRelease.assets | Where-Object { $_.name -match "^cudart-llama-bin-win-cuda-$CudaMajor\..*-x64\.zip$" } | Sort-Object name -Descending | Select-Object -First 1
    Write-Host "Selected CUDA $CudaMajor assets: $($BinAsset.name) + $($CudartAsset.name)"

    foreach ($Asset in @($CudartAsset, $BinAsset)) {
        $ZipPath = Join-Path $TempZipDir $Asset.name
        Write-Host "Downloading $($Asset.name) from $($TargetRelease.tag_name)..."
        Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $ZipPath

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
        if ($NestedServer) { Get-ChildItem -Path $NestedServer.DirectoryName -File | Move-Item -Destination $LlamaDir -Force }
    }
    if (-not (Test-Path $LlamaExe)) {
        throw "llama-server.exe missing after extraction! Check Windows Security -> Protection History for a false-positive quarantine on $LlamaDir."
    }
    Remove-Item $TempZipDir -Recurse -Force -ErrorAction SilentlyContinue
}

& $LlamaExe --version
