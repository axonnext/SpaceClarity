#Requires -Version 7.0
# Exercise the verifier's untrusted input boundary. No signing key or EXE runs.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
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
        Expect-Rejection 'Manifest does not match the portable files, including Languages/.'
    }
    [IO.File]::WriteAllText($manifest, $valid)
    foreach ($file in $files) {
        $path = Join-Path $folder $file
        [IO.File]::WriteAllText($path, 'changed')
        Expect-Rejection 'Manifest does not match the portable files, including Languages/.'
        [IO.File]::WriteAllText($path, 'dummy')
    }
    [IO.File]::WriteAllText((Join-Path $folder 'extra.txt'), 'extra')
    Expect-Rejection 'Unexpected release folder contents.'
    Write-Host 'PASS malformed release inputs'
} finally {
    Remove-Item -LiteralPath $folder -Recurse -Force
}
