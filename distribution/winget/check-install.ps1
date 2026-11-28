$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Run the installation check on a disposable GitHub-hosted runner.'
}

$exe = Join-Path $env:LOCALAPPDATA 'Programs/E Voice/EVoice.exe'
if (Test-Path -LiteralPath $exe) { throw 'E Voice is already installed on this runner.' }
$reportDirectory = (New-Item -Path 'build/channel-windows' -ItemType Directory -Force).FullName
$manifest = (Resolve-Path -LiteralPath 'distribution/winget/manifests/m/Moldset/EVoice/1.1.5').Path
$winget = (Get-Command winget.exe).Source
$reportStart = [DateTime]::UtcNow
$validation = & $winget validate --manifest $manifest 2>&1
$validationCode = $LASTEXITCODE
$validation | Write-Output
$warnings = @($validation | Select-String 'Manifest Warning:')
$publisherWarning = ($validationCode -eq -1978335192 -and $warnings.Count -eq 1 -and
    $warnings[0].Line -match 'Field usage requires verified publishers\. \[Agreement\]')
if ($validationCode -ne 0 -and -not $publisherWarning) { throw 'WinGet rejected the manifests.' }

function Invoke-InstallAttempt([string]$label, [string[]]$arguments) {
    $installerLog = Join-Path $reportDirectory "$label-installer.log"
    $info = [System.Diagnostics.ProcessStartInfo]::new($winget)
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.WorkingDirectory = $PWD.Path
    foreach ($argument in ($arguments + @('--log', $installerLog))) {
        $info.ArgumentList.Add($argument)
    }
    Write-Host "Running WinGet ($label)"
    $process = [System.Diagnostics.Process]::Start($info)
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    try {
        if (-not $process.WaitForExit(90000)) {
            try {
                $setupProcesses = "Name = 'winget.exe' OR Name LIKE 'E-Voice-Setup%' OR Name LIKE 'Moldset.EVoice%' OR ParentProcessId = $($process.Id)"
                Get-CimInstance Win32_Process -Filter $setupProcesses |
                    Select-Object Name, ProcessId, ParentProcessId, CommandLine |
                    ConvertTo-Json |
                    Set-Content -LiteralPath (Join-Path $reportDirectory "$label-processes.json")
                $windows = @(Get-Process | Where-Object { $_.MainWindowTitle } |
                    Select-Object ProcessName, Id, SessionId, MainWindowTitle)
                $securityProcesses = @(Get-Process -Name smartscreen,consent -ErrorAction SilentlyContinue |
                    Select-Object ProcessName, Id, SessionId, MainWindowTitle)
                $downloadedSetup = Join-Path $env:TEMP 'WinGet/Moldset.EVoice.1.1.5/E-Voice-Setup-x64.exe'
                $downloadedSignature = if (Test-Path -LiteralPath $downloadedSetup -PathType Leaf) {
                    (Get-AuthenticodeSignature -LiteralPath $downloadedSetup).Status.ToString()
                }
                @{
                    desktop_windows = $windows
                    security_processes = $securityProcesses
                    downloaded_setup_signature = $downloadedSignature
                } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $reportDirectory "$label-desktop.json")
            } finally {
                if (-not $process.HasExited) {
                    $process.Kill($true)
                    $process.WaitForExit()
                }
            }
            throw "WinGet exceeded 90 seconds ($label)."
        }
    } finally {
        $stdout.Result | Tee-Object -FilePath (Join-Path $reportDirectory "$label-stdout.log") | Out-Host
        $stderr.Result | Tee-Object -FilePath (Join-Path $reportDirectory "$label-stderr.log") | Out-Host
        if (Test-Path -LiteralPath $installerLog -PathType Leaf) {
            Get-Content -LiteralPath $installerLog -Tail 20 | Out-Host
        }
        $exitCode = $process.ExitCode
        $process.Dispose()
    }
    return $exitCode
}

& $winget settings --enable LocalManifestFiles
if ($LASTEXITCODE) { throw 'WinGet could not enable local manifests in this runner.' }
try {
    $flags = @('install', '--manifest', $manifest, '--architecture', 'x64', '--silent',
        '--disable-interactivity', '--accept-source-agreements', '--verbose-logs')
    $declined = Invoke-InstallAttempt 'declined' $flags
    if ($declined -ne -1978335167 -or (Test-Path -LiteralPath $exe)) {
        throw "WinGet did not refuse the installation for missing package agreement. Exit code: $declined."
    }
    $accepted = Invoke-InstallAttempt 'accepted' ($flags + '--accept-package-agreements')
    if ($accepted -or -not (Test-Path -LiteralPath $exe)) {
        throw "WinGet installation failed. Exit code: $accepted."
    }
    $uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{65E8EF72-F3A8-48DB-9F34-FD4AD3EE6E95}_is1'
    $product = Get-ItemProperty -LiteralPath $uninstall
    if ($product.DisplayName -ne 'E Voice' -or $product.DisplayVersion -ne '1.1.5') {
        throw 'WinGet installed a different application or version.'
    }
} finally {
    & $winget settings --disable LocalManifestFiles
    $diagnosticFolders = @(
        'Packages/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe/LocalState/DiagOutputDir',
        'Microsoft/WinGet/DiagOutputDir'
    )
    foreach ($folder in $diagnosticFolders) {
        $diagnostics = Join-Path $env:LOCALAPPDATA $folder
        if (Test-Path -LiteralPath $diagnostics -PathType Container) {
            Get-ChildItem -LiteralPath $diagnostics -File -Filter '*.log' |
                Where-Object LastWriteTimeUtc -GE $reportStart |
                Copy-Item -Destination $reportDirectory
        }
    }
}
