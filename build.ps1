# Сборка EVoice (Rust) в готовую к распространению папку dist/EVoice.
# Требуется: Rust (rustup, stable-x86_64-pc-windows-msvc) и VS Build Tools 2022
# (vcvars64.bat). Статический CRT уже задан в .cargo/config.toml (+crt-static),
# поэтому отдельный Microsoft VC++ Redistributable не нужен.
param(
    [string]$ModelDir = 'C:\Users\Simple\Documents\deepseek-harness\default-workspace\e-voice\models\gigaam-v3'
)
$ErrorActionPreference = 'Stop'
$proj = $PSScriptRoot
$vsRoot = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools'
$vc = Join-Path $vsRoot 'VC\Auxiliary\Build\vcvars64.bat'

# Окружение сборки:
#  - CARGO_HOME в рабочую папку (локальный кэш крейтов);
#  - SHERPA_ONNX_ARCHIVE_DIR — предварительно скачанный статический MT-архив
#    (обход сетевого скачивания из build.rs);
#  - TMP/TEMP в рабочую папку (лечит ошибку lib.exe LNK1104 при сборке C-крейтов).
$env:CARGO_HOME = Join-Path $proj '.cargo-home'
$env:SHERPA_ONNX_ARCHIVE_DIR = Join-Path $proj '.sherpa-cache'
$env:TMP = Join-Path $proj '.tmp'
$env:TEMP = Join-Path $proj '.tmp'
New-Item -ItemType Directory -Path $env:TMP -Force | Out-Null

$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
& cmd /c "call `"$vc`" >nul 2>&1 && `"$cargo`" build --release --manifest-path `"$proj\Cargo.toml`""
if ($LASTEXITCODE -ne 0) { throw "Сборка не удалась (exit $LASTEXITCODE)" }

$dist = Join-Path $proj 'dist\EVoice'
New-Item -ItemType Directory -Path $dist -Force | Out-Null
Copy-Item (Join-Path $proj 'target\release\evoice.exe') $dist -Force
Copy-Item (Join-Path $proj 'THIRD_PARTY.txt') $dist -Force
Copy-Item (Join-Path $proj 'LICENSE') $dist -Force

if (Test-Path $ModelDir) {
    $dst = Join-Path $dist 'models\gigaam-v3'
    New-Item -ItemType Directory -Path $dst -Force | Out-Null
    Copy-Item (Join-Path $ModelDir '*') $dst -Recurse -Force
    Write-Host "Модель скопирована из: $ModelDir"
} else {
    Write-Warning "Модель не найдена по пути $ModelDir — скопируйте её в dist\EVoice\models\gigaam-v3 вручную."
}

Write-Host "Готово: $dist"
