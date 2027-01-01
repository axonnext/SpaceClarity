# Verify the signed installation payload extracted from the signed installer on a clean Windows host.
# The independent publisher fingerprint is configured outside the build.
#Requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Directory,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-fA-F]{64}\z')][string]$PublisherSha256
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$rootFiles = @('spaceclarity.exe', 'setup-guard.exe', 'demo-sample_report.axn2', 'ThirdParty.txt', 'SpaceClarity-Help.html', 'LICENSE', 'GPLv3.html')
$languageFiles = @('en.axn2', 'fr-CA.axn2', 'ru.axn2', 'vi.axn2', 'pt-BR.axn2', 'zh-CN.axn2', 'de.axn2', 'es.axn2', 'ja.axn2', 'ko.axn2', 'tr.axn2', 'SpaceClarity-Translation-Guide.html')
$languagePaths = @($languageFiles | ForEach-Object { "Languages/$_" })
$files = $rootFiles + $languagePaths
$expected = $rootFiles + @('Languages', 'SHA256SUMS.txt', 'SHA256SUMS.txt.p7s')
$root = Get-Item -LiteralPath $Directory -Force
if (!$root.PSIsContainer -or ($root.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Expected a regular release directory.'
}
# Check the parent first. Never follow a link or walk an arbitrary subtree.
$entries = @(Get-ChildItem -LiteralPath $root.FullName -Force | Select-Object -First ($expected.Count + 1))
if ($entries.Count -ne $expected.Count) { throw 'Unexpected release folder contents.' }
foreach ($entry in $entries) {
    if ($entry.Name -cnotin $expected -or $entry.PSIsContainer -ne ($entry.Name -ceq 'Languages') -or
        ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected release entry: $($entry.Name)"
    }
}
$languageDir = Join-Path $root.FullName 'Languages'
$entries = @(Get-ChildItem -LiteralPath $languageDir -Force | Select-Object -First ($languageFiles.Count + 1))
if ($entries.Count -ne $languageFiles.Count) { throw 'Expected each listed language file and the translation guide.' }
foreach ($entry in $entries) {
    if ($entry.Name -cnotin $languageFiles -or $entry.PSIsContainer -or
        ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected language entry: $($entry.Name)"
    }
}

# Authenticate an untrusted download. Never allocate from an unchecked length,
# and measure and read on one handle so a path swap cannot bypass the bound.
function Read-BoundedFile([string]$Path, [int]$Limit) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $length = $stream.Length
        if ($length -le 0 -or $length -gt $Limit) {
            throw "Invalid verification file length for $([IO.Path]::GetFileName($Path))."
        }
        $buffer = [byte[]]::new([int]$length)
        $offset = 0
        while ($offset -lt $length) {
            $read = $stream.Read($buffer, $offset, [int]($length - $offset))
            if ($read -le 0) { throw 'Verification file ended unexpectedly.' }
            $offset += $read
        }
        return ,$buffer
    } finally { $stream.Dispose() }
}

$manifest = Join-Path $root.FullName SHA256SUMS.txt
# One line per file, with a SHA-256 digest, two spaces, an ASCII relative path and LF.
$manifestLength = 0
foreach ($file in $files) { $manifestLength += 64 + 2 + $file.Length + 1 }
$bytes = Read-BoundedFile $manifest $manifestLength
$lines = foreach ($file in $files) {
    $path = Join-Path $root.FullName $file
    (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + $file
}
if ([Text.Encoding]::ASCII.GetString($bytes) -cne (($lines -join "`n") + "`n")) {
    throw 'Manifest does not match the installation payload, including Languages/.'
}

# A detached signature with a certificate chain should fit well inside 1 MiB.
$signature = Read-BoundedFile "$manifest.p7s" 1MB
Add-Type -AssemblyName System.Security.Cryptography.Pkcs
$sha256 = [Security.Cryptography.HashAlgorithmName]::SHA256
$content = [Security.Cryptography.Pkcs.ContentInfo]::new($bytes)
$cms = [Security.Cryptography.Pkcs.SignedCms]::new($content, $true)
$cms.Decode($signature)
# Trust is anchored by the independent certificate pin and Windows checks below.
$cms.CheckSignature($true)
if (!$cms.Detached -or $cms.SignerInfos.Count -ne 1 -or
    $cms.SignerInfos[0].DigestAlgorithm.Value -ne '2.16.840.1.101.3.4.2.1' -or
    $cms.SignerInfos[0].Certificate.GetCertHashString($sha256) -ne $PublisherSha256) {
    throw 'Expected one detached SHA-256 signature from the approved publisher.'
}

$publisher = $cms.SignerInfos[0].Certificate
if ($publisher.Subject -eq $publisher.Issuer -or $publisher.Subject -match 'SpaceClarity Development Test Only') {
    throw 'Development or self-issued signing certificate rejected.'
}

if (!$IsWindows) { throw 'Authenticode verification requires Windows.' }
foreach ($name in 'spaceclarity.exe', 'setup-guard.exe') {
    $sig = Get-AuthenticodeSignature -LiteralPath (Join-Path $root.FullName $name)
    if ($sig.Status -ne 'Valid' -or $sig.SignatureType -ne 'Authenticode' -or
        !$sig.TimeStamperCertificate -or $sig.SignerCertificate.GetCertHashString($sha256) -ne $PublisherSha256) {
        throw "Untrusted or missing publisher signature or timestamp on $name"
    }
}
'Verified the publisher, signed checksums and timestamped application and helper signatures.'
