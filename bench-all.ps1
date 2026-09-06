<#
.SYNOPSIS
  Benchmark every VoiceFlow Whisper model on CPU first, then GPU, saving reports.

.DESCRIPTION
  For each model in -Models runs the bench harness twice:
    CPU: cargo run --example bench -- <model> 0 <Iters> --wav <Wav>
    GPU: cargo run --example bench --features cuda -- <model> 0 <Iters> --wav <Wav>
  Raw output per run goes to bench-reports/<timestamp>/<model>-<cpu|gpu>.txt,
  plus a summary.md comparison table (medians, real-time factors, speedup).

  Models must already be downloaded (Settings -> Models) or that pair is
  marked FAILED and the script continues with the next one.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\bench-all.ps1 -Wav "src-tauri\Recording.wav" -Iters 10
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Wav,
    [int]$Iters = 10,
    [string[]]$Models = @("tiny", "base", "small")
)

$root = $PSScriptRoot
$srcTauri = Join-Path $root "src-tauri"

# -- toolchain env (same as README "GPU support with CUDA" section) --------
$ninjaCmd = Get-Command ninja -ErrorAction SilentlyContinue
if (-not $ninjaCmd) {
    Write-Error "ninja not found in PATH. Install it: winget install Ninja-build.Ninja"
    exit 1
}
$ninjaDir = Split-Path $ninjaCmd.Source
$env:PATH = "C:\Program Files\CMake\bin;C:\Program Files\LLVM\bin;C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.3\bin;$ninjaDir;" + $env:PATH
$env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
$env:CMAKE_GENERATOR = "Ninja"
$env:CUDACXX = "C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.3\bin\nvcc.exe"
$env:NVCC_PREPEND_FLAGS = "-Xcompiler=/Zc:preprocessor"
foreach ($exe in @("cargo", "cmake")) {
    if (-not (Get-Command $exe -ErrorAction SilentlyContinue)) {
        Write-Error "$exe not found in PATH."
        exit 1
    }
}

# -- wav --------------------------------------------------------------------
$wavFull = $Wav
if (-not [System.IO.Path]::IsPathRooted($wavFull)) {
    $wavFull = Join-Path $root $wavFull
}
if (-not (Test-Path $wavFull)) {
    Write-Error "WAV not found: $wavFull (16-bit PCM .wav required)"
    exit 1
}

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$outDir = Join-Path (Join-Path $root "bench-reports") $stamp
New-Item -ItemType Directory -Path $outDir -Force | Out-Null
Write-Host "WAV     : $wavFull"
Write-Host "Iters   : $Iters (plus 1 warmup each)"
Write-Host "Reports : $outDir"
Write-Host "NOTE    : first run of each build flavor recompiles (~1-3 min); small model takes longest."

Push-Location $srcTauri
try {
    foreach ($model in $Models) {
        foreach ($build in @("cpu", "gpu")) {
            $label = "$model-$build"
            $report = Join-Path $outDir "$label.txt"
            Write-Host ""
            Write-Host "=== $label ==="
            $cargoArgs = @("run", "--example", "bench")
            if ($build -eq "gpu") {
                $cargoArgs += @("--features", "cuda")
            }
            $cargoArgs += @("--", $model, "0", "$Iters", "--wav", $wavFull)
            "CMD : cargo $($cargoArgs -join ' ')" | Out-File -FilePath $report -Encoding utf8
            "DATE: $(Get-Date -Format o)" | Out-File -FilePath $report -Append -Encoding utf8
            "" | Out-File -FilePath $report -Append -Encoding utf8
            & cargo @cargoArgs 2>&1 |
                Tee-Object -FilePath $report -Append |
                Select-String -Pattern "^(model|audio|build|warmup|run |min|median|mean|max|rt-factor|---|Error)" |
                ForEach-Object { $_.Line }
            if ($LASTEXITCODE -ne 0) {
                "BENCH FAILED (exit $LASTEXITCODE)" | Out-File -FilePath $report -Append -Encoding utf8
                Write-Warning "$label FAILED - see $report"
            }
            # Strip NUL padding bytes whisper.cpp emits into redirected output
            # so the report stays plain text and the summary regexes match.
            $rawText = Get-Content $report -Raw -Encoding UTF8
            $rawText -replace "`0", "" | Out-File -FilePath $report -Encoding utf8 -NoNewline
        }
    }
}
finally {
    Pop-Location
}

# -- summary table -----------------------------------------------------------
$stats = @{}
foreach ($model in $Models) {
    foreach ($build in @("cpu", "gpu")) {
        $key = "$model-$build"
        $entry = @{ MedianMs = 0.0; Rt = 0.0; Ok = $false }
        $report = Join-Path $outDir "$key.txt"
        if (Test-Path $report) {
            $text = (Get-Content $report -Raw -Encoding UTF8) -replace "`0", ""
            $mOk = $text -match "(?m)^median\s+:\s+([\d.]+)\s+ms"
            $mVal = 0.0
            if ($mOk) {
                $mVal = [double]$Matches[1]
            }
            $rOk = $text -match "(?m)^rt-factor:\s+([\d.]+)x"
            $rVal = 0.0
            if ($rOk) {
                $rVal = [double]$Matches[1]
            }
            if ($mOk -and $rOk) {
                $entry.MedianMs = $mVal
                $entry.Rt = $rVal
                $entry.Ok = $true
            }
        }
        $stats[$key] = $entry
    }
}

$lines = @()
$lines += "# VoiceFlow bench - $stamp"
$lines += ""
$lines += "WAV: $wavFull | Iters: $Iters (+1 warmup) | Metric: median of timed runs"
$lines += ""
$lines += "| Model | CPU median | CPU RT | GPU median | GPU RT | Speedup |"
$lines += "|-------|------------|--------|------------|--------|---------|"
foreach ($model in $Models) {
    $c = $stats["$model-cpu"]
    $g = $stats["$model-gpu"]
    $cMed = "FAILED"; $cRt = "-"; $gMed = "FAILED"; $gRt = "-"; $sp = "-"
    if ($c.Ok) {
        $cMed = "{0:0} ms" -f $c.MedianMs
        $cRt = "{0:0.0}x" -f $c.Rt
    }
    if ($g.Ok) {
        $gMed = "{0:0} ms" -f $g.MedianMs
        $gRt = "{0:0.0}x" -f $g.Rt
    }
    if ($c.Ok -and $g.Ok -and $g.MedianMs -gt 0) {
        $sp = "{0:0.0}x" -f ($c.MedianMs / $g.MedianMs)
    }
    $lines += "| $model | $cMed | $cRt | $gMed | $gRt | $sp |"
}
$summaryPath = Join-Path $outDir "summary.md"
$lines | Out-File -FilePath $summaryPath -Encoding utf8

Write-Host ""
Write-Host "=== SUMMARY ==="
Get-Content $summaryPath | ForEach-Object { Write-Host $_ }
Write-Host ""
Write-Host "Done. Full logs + summary.md in $outDir"
