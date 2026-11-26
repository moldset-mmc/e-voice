#requires -Version 7.0
[CmdletBinding()]
param(
    [ValidateSet('Plan','GuiExit','NoTrayExit','TrayRecovery','Install')][string]$Case = 'Plan',
    [string]$PackageDir,
    [switch]$ConfirmDisposableVM
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($Case -eq 'Plan') {
    'No actions performed. VM cases: GuiExit, NoTrayExit, TrayRecovery, Install. Read README.md first.'
    return
}
# Refuse BEFORE loading native probes, enumerating windows, resolving desktop paths or starting a process.
if (!$ConfirmDisposableVM -or !$IsWindows -or ![Environment]::Is64BitProcess -or
    [Environment]::MachineName -ne 'EVOICE-QA-VM' -or $env:EVOICE_VM_ACCEPTANCE -cne 'DISPOSABLE-GUEST' -or
    ![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
    throw 'Refused: requires the explicitly armed, interactive x64 EVOICE-QA-VM guest.'
}
$computer = Get-CimInstance Win32_ComputerSystem
if ($computer.Model -notmatch '^(Virtual Machine|VMware Virtual Platform|VirtualBox|KVM|Standard PC \((i440FX|Q35))' -or !$computer.HypervisorPresent) {
    throw 'Refused: unrecognized virtual machine model or missing hypervisor. Do not bypass on a physical host.'
}
if (!$PackageDir) { throw 'Specify the unpacked candidate in C:\EVoiceQA\ in this guest.' }
$root = (Get-Item -LiteralPath $PackageDir).FullName
if (!$root.StartsWith('C:\EVoiceQA\', [StringComparison]::OrdinalIgnoreCase) -or !(Test-Path -LiteralPath $root -PathType Container)) {
    throw 'Refused: copy the package into a guest-local directory below C:\EVoiceQA\.'
}
function Assert-LocalPath([string]$path) {
    $full = [IO.Path]::GetFullPath($path)
    if ($full -notmatch '^C:\\') { throw "Expected a path on the local VM C: drive: $full" }
    for ($node = $full; $node; $node = Split-Path -Parent $node) {
        if ((Test-Path -LiteralPath $node) -and ((Get-Item -LiteralPath $node -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refused reparse point: $node"
        }
    }
}
Assert-LocalPath $root
if (Get-ChildItem -LiteralPath $root -Recurse -Force -Attributes ReparsePoint) { throw 'Refused: package contains a reparse point.' }
$exe = Join-Path $root 'evoice.exe'
if (!(Test-Path -LiteralPath $exe -PathType Leaf) -or (Test-Path -LiteralPath (Join-Path $root 'evoice.cfg'))) { throw 'Use a pristine unpacked release.' }
if (Get-Process -Name evoice -ErrorAction SilentlyContinue) { throw 'Another EVoice process exists. Revert the VM; nothing was started.' }
Add-Type -Path (Join-Path $PSScriptRoot 'WindowProbe.cs')
$r = [ordered]@{ case = $Case; utc = [datetime]::UtcNow.ToString('o'); os = [Environment]::OSVersion.VersionString; exeSHA256 = (Get-FileHash -LiteralPath $exe).Hash; status = 'FAIL'; observations = [ordered]@{} }
$obs = $r.observations
$app = $null
function ShellWindow { [EVoiceVmProbe]::Window('Shell_TrayWnd', 0) }
function Wait-For([string]$what, [scriptblock]$test, [int]$seconds, [switch]$AllowExit) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($Case -eq 'NoTrayExit' -and (ShellWindow) -ne [IntPtr]::Zero) { throw 'Shell taskbar appeared during the no-tray case.' }
        if (!$AllowExit -and $app.HasExited) { throw "Unexpected exit $($app.ExitCode) while waiting for $what" }
        if (& $test) { return }
        Start-Sleep -Milliseconds 100
    } while ($clock.Elapsed.TotalSeconds -lt $seconds)
    throw "Timed out after ${seconds}s: $what"
}
function Test-InstalledCopy([string]$relative) {
    $source = Join-Path $root $relative
    $copy = Join-Path $installed $relative
    if ((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) { throw "Copy differs: $relative" }
}
try {
    $obs.groupIcon101Bytes = [EVoiceVmProbe]::GroupIconBytes($exe)
    if ($obs.groupIcon101Bytes -lt 20) { throw 'Missing/empty PE group-icon #101.' }
    if ($Case -eq 'Install') {
        $profile = [Environment]::GetFolderPath('UserProfile').TrimEnd('\') + '\'
        $installed = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'EVoice'
        $links = @('DesktopDirectory','Programs') | ForEach-Object { Join-Path ([Environment]::GetFolderPath($_)) 'EVoice.lnk' }
        foreach ($path in (@($installed) + $links)) {
            if (!$path.StartsWith($profile, [StringComparison]::OrdinalIgnoreCase)) { throw "Refused: redirected outside guest profile: $path" }
            Assert-LocalPath $path
            if (Test-Path -LiteralPath $path) { throw "Not a clean install: $path already exists. No overwrite permitted." }
        }
        Write-Host 'Installer will open. Leave the greeting visible until prompted.'
        $app = Start-Process -FilePath $exe -ArgumentList 'install' -WorkingDirectory $root -PassThru
        $obs.pid = $app.Id
        Wait-For 'visible installer dialog' { [EVoiceVmProbe]::Visible([EVoiceVmProbe]::Window('#32770',$app.Id)) } 120
        $obs.installerDialog = $true
        Write-Host 'Check the greeting and microphone graphic in the guest, then press OK there.'
        Wait-For 'operator acknowledgment and natural installer exit' { $app.HasExited } 120 -AllowExit
        $obs.exitCode = $app.ExitCode
        if ($app.ExitCode -ne 0) { throw 'Installer did not exit successfully.' }
        $copies = @('evoice.exe','LICENSE','THIRD_PARTY.txt','models\gigaam-v3\encoder.int8.onnx','models\gigaam-v3\decoder.onnx','models\gigaam-v3\joiner.onnx','models\gigaam-v3\tokens.txt')
        $notices = @(Get-ChildItem -LiteralPath (Join-Path $root 'licenses') -File -Recurse)
        if (!$notices.Count) { throw 'No bundled notices.' }
        foreach ($notice in $notices) { $copies += [IO.Path]::GetRelativePath($root,$notice.FullName) }
        foreach ($relative in $copies) { Test-InstalledCopy $relative }
        $obs.matchingCopies = $copies
        $wsh = New-Object -ComObject WScript.Shell
        $target = Join-Path $installed 'evoice.exe'
        foreach ($path in $links) {
            if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing shortcut: $path" }
            $lnk = $wsh.CreateShortcut($path) # existing file, never Save()
            $icon = $lnk.IconLocation -split ',\s*(?=-?\d+$)',2
            if ($lnk.TargetPath -ne $target -or $lnk.WorkingDirectory -ne $installed -or $lnk.Arguments -ne '' -or
                $icon.Count -ne 2 -or $icon[0].Trim('"') -ne $target -or $icon[1] -ne '-101') { throw "Wrong shortcut target/arguments/working directory/icon: $path" }
        }
        $obs.shortcutPaths = $links
    } else {
        $shell = ShellWindow
        if ($Case -eq 'NoTrayExit' -and $shell -ne [IntPtr]::Zero) { throw 'This case requires a pre-provisioned interactive guest without the Explorer shell. Do not stop Explorer.' }
        if ($Case -ne 'NoTrayExit' -and $shell -eq [IntPtr]::Zero) { throw 'The Explorer shell is required.' }
        $app = Start-Process -FilePath $exe -WorkingDirectory $root -PassThru
        $obs.pid = $app.Id
        Wait-For 'visible floating control and hidden tray owner' {
            [EVoiceVmProbe]::Visible([EVoiceVmProbe]::Window('EVoiceFloat',$app.Id)) -and
                [EVoiceVmProbe]::Window('EVoiceTray',$app.Id) -ne [IntPtr]::Zero
        } 90
        $float = [EVoiceVmProbe]::Window('EVoiceFloat',$app.Id)
        $tray = [EVoiceVmProbe]::Window('EVoiceTray',$app.Id)
        $style = [EVoiceVmProbe]::ExStyle($float)
        $obs.floatExStyle = '0x{0:X8}' -f $style
        # WS_EX_TOPMOST | TOOLWINDOW | LAYERED | NOACTIVATE; forbid APPWINDOW.
        $required = 0x08080088
        if (($style -band $required) -ne $required -or ($style -band 0x40000) -or [EVoiceVmProbe]::Visible($tray)) { throw 'Unexpected control/owner styles or visibility.' }
        if (![EVoiceVmProbe]::HasClassIcon($float) -or ![EVoiceVmProbe]::HasClassIcon($tray)) { throw 'Missing window class icon.' }
        if ($Case -ne 'NoTrayExit') {
            Wait-For 'registered notification icon in Explorer' { [EVoiceVmProbe]::TrayRect($tray) } 45
            $obs.initialTrayRect = $true
        }
        if ($Case -eq 'TrayRecovery') {
            $obs.shellPidBefore = [EVoiceVmProbe]::Owner($shell)
            if (!$obs.shellPidBefore) { throw 'Initial shell vanished before baseline.' }
            Write-Host 'Waiting for an independently exercised shell recovery IN THIS VM (see README). This probe never stops/restarts Explorer.'
            Wait-For 'new shell process with a usable icon for the ORIGINAL tray HWND/PID' {
                $new = [EVoiceVmProbe]::Owner((ShellWindow))
                $new -ne 0 -and $new -ne $obs.shellPidBefore -and [EVoiceVmProbe]::TrayRect($tray)
            } 180
            $obs.shellPidAfter = [EVoiceVmProbe]::Owner((ShellWindow))
            if (!$obs.shellPidAfter -or $obs.shellPidAfter -eq $obs.shellPidBefore) { throw 'Replacement shell not stable.' }
            Write-Host 'Confirm there is exactly one working EVoice tray icon: right-click IT, leave its menu open until prompted.'
            Wait-For 'native menu after right-click on restored tray icon' { [EVoiceVmProbe]::PopupMenuOpen($tray) } 60
            $obs.restoredMenuObserved = $true
            Write-Host 'Dismiss the tray menu with Esc; do NOT select Exit yet.'
            Wait-For 'tray menu dismissed' { ![EVoiceVmProbe]::PopupMenuOpen($tray) } 30
        }
        Write-Host 'RIGHT-click the floating microphone (not the tray). Leave its menu open for a second, then choose Exit (Выход). Do not left-click or dictate.'
        Wait-For 'native popup menu owned by this PID/tray window' { [EVoiceVmProbe]::PopupMenuOpen($tray) } 120
        $obs.nativePopupObserved = $true
        Wait-For 'natural process exit after menu selection' { $app.HasExited } 30 -AllowExit
        $obs.exitCode = $app.ExitCode
        if ($app.ExitCode -ne 0) { throw 'Abnormal process exit.' }
    }
    $r.status = 'PASS_AUTOMATED_CHECKS'
} catch {
    $r.error = $_.Exception.Message
} finally {
    if ($null -ne $app) { $obs.processStillRunning = !$app.HasExited; $app.Dispose() }
    $r | ConvertTo-Json -Depth 5
}
if ($r.status -ne 'PASS_AUTOMATED_CHECKS') { throw 'Acceptance failed. Preserve JSON, then revert the guest snapshot. No process was forcibly stopped.' }
