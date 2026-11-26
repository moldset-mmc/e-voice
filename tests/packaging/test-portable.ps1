# File-only Windows regression suite: no external binaries, GUI, installer, audio, Cargo or network.
# Temp files are unique to this run, under this test directory; dist below is a synthetic fixture ONLY.
#requires -Version 7.0
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../../build.ps1')

$script:checks = 0
function Check($ok, [string]$message) {
    if (-not $ok) { throw "FAIL: $message" }
    $script:checks++
}
function Reject([scriptblock]$action, [string]$pattern) {
    $errorText = $null
    try { & $action } catch { $errorText = $_.Exception.Message }
    Check ($null -ne $errorText -and $errorText -match $pattern) "Expected /$pattern/, got '$errorText'"
}
function Put([string]$p, [string]$value) {
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($p))
    [IO.File]::WriteAllText($p, $value)
}
function Build-CheckedBinary([string]$Project) { return (Join-Path $Project 'target/release/evoice.exe') }
function Add-ZipText($zip, [string]$name, [string]$value) {
    $s = $zip.CreateEntry($name).Open()
    try { $s.Write([Text.Encoding]::UTF8.GetBytes($value)) } finally { $s.Dispose() }
}

$tmp = Join-Path $PSScriptRoot ('.fixture-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $tmp
try {
    $project = Join-Path $tmp 'isolated checkout'
    $model = Join-Path $tmp 'внешняя модель'
    $trusted = Join-Path $project 'models/gigaam-v3/manifest.json'
    $expectedNames = @('encoder.int8.onnx','decoder.onnx','joiner.onnx','tokens.txt')
    $entries = @(foreach ($n in $expectedNames) {
        $p = Join-Path $model $n
        Put $p "fixture $n"
        @{ name = $n; bytes = (Get-Item $p).Length; sha256 = (Get-FileHash $p).Hash }
    })
    $good = @{ files = $entries } | ConvertTo-Json -Depth 3
    Put $trusted $good
    Put (Join-Path $model 'manifest.json') '{"files":[]}'
    Put (Join-Path $model 'LICENSE') 'not trusted'
    $docs = @('LICENSE','README.txt','install.bat','THIRD_PARTY.txt','licenses/sherpa-onnx-Apache-2.0.txt',
        'licenses/ONNX-Runtime-LICENSE.txt','licenses/ONNX-Runtime-ThirdPartyNotices.txt','models/gigaam-v3/LICENSE')
    foreach ($n in $docs) { Put (Join-Path $project $n) "required $n" }
    Put (Join-Path $project 'target/release/evoice.exe') 'Not an executable!'
    Put (Join-Path $model 'unwanted') 'unexpected input'

    # Same mandatory output paths and 14 files as .github/workflows/rust.yml in a clean checkout.
    Invoke-PortableBuild $project $model
    $ci = Join-Path $project 'dist'
    $ciZip = Join-Path $ci 'EVoice-portable.zip'
    $ciHash = (Get-FileHash $ciZip).Hash
    $names = @($docs + 'evoice.exe' + 'models/gigaam-v3/manifest.json' + ($expectedNames | ForEach-Object { "models/gigaam-v3/$_" }))
    $zip = [IO.Compression.ZipFile]::OpenRead($ciZip)
    try {
        Check ($zip.Entries.Count -eq 14) 'workflow ZIP inventory count'
        foreach ($n in $names) { Check ($null -ne $zip.GetEntry("EVoice/$n")) "Missing from workflow ZIP: $n" }
    } finally { $zip.Dispose() }
    Check ((Get-FileHash (Join-Path $ci 'EVoice/models/gigaam-v3/manifest.json')).Hash -eq (Get-FileHash $trusted).Hash) 'included input-supplied manifest'
    Check ((Get-FileHash (Join-Path $ci 'EVoice/models/gigaam-v3/LICENSE')).Hash -eq (Get-FileHash (Join-Path $project 'models/gigaam-v3/LICENSE')).Hash) 'included input-supplied license'

    [void][IO.Directory]::CreateDirectory((Join-Path $project '.tmp'))
    $candidate = Join-Path $project '.tmp/candidate'
    Invoke-PortableBuild $project $model '.tmp/candidate' -SkipZip
    Check (-not (Test-Path (Join-Path $candidate 'EVoice-portable.zip'))) 'SkipZip produced ZIP'
    Check (@(Get-ChildItem (Join-Path $candidate 'EVoice') -File -Recurse).Count -eq 14) 'candidate inventory'
    Reject { Invoke-PortableBuild $project $model } 'already exists'
    Reject { Invoke-PortableBuild $project $model $candidate } 'already exists'
    Reject { Invoke-PortableBuild $project $model $project } 'overlap'
    Reject { Invoke-PortableBuild $project $model (Join-Path $model 'x') } 'overlap'
    Reject { Invoke-PortableBuild $project $model (Join-Path $ci 'new-build') } 'overlap'
    Reject { Invoke-PortableBuild $project (Join-Path $ci 'EVoice/models/gigaam-v3') '.tmp/new' } 'overlap'
    Reject { Invoke-PortableBuild $project $model 'licenses/new' } 'protected'
    Reject { Invoke-PortableBuild $project $model '.tmp/missing/new' } 'parent'

    $candidate2 = Join-Path $tmp 'never published'
    $tokens = Join-Path $model 'tokens.txt'
    $value = [IO.File]::ReadAllText($tokens)
    Put $tokens ('x' * $value.Length)
    Put (Join-Path $model 'manifest.json') ($good.Replace($entries[3].sha256, (Get-FileHash $tokens).Hash))
    Reject { Invoke-PortableBuild $project $model $candidate2 } 'size/hash mismatch: tokens'
    Put $tokens ''
    Reject { Invoke-PortableBuild $project $model $candidate2 } 'size/hash mismatch: tokens'
    Put $tokens $value
    Put $trusted '{"files":[]}'
    Reject { Invoke-PortableBuild $project $model $candidate2 } 'exactly four'
    Put $trusted ($good.Replace('tokens.txt','../escape'))
    Reject { Invoke-PortableBuild $project $model $candidate2 } 'unique entry'
    Put $trusted $good
    foreach ($n in @('THIRD_PARTY.txt','licenses/ONNX-Runtime-ThirdPartyNotices.txt','models/gigaam-v3/LICENSE')) {
        $p = Join-Path $project $n
        Put $p ''
        Reject { Invoke-PortableBuild $project $model $candidate2 } 'Empty or invalid'
        Put $p "required $n"
    }
    Assert-Imports 0 @('Header', '  KERNEL32.dll')
    Reject { Assert-Imports 3 @('  KERNEL32.dll') } 'dumpbin failed'
    Reject { Assert-Imports 0 @('no libraries') } 'expected Windows imports'
    foreach ($dll in 'VCRUNTIME140_1.dll','MSVCP140.dll','api-ms-win-crt-time-l1-1-0.dll','ucrtbase.dll') {
        Reject { Assert-Imports 0 @('  KERNEL32.dll', "  $dll") } 'Dynamic CRT'
    }

    foreach ($dll in 'onnxruntime.dll','onnxruntime_providers_shared.dll','sherpa-onnx-c-api.dll','sherpa_onnx.dll') {
        Reject { Assert-Imports 0 @('  KERNEL32.dll', "  $dll") } 'External recognition runtime'
    }
    $archive = Join-Path $tmp 'archive'
    $pin = Join-Path $project 'tests/packaging/sherpa-2.0.3-win-x64.sha256'
    Put $archive 'local fixture'
    Put $pin (Get-FileHash $archive).Hash
    Assert-SherpaArchive $project $archive
    Put $archive 'changed fixture'
    Reject { Assert-SherpaArchive $project $archive } 'archive SHA-256'
    Put $pin ''
    Reject { Assert-SherpaArchive $project $archive } 'archive SHA-256'

    # Test real ZIP-reader validation BEFORE publication, not just the name-list constructor.
    $inputs = Get-PackageInputs $project $model
    $exe = Join-Path $project 'target/release/evoice.exe'
    $inputs['evoice.exe'] = @{ Path=$exe; Bytes=(Get-Item $exe).Length; Hash=(Get-FileHash $exe).Hash }
    $expected = @{missing='Missing ZIP';extra='Unexpected or duplicate';duplicate='Unexpected or duplicate';traversal='Unexpected or duplicate';wrongCase='Unexpected or duplicate';changed='Wrong ZIP entry SHA-256'}
    foreach ($kind in $expected.Keys) {
        $broken = Join-Path $tmp "$kind.zip"
        [IO.File]::Copy($ciZip, $broken)
        $zip = [IO.Compression.ZipFile]::Open($broken, [IO.Compression.ZipArchiveMode]::Update)
        try {
            switch ($kind) {
                missing   { $zip.GetEntry('EVoice/evoice.exe').Delete() }
                extra     { Add-ZipText $zip 'EVoice/extra.txt' 'extra' }
                duplicate { Add-ZipText $zip 'EVoice/README.txt' 'extra' }
                traversal { Add-ZipText $zip 'EVoice/../extra.txt' 'extra' }
                wrongCase { $zip.GetEntry('EVoice/README.txt').Delete(); Add-ZipText $zip 'EVoice/readme.txt' 'extra' }
                changed   { $zip.GetEntry('EVoice/evoice.exe').Delete(); Add-ZipText $zip 'EVoice/evoice.exe' ('x' * $inputs['evoice.exe'].Bytes) }
            }
        } finally { $zip.Dispose() }
        Reject { Assert-PortableZip $broken $inputs } $expected[$kind]
    }
    # Inject a late packing failure after every staged file exists. Publication must not happen.
    function Write-PortableZip($ZipPath, $Stage, $Inputs) { Put $ZipPath 'not a ZIP' }
    Reject { Invoke-PortableBuild $project $model $candidate2 } 'central directory'
    Check (-not (Test-Path $candidate2)) 'failed attempt published a candidate'
    Check (@(Get-ChildItem $tmp -Directory -Force -Filter '.evoice-stage-*').Count -eq 0) 'failed attempt leaked staging area'
    # A racing publisher wins AFTER preflight. Our no-replace rename must preserve their files.
    $raceDir = Join-Path $tmp 'race winner'
    function Write-PortableZip($ZipPath, $Stage, $Inputs) {
        [IO.File]::Copy($ciZip, $ZipPath)
        Put (Join-Path $raceDir 'winner') 'untouched'
    }
    $renameFailed = $false
    try { Invoke-PortableBuild $project $model $raceDir } catch [IO.IOException] { $renameFailed = $true }
    Check $renameFailed 'publish unexpectedly replaced concurrently created output'
    Check ([IO.File]::ReadAllText((Join-Path $raceDir 'winner')) -eq 'untouched') 'racing publisher lost data'
    Check (-not (Test-Path (Join-Path $raceDir 'EVoice'))) 'partial payload in concurrently created output'
    Check (@(Get-ChildItem $tmp -Directory -Force -Filter '.evoice-stage-*').Count -eq 0) 'failed rename leaked stage'
    Check ((Get-FileHash $ciZip).Hash -eq $ciHash) 'reference workflow ZIP changed'
    Check ((Get-FileHash (Join-Path $ci 'EVoice/evoice.exe')).Hash -eq (Get-FileHash $exe).Hash) 'reference package changed'
    Write-Host "PASS: $script:checks packaging checks"
} finally {
    # Only the unique fixture created by THIS invocation can be removed.
    if (([IO.Path]::GetDirectoryName($tmp) -ne $PSScriptRoot) -or ([IO.Path]::GetFileName($tmp) -notmatch '^\.fixture-[a-f0-9]{32}$')) { throw "Unexpected fixture path: $tmp" }
    Remove-Item -LiteralPath $tmp -Recurse -Force
}
