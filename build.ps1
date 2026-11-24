# Сборка EVoice (Rust) в готовый к распространению комплект и ZIP.
# Требуется: Rust (stable-x86_64-pc-windows-msvc) и VS Build Tools (vcvars64.bat).
# Статический CRT задан в .cargo/config.toml (+crt-static) — Redistributable не нужен.
param(
    [string]$ModelDir = '',
    [switch]$SkipZip
)
$ErrorActionPreference = 'Stop'
$proj = $PSScriptRoot

# 1. Найти vcvars64.bat (vswhere → запасной путь).
$vc = $null
$vswhere = 'C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path $vswhere) {
    $inst = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    if ($inst) { $vc = Join-Path $inst 'VC\Auxiliary\Build\vcvars64.bat' }
}
if (-not $vc -or -not (Test-Path $vc)) {
    $vc = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat'
}
if (-not (Test-Path $vc)) {
    throw "vcvars64.bat не найден. Установите VS Build Tools с компонентом C++ (MSVC)."
}

# 2. Модель: параметр или папка проекта. Без модели — ошибка, а не «Готово».
if (-not $ModelDir) { $ModelDir = Join-Path $proj 'models\gigaam-v3' }
if (-not (Test-Path (Join-Path $ModelDir 'encoder.int8.onnx'))) {
    throw "Модель не найдена: $ModelDir (нет encoder.int8.onnx). Укажите -ModelDir."
}

# 3. Окружение сборки (локальный кеш, архив sherpa-onnx, temp в рабочей папке).
$env:CARGO_HOME = Join-Path $proj '.cargo-home'
$env:SHERPA_ONNX_ARCHIVE_DIR = Join-Path $proj '.sherpa-cache'
$env:TMP = Join-Path $proj '.tmp'
$env:TEMP = Join-Path $proj '.tmp'
New-Item -ItemType Directory -Path $env:TMP -Force | Out-Null

# 4. Сборка.
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
& cmd /c "call `"$vc`" >nul 2>&1 && `"$cargo`" build --release --manifest-path `"$proj\Cargo.toml`""
if ($LASTEXITCODE -ne 0) { throw "Сборка не удалась (exit $LASTEXITCODE)" }

# 5. Чистый каталог комплекта (без обновления по частям).
$dist = Join-Path $proj 'dist'
$stage = Join-Path $dist 'EVoice'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $stage 'models\gigaam-v3') -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $stage 'licenses') -Force | Out-Null

# 6. Файлы комплекта (полный набор).
Copy-Item (Join-Path $proj 'target\release\evoice.exe') $stage -Force
foreach ($f in 'THIRD_PARTY.txt', 'LICENSE', 'README.txt', 'install.bat') {
    $p = Join-Path $proj $f
    if (Test-Path $p) { Copy-Item $p $stage -Force } else { throw "Файл комплекта отсутствует: $f" }
}
foreach ($f in 'sherpa-onnx-Apache-2.0.txt', 'ONNX-Runtime-LICENSE.txt', 'ONNX-Runtime-ThirdPartyNotices.txt') {
    $p = Join-Path $proj "licenses\$f"
    if (Test-Path $p) { Copy-Item $p (Join-Path $stage 'licenses') -Force } else { throw "Лицензия отсутствует: $f" }
}
Copy-Item (Join-Path $ModelDir '*') (Join-Path $stage 'models\gigaam-v3') -Recurse -Force

# 7. ZIP.
if (-not $SkipZip) {
    $zip = Join-Path $dist 'EVoice-portable.zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    tar -a -c -f $zip -C $dist 'EVoice'
    if ($LASTEXITCODE -ne 0) { throw "Не удалось создать ZIP" }
    Write-Host "Архив: $zip ($([math]::Round((Get-Item $zip).Length/1MB,1)) МБ)"
}
Write-Host "Комплект: $stage"
