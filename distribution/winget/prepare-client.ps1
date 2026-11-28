$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This App Installer setup is restricted to disposable GitHub-hosted runners.'
}

if (Get-Command winget.exe -ErrorAction SilentlyContinue) {
    winget.exe --version
    if ($LASTEXITCODE -eq 0) { exit 0 }
}

function Test-RegisteredWinGet {
    $appInstaller = Get-AppxPackage -Name Microsoft.DesktopAppInstaller
    if (-not $appInstaller) { return $false }
    $cli = Join-Path $appInstaller.InstallLocation 'winget.exe'
    if (-not (Test-Path -LiteralPath $cli -PathType Leaf)) { return $false }
    & $cli --version | Out-Host
    if ($LASTEXITCODE -ne 0) { return $false }
    Add-Content -LiteralPath $env:GITHUB_PATH -Value $appInstaller.InstallLocation
    return $true
}

if (Test-RegisteredWinGet) { exit 0 }

$arch = $env:RUNNER_ARCH.ToLowerInvariant()
if ($arch -notin @('x64', 'arm64')) { throw "Unsupported WinGet test runner architecture: $arch" }
$staging = Join-Path $env:RUNNER_TEMP 'evoice-winget-bootstrap'
New-Item -Path $staging -ItemType Directory -Force | Out-Null
$release = 'https://github.com/microsoft/winget-cli/releases/download/v1.29.380'
$artifacts = [ordered]@{
    'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle' = '65dea9c01ce08ee7b763366b27c0e651f97db857c11ca9b9c301826c10092f2e'
    'DesktopAppInstaller_Dependencies.zip' = 'ba875afe9d190f61218985ac0292a99d1db710bf93e13c68944ca9d89f0d82d1'
}
foreach ($file in $artifacts.Keys) {
    $target = Join-Path $staging $file
    curl.exe --fail --location --silent --show-error --retry 2 --max-time 120 "$release/$file" --output $target
    if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $target).Hash -ne $artifacts[$file]) {
        throw "Microsoft package download or SHA-256 check failed: $file"
    }
}

$frameworkRoot = Join-Path $staging 'frameworks'
Expand-Archive -LiteralPath (Join-Path $staging 'DesktopAppInstaller_Dependencies.zip') -DestinationPath $frameworkRoot
$frameworks = @(Get-ChildItem -LiteralPath (Join-Path $frameworkRoot $arch) -Filter '*.appx' -File)
if ($frameworks.Count -ne 3) { throw "Expected three signed App Installer frameworks for $arch." }
$bundle = Join-Path $staging 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle'
Add-AppxPackage -Path $bundle -DependencyPath ($frameworks.FullName) -ForceApplicationShutdown
if (-not (Test-RegisteredWinGet)) { throw 'The registered Microsoft WinGet client could not start.' }
