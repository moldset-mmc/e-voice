#requires -Version 7.0
# Offline syntax + entry guards. No EXE path, VM opt-in, native calls or desktop session needed.
$ErrorActionPreference = 'Stop'
$entry = Join-Path $PSScriptRoot 'Invoke-WindowsAcceptance.ps1'
$errors = $null
[void][Management.Automation.Language.Parser]::ParseFile($entry, [ref]$null, [ref]$errors)
if ($errors.Count) { throw ($errors -join "`n") }
& {
    function Get-CimInstance { throw 'Unexpected VM query' }
    function Start-Process { throw 'Unexpected process start' }
    function Get-Process { throw 'Unexpected process query' }
    function Add-Type { throw 'Unexpected native probe load' }
    if ((& $entry) -notlike 'No actions performed.*') { throw 'Default mode is not Plan.' }
    foreach ($case in 'GuiExit','NoTrayExit','TrayRecovery','Install') {
        try { & $entry -Case $case; throw 'Unexpected success' }
        catch { if ($_.Exception.Message -notlike 'Refused: requires the explicitly armed*') { throw } }
    }
}
# Compile declarations only. Do not call any EVoiceVmProbe method.
Add-Type -Path (Join-Path $PSScriptRoot 'WindowProbe.cs')
'OK: parsed entry point, default Plan, four unarmed refusals, C# probe compiled. No live acceptance case executed.'
