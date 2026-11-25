# Сборка EVoice (Rust) в готовый к распространению комплект и ZIP.
# Требуется: Rust (stable-x86_64-pc-windows-msvc) и VS Build Tools (vcvars64.bat).
# Статический CRT задан в .cargo/config.toml (+crt-static) — Redistributable не нужен.
# Вызов из ЛЮБОГО каталога безопасен: скрипт сам переходит в каталог проекта.
param(
    [string]$ModelDir = '',
    [switch]$SkipZip
)
$ErrorActionPreference = 'Stop'
$proj = $PSScriptRoot
Set-Location $proj   # cargo читает .cargo/config.toml относительно рабочего каталога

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

# 2. Модель: параметр или папка проекта.
if (-not $ModelDir) { $ModelDir = Join-Path $proj 'models\gigaam-v3' }

# 2.1 Проверка модели по ДОВЕРЕННОМУ манифесту (размеры и SHA-256).
$manifestPath = Join-Path $ModelDir 'manifest.json'
if (-not (Test-Path $manifestPath)) {
    throw "В каталоге модели нет manifest.json: $ModelDir"
}
$manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
foreach ($entry in $manifest.files) {
    $file = Join-Path $ModelDir $entry.name
    if (-not (Test-Path $file)) { throw "Отсутствует файл модели: $($entry.name)" }
    if ((Get-Item $file).Length -ne $entry.bytes) {
        throw "Размер $($entry.name) не совпадает с манифестом."
    }
    $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -ne $entry.sha256) {
        throw "SHA-256 файла $($entry.name) не совпадает с манифестом."
    }
}

# 2.2 Защита: модель не должна лежать внутри dist (иначе очистка удалит собственный вход).
$dist = Join-Path $proj 'dist'
if (Test-Path $dist) {
    $modelResolved = (Resolve-Path $ModelDir).Path.TrimEnd('\') + '\'
    $distResolved = (Resolve-Path $dist).Path.TrimEnd('\') + '\'
    if ($modelResolved.StartsWith($distResolved, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Каталог модели находится внутри dist — скрипт удалил бы собственный вход. Укажите другой -ModelDir."
    }
}

# 3. Окружение сборки (локальный кеш, архив sherpa-onnx, temp в рабочей папке).
$env:CARGO_HOME = Join-Path $proj '.cargo-home'
$env:SHERPA_ONNX_ARCHIVE_DIR = Join-Path $proj '.sherpa-cache'
$env:TMP = Join-Path $proj '.tmp'
$env:TEMP = Join-Path $proj '.tmp'
New-Item -ItemType Directory -Path $env:TMP -Force | Out-Null

# 3.1 Архив sherpa-onnx: скачиваем, если отсутствует (нужен сети только в первый раз).
$sherpaArchive = Join-Path $proj '.sherpa-cache\sherpa-onnx-v2.0.3-win-x64-static-MT-Release-lib.tar.bz2'
if (-not (Test-Path $sherpaArchive)) {
    New-Item -ItemType Directory -Path (Split-Path $sherpaArchive) -Force | Out-Null
    Write-Host 'Скачиваю архив sherpa-onnx (только первый раз)…'
    curl.exe --ssl-no-revoke -fL --retry 3 -o $sherpaArchive 'https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-win-x64-static-MT-Release-lib.tar.bz2'
    if ($LASTEXITCODE -ne 0) { throw 'Не удалось скачать архив sherpa-onnx.' }
}

# 4. Сборка.
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
& cmd /c "call `"$vc`" >nul 2>&1 && `"$cargo`" build --release --offline --locked"
if ($LASTEXITCODE -ne 0) { throw "Сборка не удалась (exit $LASTEXITCODE)" }

# 4.1 Проверка импортов EXE: не должно быть CRT DLL (иначе потеряна автономность).
$exe = Join-Path $proj 'target\release\evoice.exe'
$imports = cmd /c "call `"$vc`" >nul 2>&1 && dumpbin /dependents `"$exe`"" 2>&1
if ($imports -match 'VCRUNTIME|MSVCP|api-ms-win-crt') {
    throw 'EXE импортирует CRT DLL — статическая сборка нарушена. Проверьте .cargo/config.toml (+crt-static).'
}

# 5. Чистый каталог комплекта.
$stage = Join-Path $dist 'EVoice'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $stage 'models\gigaam-v3') -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $stage 'licenses') -Force | Out-Null

# 6. Файлы комплекта — ЯВНЫЙ список (никакого рекурсивного копирования).
Copy-Item $exe $stage -Force
foreach ($f in 'THIRD_PARTY.txt', 'LICENSE', 'README.txt', 'install.bat') {
    $p = Join-Path $proj $f
    if (Test-Path $p) { Copy-Item $p $stage -Force } else { throw "Файл комплекта отсутствует: $f" }
}
foreach ($f in 'sherpa-onnx-Apache-2.0.txt', 'ONNX-Runtime-LICENSE.txt', 'ONNX-Runtime-ThirdPartyNotices.txt') {
    $p = Join-Path $proj "licenses\$f"
    if (Test-Path $p) { Copy-Item $p (Join-Path $stage 'licenses') -Force } else { throw "Лицензия отсутствует: $f" }
}
foreach ($entry in $manifest.files) {
    Copy-Item (Join-Path $ModelDir $entry.name) (Join-Path $stage 'models\gigaam-v3') -Force
}
Copy-Item $manifestPath (Join-Path $stage 'models\gigaam-v3') -Force
$modelLicense = Join-Path $ModelDir 'LICENSE'
if (Test-Path $modelLicense) { Copy-Item $modelLicense (Join-Path $stage 'models\gigaam-v3') -Force }

# 7. ZIP: сначала во временное имя, проверка содержимого, только потом замена предыдущего.
if (-not $SkipZip) {
    $zipNew = Join-Path $dist 'EVoice-portable.new.zip'
    $zipFinal = Join-Path $dist 'EVoice-portable.zip'
    if (Test-Path $zipNew) { Remove-Item $zipNew -Force }
    tar -a -c -f $zipNew -C $dist 'EVoice'
    if ($LASTEXITCODE -ne 0) { throw 'tar не удался — предыдущий архив сохранён.' }
    $listing = tar -tf $zipNew
    $hasExe = ($listing -match 'evoice\.exe').Count -gt 0
    $hasEncoder = ($listing -match 'encoder\.int8\.onnx').Count -gt 0
    if (-not $hasExe -or -not $hasEncoder) {
        Remove-Item $zipNew -Force
        throw 'Новый архив неполон — предыдущий архив сохранён.'
    }
    Move-Item $zipNew $zipFinal -Force
    Write-Host "Архив: $zipFinal ($([math]::Round((Get-Item $zipFinal).Length/1MB,1)) МБ)"
}
Write-Host "Комплект: $stage"
