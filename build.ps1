#requires -Version 7.0
# Windows / pwsh. Relative paths are project-relative, including when invoked from elsewhere.
# With no -OutputDir a CLEAN CI checkout produces dist/EVoice and dist/EVoice-portable.zip.
# For local builds always use a fresh directory, e.g. -OutputDir .tmp/candidate-01.
# Use -VersionedZip for a downloadable Windows x64 archive labeled from the built EXE.
param([string]$ModelDir, [switch]$SkipZip, [string]$OutputDir, [switch]$VersionedZip)

function Get-LocalPath([string]$Root, [string]$Path) {
    $full = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($Path, $Root))
    # Do not accept Win32 aliases (ADS, device namespaces/names, short names, trailing dots/spaces).
    if ($full -notmatch '^[a-zA-Z]:[\\/]' -or $full.Substring(3) -match '[:*?"<>|]|~\d|[. ](?:[\\/]|$)|(?:^|[\\/])(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|[\\/]|$)') {
        throw "Not an unambiguous local path: $full"
    }
    for ($p = $full; $p; $p = [IO.Path]::GetDirectoryName($p)) {
        $item = Get-Item -LiteralPath $p -Force -ErrorAction Ignore
        if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Reparse point: $p" }
    }
    return $full
}

function Test-InDirectory([string]$Path, [string]$Directory) {
    $Path -eq $Directory -or $Path.StartsWith(($Directory.TrimEnd('\') + '\'), [StringComparison]::OrdinalIgnoreCase)
}

function Get-PackageInputs([string]$Project, [string]$Model) {
    # ModelDir supplies ONLY weights/tokens. Its manifest and legal notices are not trusted.
    $manifestPath = Join-Path $Project 'models/gigaam-v3/manifest.json'
    $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding utf8 | ConvertFrom-Json
    $modelNames = @('encoder.int8.onnx', 'decoder.onnx', 'joiner.onnx', 'tokens.txt')
    if (@($manifest.files).Count -ne 4) { throw 'Trusted manifest must name exactly four model files' }
    $inputs = [ordered]@{}
    foreach ($name in $modelNames) {
        $matchesByName = @($manifest.files | Where-Object { $_.name -ceq $name })
        if ($matchesByName.Count -ne 1) { throw "Trusted manifest lacks unique entry: $name" }
        $entry = $matchesByName[0]
        if ($entry.sha256 -notmatch '^[0-9a-fA-F]{64}$' -or "$($entry.bytes)" -notmatch '^[1-9][0-9]*$') { throw "Invalid manifest entry: $name" }
        $src = Get-LocalPath $Model $name
        if ((Get-Item -LiteralPath $src -ErrorAction Stop).Length -ne [long]$entry.bytes -or
            (Get-FileHash -LiteralPath $src -Algorithm SHA256).Hash -ne $entry.sha256) { throw "Model size/hash mismatch: $name" }
        $inputs["models/gigaam-v3/$name"] = @{ Path = $src; Hash = $entry.sha256; Bytes = [long]$entry.bytes }
    }
    foreach ($name in 'LICENSE','README.txt','install.bat','THIRD_PARTY.txt','licenses/sherpa-onnx-Apache-2.0.txt',
            'licenses/ONNX-Runtime-LICENSE.txt','licenses/ONNX-Runtime-ThirdPartyNotices.txt','models/gigaam-v3/LICENSE','models/gigaam-v3/manifest.json') {
        $src = Get-LocalPath $Project $name
        $item = Get-Item -LiteralPath $src -ErrorAction Stop
        if ($item.PSIsContainer -or $item.Length -eq 0) { throw "Empty or invalid package input: $src" }
        $inputs[$name] = @{ Path = $src; Hash = (Get-FileHash -LiteralPath $src -Algorithm SHA256).Hash; Bytes = $item.Length }
    }
    return $inputs
}

function Assert-Imports([int]$Code, [string[]]$Lines) {
    if ($Code -ne 0) { throw "dumpbin failed (exit $Code)" }
    # Do not accept empty/unrecognizable successful output as evidence of a static CRT.
    $dlls = @($Lines | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '^[\w.-]+\.dll$' })
    if ($dlls -notcontains 'kernel32.dll') { throw 'dumpbin did not list the expected Windows imports' }
    if ($dlls -match '^(?:vcruntime|msvcp|msvcr|api-ms-win-crt-|ucrtbase|concrt|vcomp)') { throw "Dynamic CRT import found: $dlls" }
    if ($dlls -match '(?:onnxruntime|sherpa[-_]onnx)') { throw "External recognition runtime DLL found: $dlls" }
}

function Assert-SherpaArchive([string]$Project, [string]$ArchivePath) {
    # Local reproducibility pin; it does not attest upstream identity or license provenance.
    $pin = [IO.File]::ReadAllText((Join-Path $Project 'tests/packaging/sherpa-2.0.3-win-x64.sha256')).Trim()
    if ($pin -notmatch '^[0-9A-Fa-f]{64}$' -or (Get-FileHash -LiteralPath $ArchivePath -Algorithm SHA256 -ErrorAction Stop).Hash -ne $pin) {
        throw 'sherpa-onnx archive SHA-256 differs from repository pin; do not build from this cache'
    }
}

function Build-CheckedBinary([string]$Project) {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vc = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
    if (Test-Path -LiteralPath $vswhere) {
        $inst = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($inst) { $vc = Join-Path $inst 'VC/Auxiliary/Build/vcvars64.bat' }
    }
    if (-not (Test-Path -LiteralPath $vc -PathType Leaf)) { throw 'Install Visual Studio Build Tools (MSVC C++ / vcvars64.bat)' }
    $saved = @{}
    foreach ($key in 'CARGO_HOME','CARGO_ENCODED_RUSTFLAGS','SHERPA_ONNX_ARCHIVE_DIR','SHERPA_ONNX_LIB_DIR','TMP','TEMP','EV_VCVARS','EV_CARGO','EV_EXE') { $saved[$key] = [Environment]::GetEnvironmentVariable($key) }
    Push-Location -LiteralPath $Project
    try {
        $env:CARGO_HOME = Join-Path $Project '.cargo-home'
        # Pin the portable build flags. Cargo gives this variable precedence over RUSTFLAGS and config.
        $env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=+crt-static'
        $env:SHERPA_ONNX_ARCHIVE_DIR = Join-Path $Project '.sherpa-cache'
        $env:SHERPA_ONNX_LIB_DIR = $null # Use the pinned static archive instead of caller-supplied libraries.
        $env:TEMP = $env:TMP = Join-Path $Project '.tmp'
        [void][IO.Directory]::CreateDirectory($env:TMP)
        $archiveName = 'sherpa-onnx-v2.0.3-win-x64-static-MT-Release-lib.tar.bz2'
        $archive = Join-Path $env:SHERPA_ONNX_ARCHIVE_DIR $archiveName
        if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
            [void][IO.Directory]::CreateDirectory($env:SHERPA_ONNX_ARCHIVE_DIR)
            $part = "$archive.$([guid]::NewGuid().ToString('N')).part"
            try {
                & curl.exe --ssl-no-revoke -fL --retry 3 -o $part "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/$archiveName"
                if ($LASTEXITCODE -ne 0) { throw 'Could not download the sherpa-onnx archive' }
                Assert-SherpaArchive $Project $part
                [IO.File]::Move($part, $archive)
            } finally { [IO.File]::Delete($part) }
        } else {
            Assert-SherpaArchive $Project $archive
        }
        $env:EV_VCVARS = $vc
        $env:EV_CARGO = (Get-Command cargo.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
        # Package the executable reported by this Cargo build.
        $artifact = @(& cmd.exe /d /c 'call "%EV_VCVARS%" >nul && "%EV_CARGO%" build --bin evoice --release --offline --locked --target x86_64-pc-windows-msvc --target-dir target --message-format=json-render-diagnostics' | ForEach-Object {
            $msg = ConvertFrom-Json -InputObject $_
            if ($msg.reason -eq 'compiler-artifact' -and $msg.target.name -ceq 'evoice' -and $msg.target.kind -contains 'bin' -and $msg.executable) { $msg.executable }
        })
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
        if ($artifact.Count -ne 1) { throw 'Cargo did not report exactly one evoice executable' }
        $env:EV_EXE = Get-LocalPath $Project $artifact[0]
        if (-not (Test-InDirectory $env:EV_EXE (Join-Path $Project 'target')) -or [IO.Path]::GetFileName($env:EV_EXE) -ine 'evoice.exe') { throw 'Unexpected Cargo executable location' }
        # /imports includes both ordinary and delay-loaded dependencies.
        $imports = & cmd.exe /d /c 'call "%EV_VCVARS%" >nul && dumpbin /imports "%EV_EXE%"' 2>&1
        Assert-Imports $LASTEXITCODE $imports
        return $env:EV_EXE
    } finally {
        Pop-Location
        foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) }
    }
}

function Assert-PortableZip([string]$ZipPath, $Inputs) {
    $expected = [Collections.Generic.Dictionary[string,object]]::new([StringComparer]::Ordinal)
    foreach ($name in $Inputs.Keys) { $expected.Add("EVoice/$name", $Inputs[$name]) }
    $zip = [IO.Compression.ZipFile]::OpenRead($ZipPath)
    try {
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName
            if (-not $expected.ContainsKey($name)) { throw "Unexpected or duplicate ZIP entry: $name" }
            $file = $expected[$name]
            if ($entry.Length -ne $file.Bytes) { throw "Wrong ZIP entry length: $name" }
            $stream = $entry.Open()
            try { $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash } finally { $stream.Dispose() }
            if ($hash -ne $file.Hash) { throw "Wrong ZIP entry SHA-256: $name" }
            [void]$expected.Remove($name)
        }
        if ($expected.Count) { throw "Missing ZIP entries: $($expected.Keys -join ', ')" }
    } finally { $zip.Dispose() }
}

function Write-PortableZip([string]$ZipPath, [string]$Stage, $Inputs) {
    $zip = [IO.Compression.ZipFile]::Open($ZipPath, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in $Inputs.Keys) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $Stage $name), "EVoice/$name")
        }
    } finally { $zip.Dispose() }
}

function Invoke-PortableBuild([string]$Project, [string]$ModelDir, [string]$OutputDir, [switch]$SkipZip, [switch]$VersionedZip) {
    $ErrorActionPreference = 'Stop'
    $model = if ($ModelDir) { Get-LocalPath $Project $ModelDir } else { Get-LocalPath $Project 'models/gigaam-v3' }
    $dist = [IO.Path]::Combine($Project, 'dist')
    $out = if ($OutputDir) { Get-LocalPath $Project $OutputDir } else { Get-LocalPath $Project 'dist' }
    if ((Test-InDirectory $out $model) -or (Test-InDirectory $model $out) -or (Test-InDirectory $model $dist) -or
        (Test-InDirectory $Project $out) -or ($OutputDir -and (Test-InDirectory $out $dist))) { throw 'Output, project, dist or model paths overlap' }
    $parent = [IO.Path]::GetDirectoryName($out)
    # Inside this checkout allow only a new top-level directory or a candidate beneath .tmp;
    # never publish among sources, Cargo caches, model files or existing dist contents.
    if ((Test-InDirectory $out $Project) -and $parent -ne $Project -and -not (Test-InDirectory $parent (Join-Path $Project '.tmp'))) { throw 'Output inside a protected project directory' }
    if (-not (Test-Path -LiteralPath $parent -PathType Container)) { throw "OutputDir parent must already exist: $parent" }
    if (Test-Path -LiteralPath $out) { throw "OutputDir already exists; choose a NEW candidate (nothing was replaced): $out" }
    foreach ($reserved in '.tmp','.git','.cargo','target','.sherpa-cache','.cargo-home','models','licenses','src','tests','assets','.github') {
        if ($out -eq (Join-Path $Project $reserved)) { throw "Reserved OutputDir: $out" }
    }

    $inputs = Get-PackageInputs $Project $model
    $exe = Build-CheckedBinary $Project
    $bin = Get-Item -LiteralPath $exe -ErrorAction Stop
    if ($bin.PSIsContainer -or -not $bin.Length) { throw 'Missing or empty built executable' }
    $zipName = 'EVoice-portable.zip'
    if ($VersionedZip -and -not $SkipZip) {
        $version = $bin.VersionInfo.ProductVersion
        if ($version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$' -or
            $bin.VersionInfo.FileVersion -cne $version) { throw 'The EXE must report a consistent version' }
        $zipName = "EVoice-$version-Windows-x64-portable.zip"
    }
    $inputs['evoice.exe'] = @{ Path = $bin.FullName; Hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash; Bytes = $bin.Length }

    # Stage in a unique sibling. Final publication is ONE no-overwrite same-parent rename;
    # no existing ZIP/directory is removed, even on -SkipZip, failure or a concurrent build.
    $scratch = Join-Path $parent ('.evoice-stage-' + [guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $scratch -ErrorAction Stop
    try {
        $stage = Join-Path $scratch 'EVoice'
        foreach ($name in $inputs.Keys) {
            $dest = Join-Path $stage $name
            [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
            [IO.File]::Copy($inputs[$name].Path, $dest, $false)
            if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $inputs[$name].Hash) { throw "Staged file changed: $name" }
        }
        if (-not $SkipZip) {
            $zipPath = Join-Path $scratch $zipName
            Write-PortableZip $zipPath $stage $inputs
            Assert-PortableZip $zipPath $inputs
        }
        [IO.Directory]::Move($scratch, $out)
    } finally {
        if (Test-Path -LiteralPath $scratch) { Remove-Item -LiteralPath $scratch -Recurse -Force }
    }
    Write-Host "Portable package: $out"
}

# Dot-sourcing only loads the functions, for isolated file-only regression tests.
if ($MyInvocation.InvocationName -ne '.') {
    Invoke-PortableBuild -Project $PSScriptRoot -ModelDir $ModelDir -OutputDir $OutputDir -SkipZip:$SkipZip -VersionedZip:$VersionedZip
}
