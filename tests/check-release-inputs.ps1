#Requires -Version 7.0
# Exercise the verifier's untrusted input boundary. No signing key or EXE runs.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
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
    $rootFiles = @('spaceclarity.exe', 'demo-sample_report.axn2', 'ThirdParty.txt', 'SpaceClarity-Help.html', 'LICENSE', 'GPLv3.html')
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
