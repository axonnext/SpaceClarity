#Requires -Version 7.0
# Exercise the verifier's untrusted input boundary. No signing key or EXE runs.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# A fresh source checkout must include the full release chain, including the
# protected signer and the scripts used only on a signed release.
$required = @(
    '.github/workflows/windows.yml', '.github/workflows/sign-windows.yml',
    '.github/workflows/check-bindings.ps1', '.github/workflows/prepare-nsis.ps1',
    '.github/workflows/extract-installer-payload.ps1', '.github/workflows/verify-release.ps1',
    '.github/workflows/test-installer.ps1', 'tests/check-dependencies.ps1',
    'tests/check-release-inputs.ps1', 'installer/build.ps1', 'installer/SpaceClarity.nsi',
    'installer/setup-languages.nsh', 'installer/setup_guard.rs', 'installer/guard_policy.rs',
    'installer/guard_win.rs'
)
$missing = @($required | Where-Object {
    $item = Get-Item -LiteralPath $_ -Force -ErrorAction SilentlyContinue
    !$item -or $item.PSIsContainer -or !$item.Length -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)
})
if ($missing.Count) { throw "Missing or invalid Windows workflow files: $($missing -join ', ')" }
Write-Host 'PASS required workflow and installer files'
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
function Assert-Payload([string]$Place, [string[]]$Found, [string[]]$Expected) {
    $foundText = (@($Found) | Sort-Object -CaseSensitive) -join ', '
    $expectedText = (@($Expected) | Sort-Object -CaseSensitive) -join ', '
    if ($foundText -cne $expectedText) {
        throw "The installed file list in $Place differs from ResourceFiles. Expected $expectedText. Found $foundText."
    }
}
$executables = @('spaceclarity.exe', 'setup-guard.exe')
$rootPattern = '(?m)^[ \t]*\$rootFiles = @\(([^)\r\n]*)\)'
$languagePattern = '(?m)^[ \t]*\$languageFiles = @\(([^)\r\n]*)\)'
foreach ($path in '.github/workflows/windows.yml', '.github/workflows/sign-windows.yml',
    '.github/workflows/verify-release.ps1', 'tests/check-release-inputs.ps1') {
    Assert-Payload "`$rootFiles in $path" (Get-PayloadList $path $rootPattern) ($executables + $payloadRoot)
    Assert-Payload "`$languageFiles in $path" (Get-PayloadList $path $languagePattern) $payloadLanguages
}
# Extraction adds both executables separately.
$extract = '.github/workflows/extract-installer-payload.ps1'
Assert-Payload "`$rootFiles in $extract" (Get-PayloadList $extract $rootPattern) $payloadRoot
Assert-Payload "`$languageFiles in $extract" (Get-PayloadList $extract $languagePattern) $payloadLanguages
$installed = '.github/workflows/test-installer.ps1'
Assert-Payload "`$assets in $installed" (Get-PayloadList $installed '(?m)^\$assets = @\(([^)]*)\)') `
    ($payloadRoot + @($payloadLanguages | ForEach-Object { "Languages/$_" }))
# Setup reports a retained dictionary with a bundled name as a conflict.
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
    $languageFiles = @('en.axn2', 'fr-CA.axn2', 'ru.axn2', 'vi.axn2', 'pt-BR.axn2', 'zh-CN.axn2', 'SpaceClarity-Translation-Guide.html')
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
        Expect-Rejection 'Expected six language files and the translation guide.'
        [IO.File]::WriteAllText($path, 'dummy')
    }
    $extra = Join-Path $languageDir 'extra.axn2'
    [IO.File]::WriteAllText($extra, 'dummy')
    Expect-Rejection 'Expected six language files and the translation guide.'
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
