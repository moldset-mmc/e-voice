#requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ZipPath,
    [Parameter(Mandatory)][string]$WavPath,
    [Parameter(Mandatory)][string]$ExtractTo,
    [switch]$RequireNoVCRedist
)

$ErrorActionPreference = 'Stop'
if (-not [Environment]::Is64BitProcess) { throw 'Run this test in 64-bit PowerShell' }

$systemDir = [Environment]::SystemDirectory
if ($RequireNoVCRedist) {
    $runtimeKey = 'HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64'
    $redist = Get-ItemProperty -LiteralPath $runtimeKey -Name Installed -ErrorAction SilentlyContinue
    $runtimeDlls = @(foreach ($pattern in 'vcruntime140*.dll', 'msvcp140*.dll') {
        # Windows includes CLR-specific CRT DLLs on a fresh installation.
        Get-ChildItem -LiteralPath $systemDir -Filter $pattern -File |
            Where-Object Name -NotLike '*_clr0400.dll' |
            Select-Object -ExpandProperty Name
    })
    if ($redist.Installed -eq 1 -or $runtimeDlls.Count) {
        throw "Clean Windows check requires a guest without the x64 VC++ Redistributable (registry Installed=$($redist.Installed), DLLs=$($runtimeDlls -join ', '))"
    }
    Write-Host 'VC++ 14.x x64 Redistributable and DLLs absent from the checked locations'
}

$zip = (Get-Item -LiteralPath $ZipPath).FullName
$wav = (Get-Item -LiteralPath $WavPath).FullName
$unpack = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ExtractTo)
if (Test-Path -LiteralPath $unpack) { throw "Use a new extraction directory: $unpack" }
Expand-Archive -LiteralPath $zip -DestinationPath $unpack
$bundledDlls = @(Get-ChildItem -LiteralPath $unpack -Filter '*.dll' -File -Recurse)
if ($bundledDlls.Count) { throw "Unexpected DLLs in the portable ZIP: $($bundledDlls.Name -join ', ')" }

$exe = Join-Path $unpack 'EVoice/evoice.exe'
$model = Join-Path $unpack 'EVoice/models/gigaam-v3'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'EVoice/evoice.exe missing in ZIP' }

$process = [Diagnostics.Process]::new()
try {
    $process.StartInfo.FileName = $exe
    $process.StartInfo.Arguments = 'transcribe "{0}" "{1}"' -f $wav, $model
    $process.StartInfo.WorkingDirectory = $unpack
    $process.StartInfo.UseShellExecute = $false
    $process.StartInfo.CreateNoWindow = $true
    $process.StartInfo.RedirectStandardOutput = $true
    $process.StartInfo.RedirectStandardError = $true
    $process.StartInfo.StandardOutputEncoding = [Text.Encoding]::UTF8
    $process.StartInfo.StandardErrorEncoding = [Text.Encoding]::UTF8
    $process.StartInfo.EnvironmentVariables['PATH'] = $systemDir
    if (-not $process.Start()) { throw 'Could not start the unpacked EXE' }

    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit(120000)) {
        $process.Kill()
        throw 'Unpacked EXE did not finish transcribing within 120 seconds'
    }
    $transcript = $stdout.GetAwaiter().GetResult().Trim()
    $errors = $stderr.GetAwaiter().GetResult()
    # The Russian word "lukomorya" from the fixture. Keep this script ASCII for Windows PowerShell 5.1.
    if ($process.ExitCode -ne 0 -or $transcript -notmatch '\u043b\u0443\u043a\u043e\u043c\u043e\u0440\u044c\u044f') {
        throw "Unpacked EXE transcribe failed (exit $($process.ExitCode)): $transcript $errors"
    }
} finally {
    $process.Dispose()
}

Write-Host "Windows $([Environment]::OSVersion.Version)"
Write-Host "ZIP SHA-256: $((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash)"
Write-Host "EXE SHA-256: $((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash)"
Write-Host "transcribe OK ($($transcript.Length) characters)"
