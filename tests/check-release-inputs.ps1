#Requires -Version 7.0
# Exercise the verifier's untrusted input boundary. No signing key or EXE runs.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# A fresh source checkout must include the full release chain, including the
# protected signer and the scripts used only on a signed release.
$required = @(
    '.cargo/config.toml',
    '.github/workflows/windows.yml', '.github/workflows/sign-windows.yml',
    '.github/workflows/check-bindings.ps1', '.github/workflows/prepare-nsis.ps1',
    '.github/workflows/extract-installer-payload.ps1', '.github/workflows/verify-release.ps1',
    '.github/workflows/test-installer.ps1', '.github/workflows/standard-session-tests.ps1',
    'tests/check-dependencies.ps1',
    'tests/check-release-inputs.ps1', 'installer/build.ps1', 'installer/pe-image.ps1', 'installer/SpaceClarity.nsi',
    'installer/setup-languages.nsh', 'installer/setup_guard.rs', 'installer/guard_policy.rs',
    'installer/guard_win.rs', 'installer/maintenance.rs', 'installer/desktop.rs',
    'installer/header.bmp', 'installer/welcome.bmp', 'assets/spaceclarity.ico'
)
$missing = @($required | Where-Object {
    $item = Get-Item -LiteralPath $_ -Force -ErrorAction SilentlyContinue
    !$item -or $item.PSIsContainer -or !$item.Length -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)
})
if ($missing.Count) { throw "Missing or invalid Windows workflow files: $($missing -join ', ')" }
Write-Host 'PASS required workflow and installer files'
# Windows does not include the Visual C++ Redistributable. Both executables
# must link the C runtime statically for the MSVC target that releases use.
function Assert-StaticRuntimeConfig([string]$Text) {
    $section = [regex]::Match($Text, '(?ms)^\[target\.x86_64-pc-windows-msvc\][ \t]*\r?\n(.*?)(?=^\[|\z)')
    if (!$section.Success -or
        $section.Groups[1].Value -cnotmatch '(?m)^rustflags[ \t]*=[ \t]*\[[^\]\r\n]*"-C",[ \t]*"target-feature=\+crt-static"[^\]\r\n]*\][ \t]*(?:#[^\r\n]*)?\r?$') {
        throw '.cargo/config.toml must link the C runtime statically for x86_64-pc-windows-msvc.'
    }
}
Assert-StaticRuntimeConfig (Get-Content -LiteralPath .cargo/config.toml -Raw)
foreach ($config in @(
    '',
    "[target.x86_64-pc-windows-msvc]`nrustflags = []`n",
    "[target.x86_64-pc-windows-gnu]`nrustflags = [`"-C`", `"target-feature=+crt-static`"]`n",
    "[target.x86_64-pc-windows-msvc]`n# rustflags = [`"-C`", `"target-feature=+crt-static`"]`n",
    "[target.x86_64-pc-windows-msvc]`n[build]`nrustflags = [`"-C`", `"target-feature=+crt-static`"]`n"
)) {
    $accepted = $true
    try { Assert-StaticRuntimeConfig $config } catch { $accepted = $false }
    if ($accepted) { throw "A configuration without the static runtime for the MSVC target passed: $config" }
}
Write-Host 'PASS the MSVC target links the C runtime statically'
# Check the paths given to the artifact action in both release workflows.
# A directory, wildcard or standalone application would expose loose payload files.
foreach ($workflow in '.github/workflows/windows.yml', '.github/workflows/sign-windows.yml') {
    $uploads = 0
    $steps = (Get-Content -LiteralPath $workflow -Raw) -split '(?m)(?=^      - )'
    foreach ($step in $steps) {
        if ($step -notmatch '(?m)^      (?:- |  )uses: actions/upload-artifact@') { continue }
        $uploads++
        if ($step -notmatch '(?m)^          path:[ \t]+([^\r\n]+)') {
            throw "Missing explicit artifact path in $workflow"
        }
        $paths = @($Matches[1].Trim())
        if ($paths[0] -eq '|') {
            if ($step -notmatch '(?m)^          path: \|\r?\n((?:            [^\r\n]+(?:\r?\n|$))+)') {
                throw "Missing artifact path list in $workflow"
            }
            $paths = $Matches[1].Trim() -split '\r?\n'
        }
        foreach ($entry in $paths) {
            $path = $entry.Trim()
            $leaf = ($path -split '/')[-1]
            if ($path -match '[*?\[\]]' -or
                ($leaf -cnotmatch '^SpaceClarity-\$\{\{ (?:steps\.payload\.outputs|needs\.windows\.outputs|inputs)\.version \}\}-Windows-x64-Setup\.exe$' -and
                 $leaf -cnotin 'SHA256SUMS.txt', 'SHA256SUMS.txt.p7s')) {
                throw "Unexpected release artifact path in ${workflow}: $path"
            }
        }
    }
    if (!$uploads) { throw "Expected an installer upload in $workflow" }
}
Write-Host 'PASS only installers and checksum attestations are published as workflow artifacts'

# Each release script keeps its own list of installed files. Compare every list
# with ResourceFiles, which Setup and the uninstaller use.
$nsis = Get-Content -LiteralPath installer/SpaceClarity.nsi -Raw
$macro = [regex]::Matches($nsis, '(?ms)^!macro ResourceFiles action\r?\n(.*?)^!macroend')
if ($macro.Count -ne 1) { throw 'Expected one ResourceFiles manifest in installer/SpaceClarity.nsi.' }
$payloadRoot = @()
$payloadLanguages = @()
foreach ($line in @($macro[0].Groups[1].Value -split '\r?\n' | Where-Object { $_.Trim() })) {
    if ($line -cnotmatch '^  !insertmacro \$\{action\} "(\.|Languages)" "([^"\\/]+)"$') {
        throw "Unexpected ResourceFiles entry: $line"
    }
    if ($Matches[1] -ceq '.') { $payloadRoot += $Matches[2] } else { $payloadLanguages += $Matches[2] }
}
if (!$payloadRoot.Count -or !$payloadLanguages.Count) { throw 'Incomplete ResourceFiles manifest.' }
function Get-PayloadList([string]$Path, [string]$Pattern) {
    $found = [regex]::Matches((Get-Content -LiteralPath $Path -Raw), $Pattern)
    if ($found.Count -ne 1) { throw "Expected one installed file list in $Path." }
    @([regex]::Matches($found[0].Groups[1].Value, '[''"]([^''"\r\n]+)[''"]') | ForEach-Object { $_.Groups[1].Value })
}
# The release workflows pass file hashes between jobs in list order, so the
# lists that feed them must match in order too. Other lists are sets.
function Assert-Payload([string]$Place, [string[]]$Found, [string[]]$Expected, [switch]$Ordered) {
    if ($Ordered) {
        $foundText = @($Found) -join ', '
        $expectedText = @($Expected) -join ', '
    } else {
        $foundText = (@($Found) | Sort-Object -CaseSensitive) -join ', '
        $expectedText = (@($Expected) | Sort-Object -CaseSensitive) -join ', '
    }
    if ($foundText -cne $expectedText) {
        throw "The installed file list in $Place differs from ResourceFiles. Expected $expectedText. Found $foundText."
    }
}
# Two lists that differ only in order are rejected when the order matters.
$swapped = @('fr-CA.axn2', 'en.axn2')
$rejected = $false
try { Assert-Payload 'an order-only fixture' $swapped @('en.axn2', 'fr-CA.axn2') -Ordered } catch { $rejected = $true }
if (!$rejected) { throw 'Lists that differ in order passed an ordered comparison.' }
Assert-Payload 'an order-only fixture' $swapped @('en.axn2', 'fr-CA.axn2')
# Setup and the native verification helper must associate each digest with
# the same path. The last entry is the uninstaller generated by NSIS.
$maintenance = 'installer/maintenance.rs'
$tracked = Get-PayloadList $maintenance '(?s)const FILES: \[&str; \d+\] = \[(.*?)\];'
$expected = @('spaceclarity.exe') + $payloadRoot + @($payloadLanguages | ForEach-Object { "Languages/$_" }) + @('uninstall.exe')
Assert-Payload "FILES in $maintenance" $tracked $expected -Ordered
$executables = @('spaceclarity.exe', 'setup-guard.exe')
$rootPattern = '(?m)^[ \t]*\$rootFiles = @\(([^)\r\n]*)\)'
$languagePattern = '(?m)^[ \t]*\$languageFiles = @\(([^)\r\n]*)\)'
foreach ($path in '.github/workflows/windows.yml', '.github/workflows/sign-windows.yml',
    '.github/workflows/verify-release.ps1', 'tests/check-release-inputs.ps1') {
    Assert-Payload "`$rootFiles in $path" (Get-PayloadList $path $rootPattern) ($executables + $payloadRoot) -Ordered
    Assert-Payload "`$languageFiles in $path" (Get-PayloadList $path $languagePattern) $payloadLanguages -Ordered
}
# Extraction adds both executables separately.
$extract = '.github/workflows/extract-installer-payload.ps1'
Assert-Payload "`$rootFiles in $extract" (Get-PayloadList $extract $rootPattern) $payloadRoot -Ordered
Assert-Payload "`$languageFiles in $extract" (Get-PayloadList $extract $languagePattern) $payloadLanguages -Ordered
$installed = '.github/workflows/test-installer.ps1'
Assert-Payload "`$assets in $installed" (Get-PayloadList $installed '(?m)^\$assets = @\(([^)]*)\)') `
    ($payloadRoot + @($payloadLanguages | ForEach-Object { "Languages/$_" }))
# In a folder kept after removal, Setup reports a dictionary with a bundled
# name as a conflict. In a copy that Windows no longer lists, it replaces it.
$guard = 'installer/setup_guard.rs'
Assert-Payload "BUILT_IN in $guard" (Get-PayloadList $guard '(?s)const BUILT_IN: \[&str; \d+\] = \[(.*?)\];') `
    @($payloadLanguages | Where-Object { $_ -clike '*.axn2' })
# The workflow stages every root file except the generated notices from the checkout.
$staging = [regex]::Matches((Get-Content -LiteralPath .github/workflows/windows.yml -Raw),
    'checkout-index --force --prefix=target/release/ -- ([^@\r\n]+)@languagePaths')
if ($staging.Count -ne 1) { throw 'Expected one payload staging command in .github/workflows/windows.yml.' }
Assert-Payload 'the staging command in .github/workflows/windows.yml' @($staging[0].Groups[1].Value.Trim() -split '\s+') `
    @($payloadRoot | Where-Object { $_ -cne 'ThirdParty.txt' })
Write-Host 'PASS every installed file list matches the NSIS manifest'

$verify = (Resolve-Path -LiteralPath .github/workflows/verify-release.ps1).Path
$folder = Join-Path ([IO.Path]::GetTempPath()) ("spaceclarity-verify-" + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $folder
function Expect-Rejection([string]$Message) {
    try {
        & $verify -Directory $folder -PublisherSha256 ('a' * 64)
    } catch {
        if ($_.Exception.Message -cne $Message) { throw }
        return
    }
    throw "Verifier did not reject the fixture. Expected $Message"
}
try {
    $rootFiles = @('spaceclarity.exe', 'setup-guard.exe', 'demo-sample_report.axn2', 'ThirdParty.txt', 'SpaceClarity-Help.html', 'LICENSE', 'GPLv3.html')
    $languageFiles = @('en.axn2', 'fr-CA.axn2', 'ru.axn2', 'vi.axn2', 'pt-BR.axn2', 'zh-CN.axn2', 'de.axn2', 'es.axn2', 'ja.axn2', 'ko.axn2', 'tr.axn2', 'SpaceClarity-Translation-Guide.html')
    $languagePaths = @($languageFiles | ForEach-Object { "Languages/$_" })
    $files = $rootFiles + $languagePaths
    $languageDir = Join-Path $folder 'Languages'
    $null = New-Item -ItemType Directory -Path $languageDir
    $lines = foreach ($file in $files) {
        $path = Join-Path $folder $file
        [IO.File]::WriteAllText($path, 'dummy')
        (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + $file
    }
    $manifest = Join-Path $folder SHA256SUMS.txt
    $valid = ($lines -join "`n") + "`n"
    [IO.File]::WriteAllText($manifest, $valid)
    Expect-Rejection 'Unexpected release folder contents.'
    [IO.File]::WriteAllBytes("$manifest.p7s", [byte[]]::new(1MB + 1))
    Expect-Rejection 'Invalid verification file length for SHA256SUMS.txt.p7s.'
    [IO.File]::WriteAllText($manifest, $valid + 'X')
    Expect-Rejection 'Invalid verification file length for SHA256SUMS.txt.'
    [IO.File]::WriteAllText($manifest, '')
    Expect-Rejection 'Invalid verification file length for SHA256SUMS.txt.'
    [IO.File]::WriteAllText($manifest, $valid)
    foreach ($file in $rootFiles) {
        $path = Join-Path $folder $file
        Remove-Item -LiteralPath $path
        Expect-Rejection 'Unexpected release folder contents.'
        [IO.File]::WriteAllText($path, 'dummy')
    }
    foreach ($file in $languagePaths) {
        $path = Join-Path $folder $file
        Remove-Item -LiteralPath $path
        Expect-Rejection 'Expected each listed language file and the translation guide.'
        [IO.File]::WriteAllText($path, 'dummy')
    }
    $extra = Join-Path $languageDir 'extra.axn2'
    [IO.File]::WriteAllText($extra, 'dummy')
    Expect-Rejection 'Expected each listed language file and the translation guide.'
    $english = Join-Path $languageDir 'en.axn2'
    Remove-Item -LiteralPath $english
    Expect-Rejection 'Unexpected language entry: extra.axn2'
    Remove-Item -LiteralPath $extra
    $null = New-Item -ItemType Directory -Path $english
    Expect-Rejection 'Unexpected language entry: en.axn2'
    Remove-Item -LiteralPath $english
    [IO.File]::WriteAllText($english, 'dummy')
    Rename-Item -LiteralPath $languageDir -NewName 'Other'
    Expect-Rejection 'Unexpected release entry: Other'
    Rename-Item -LiteralPath (Join-Path $folder 'Other') -NewName 'Languages'
    # Each file must be covered even when it is present on disk.
    foreach ($omitted in $files) {
        $partial = $lines | Where-Object { !$_.EndsWith("  $omitted") }
        [IO.File]::WriteAllText($manifest, ($partial -join "`n") + "`n")
        Expect-Rejection 'Manifest does not match the installation payload, including Languages/.'
    }
    [IO.File]::WriteAllText($manifest, $valid)
    foreach ($file in $files) {
        $path = Join-Path $folder $file
        [IO.File]::WriteAllText($path, 'changed')
        Expect-Rejection 'Manifest does not match the installation payload, including Languages/.'
        [IO.File]::WriteAllText($path, 'dummy')
    }
    [IO.File]::WriteAllText((Join-Path $folder 'extra.txt'), 'extra')
    Expect-Rejection 'Unexpected release folder contents.'
    Write-Host 'PASS malformed release inputs'
} finally {
    Remove-Item -LiteralPath $folder -Recurse -Force
}

# The runtime check reads both import tables of an image, the ordinary one
# and the delay-load one, and rejects an image whose tables it can't read in
# full. Small PE32+ images, built here and never run, exercise it.
. ./installer/pe-image.ps1
# One section of data at relative address 0x1000, stored at file offset
# 0x200: import descriptors at 0x1000, delay-load descriptors at 0x1080 and
# DLL names from 0x1100.
function New-PeImage([string[]]$Imports = @(), [string[]]$Delayed = @(), [long]$ImportTable = 0x1000) {
    $image = [byte[]]::new(0x400)
    $put = {
        param([long]$At, [long]$Value, [int]$Size)
        [Array]::Copy([BitConverter]::GetBytes([uint64]$Value), 0, $image, $At, $Size)
    }
    $stored = { param([long]$Rva) $Rva - 0x1000 + 0x200 }
    & $put 0 0x5a4d 2
    & $put 0x3c 0x40 4
    & $put 0x40 0x4550 4
    & $put 0x44 0x8664 2
    & $put 0x46 1 2
    & $put 0x54 240 2
    $optional = 0x58
    & $put $optional 0x20b 2
    & $put ($optional + 108) 16 4
    $section = $optional + 240
    & $put ($section + 8) 0x200 4
    & $put ($section + 12) 0x1000 4
    & $put ($section + 16) 0x200 4
    & $put ($section + 20) 0x200 4
    $name = 0x1100
    $write = {
        param([string]$Text)
        $bytes = [Text.Encoding]::ASCII.GetBytes($Text)
        [Array]::Copy($bytes, 0, $image, (& $stored $name), $bytes.Length)
    }
    if ($Imports.Count) {
        & $put ($optional + 112 + 8) $ImportTable 4
        & $put ($optional + 112 + 12) (20 * ($Imports.Count + 1)) 4
        for ($i = 0; $i -lt $Imports.Count; $i++) {
            & $put ((& $stored 0x1000) + 20 * $i + 12) $name 4
            & $write $Imports[$i]
            $name += $Imports[$i].Length + 1
        }
    }
    if ($Delayed.Count) {
        & $put ($optional + 112 + 8 * 13) 0x1080 4
        & $put ($optional + 112 + 8 * 13 + 4) (32 * ($Delayed.Count + 1)) 4
        for ($i = 0; $i -lt $Delayed.Count; $i++) {
            & $put ((& $stored 0x1080) + 32 * $i) 1 4
            & $put ((& $stored 0x1080) + 32 * $i + 4) $name 4
            & $write $Delayed[$i]
            $name += $Delayed[$i].Length + 1
        }
    }
    , $image
}
$images = Join-Path ([IO.Path]::GetTempPath()) ('spaceclarity-pe-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $images
try {
    $cases = @(
        @{ Name = 'ordinary'; Accepted = $true; Image = New-PeImage -Imports 'KERNEL32.dll' },
        @{ Name = 'delay-loaded system DLL'; Accepted = $true; Image = New-PeImage -Imports 'KERNEL32.dll' -Delayed 'USER32.dll' },
        @{ Name = 'runtime import'; Accepted = $false; Image = New-PeImage -Imports 'KERNEL32.dll', 'VCRUNTIME140.dll' },
        @{ Name = 'delay-loaded runtime'; Accepted = $false; Image = New-PeImage -Imports 'KERNEL32.dll' -Delayed 'VCRUNTIME140.dll' },
        @{ Name = 'missing import table'; Accepted = $false; Image = New-PeImage },
        @{ Name = 'import table outside the image'; Accepted = $false; Image = New-PeImage -Imports 'KERNEL32.dll' -ImportTable 0x5000 }
    )
    foreach ($case in $cases) {
        $file = Join-Path $images 'image.exe'
        [IO.File]::WriteAllBytes($file, $case.Image)
        Assert-Amd64Image $file
        $accepted = $true
        try {
            Assert-StaticRuntime $file
        } catch {
            $accepted = $false
        }
        if ($accepted -ne $case.Accepted) {
            throw "The runtime import check $(if ($accepted) { 'accepted' } else { 'rejected' }) an image with a $($case.Name)."
        }
    }
    Write-Host 'PASS runtime imports are checked in both import tables'
} finally {
    Remove-Item -LiteralPath $images -Recurse -Force
}
