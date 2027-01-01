# SPDX-License-Identifier: GPL-3.0-only
[CmdletBinding()]
param(
    [string] $Executable = (Join-Path $PSScriptRoot '../target/release/spaceclarity.exe'),
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '../target/installer'),
    [string] $PayloadDirectory = (Join-Path $PSScriptRoot '..'),
    [string] $CompilerPath,
    [string] $SetupGuard,
    [version] $RequiredNsisSeries,
    # The identity of the build to package. Set SPACECLARITY_BUILD_ID before
    # building the application and pass the same value, or leave it set.
    [string] $BuildId = $env:SPACECLARITY_BUILD_ID
)

$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
$resources = Get-Item -LiteralPath $PayloadDirectory
if (!$resources.PSIsContainer) { throw "Expected a resource folder at $PayloadDirectory." }
$exe = Get-Item -LiteralPath $Executable
if ($exe.PSIsContainer -or !$exe.Length -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw "Expected a regular Windows executable at $Executable."
}
$cargo = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$') {
    throw 'Could not read the SpaceClarity version from Cargo.toml.'
}
$version = $Matches[1]
[xml] $manifest = Get-Content -LiteralPath (Join-Path $root 'assets/spaceclarity.manifest') -Raw
if ($manifest.assembly.assemblyIdentity.version -ne "$version.0") {
    throw 'The application manifest version differs from Cargo.toml.'
}
# Package only files from one build of this source, never a file left over
# from an earlier or failed build. Both executables record the build's
# identity, which this script reads without running either of them.
if ($BuildId -cnotmatch '\A[A-Za-z0-9._-]{1,100}\z') {
    throw 'Set SPACECLARITY_BUILD_ID to letters, digits, dots, underscores or hyphens before building SpaceClarity, then package with the same value.'
}
function Assert-ApplicationBuild([string]$Path) {
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    if ($info.ProductName -cne 'SpaceClarity' -or $info.OriginalFilename -cne 'spaceclarity.exe' -or
        $info.FileVersion -cne $version -or $info.ProductVersion -cne $version) {
        throw "$Path is not SpaceClarity $version. Build it again from this source."
    }
    if ($info.SpecialBuild -cne $BuildId) {
        throw "$Path comes from build '$($info.SpecialBuild)', not '$BuildId'. Build it again from this source."
    }
}
function Assert-HelperBuild([string]$Path) {
    $expected = [Text.Encoding]::ASCII.GetBytes("SPACECLARITY-BUILD:$BuildId`0")
    $bytes = [IO.File]::ReadAllBytes($Path)
    $found = $false
    for ($at = [Array]::IndexOf($bytes, $expected[0]); $at -ge 0 -and !$found; $at = [Array]::IndexOf($bytes, $expected[0], $at + 1)) {
        if ($at + $expected.Length -gt $bytes.Length) { break }
        $found = $true
        for ($i = 1; $i -lt $expected.Length; $i++) {
            if ($bytes[$at + $i] -ne $expected[$i]) { $found = $false; break }
        }
    }
    if (!$found) { throw "The setup helper at $Path doesn't come from build '$BuildId'. Build it again from this source." }
}

. (Join-Path $PSScriptRoot 'pe-image.ps1')

Assert-Amd64Image $exe.FullName
Assert-StaticRuntime $exe.FullName
Assert-ApplicationBuild $exe.FullName
if (!$CompilerPath) {
    $command = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($command) {
        $CompilerPath = $command.Source
    } else {
        $CompilerPath = Join-Path ${env:ProgramFiles(x86)} 'NSIS/makensis.exe'
    }
}
if (!(Test-Path -LiteralPath $CompilerPath -PathType Leaf)) {
    throw 'Install NSIS 3.12 or later with amd64-unicode support, or use .github/workflows/prepare-nsis.ps1.'
}
$compiler = (Get-Item -LiteralPath $CompilerPath).FullName
$compilerRoot = Split-Path -Parent $compiler
if ((Split-Path -Leaf $compilerRoot) -eq 'Bin') { $compilerRoot = Split-Path -Parent $compilerRoot }
$compilerVersion = (& $compiler /VERSION | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $compilerVersion -notmatch '^v?(\d+\.\d+)(?:\.\d+)*(?:-\d+)?$' -or
    [version]$Matches[1] -lt [version]'3.12') {
    throw "NSIS 3.12 or later is required. Found '$compilerVersion' at $compiler."
}
if ($RequiredNsisSeries -and [version]$Matches[1] -ne $RequiredNsisSeries) {
    throw "This build requires NSIS $RequiredNsisSeries. Found '$compilerVersion' at $compiler."
}
$components = @('Stubs/lzma_solid-amd64-unicode', 'Stubs/zlib-amd64-unicode')
foreach ($plugin in 'System', 'nsDialogs', 'nsExec', 'UserInfo') {
    $components += "Plugins/amd64-unicode/$plugin.dll"
}
foreach ($component in $components) {
    $inputFile = Join-Path $compilerRoot $component
    if (!(Test-Path -LiteralPath $inputFile -PathType Leaf)) {
        throw "Missing $component. Use .github/workflows/prepare-nsis.ps1 to prepare native x64 NSIS resources."
    }
    Assert-Amd64Image $inputFile
}
Write-Host "Building Windows x64 Setup with NSIS $compilerVersion, target amd64-unicode ($compiler)"
$dir = [IO.Directory]::CreateDirectory($OutputDirectory).FullName
$name = "SpaceClarity-$version-Windows-x64-Setup.exe"
$out = Join-Path $dir $name
$temp = Join-Path $dir ("SpaceClarity-build-" + [guid]::NewGuid() + ".exe")
$temporaryGuard = "$temp.guard.exe"
$originalNsisDir = $env:NSISDIR
try {
    $env:NSISDIR = $compilerRoot
    if (!$SetupGuard) {
        $SetupGuard = $temporaryGuard
        $originalBuildId = $env:SPACECLARITY_BUILD_ID
        try {
            $env:SPACECLARITY_BUILD_ID = $BuildId
            & rustc --edition=2024 --target x86_64-pc-windows-msvc -C opt-level=s -C panic=abort -C strip=symbols `
                -C target-feature=+crt-static (Join-Path $PSScriptRoot 'setup_guard.rs') -o $SetupGuard
            if ($LASTEXITCODE -ne 0) { throw 'Could not compile the native setup helper.' }
        } finally {
            $env:SPACECLARITY_BUILD_ID = $originalBuildId
        }
    }
    Assert-Amd64Image $SetupGuard
    Assert-StaticRuntime $SetupGuard
    Assert-HelperBuild $SetupGuard
    $guardPath = (Get-Item -LiteralPath $SetupGuard).FullName
    # Use the same order as the embedded manifest, including when a signed
    # executable is supplied by the release job.
    $definition = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'SpaceClarity.nsi') -Raw
    $entries = [regex]::Matches($definition, '(?m)^  !insertmacro \$\{action\} "(\.|Languages)" "([^"\\/]+)"\r?$')
    if ($entries.Count -ne 17) { throw 'The setup file list has changed. Check the verification manifest.' }
    $packageFiles = @($exe.FullName) + @(foreach ($item in $entries) {
        Join-Path $resources.FullName $item.Groups[1].Value $item.Groups[2].Value
    })
    [long]$bytes = 0
    $digests = foreach ($packageFile in $packageFiles) {
        $part = Get-Item -LiteralPath $packageFile
        if ($part.PSIsContainer -or !$part.Length -or ($part.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Invalid setup input $packageFile"
        }
        $bytes += $part.Length
        (Get-FileHash -LiteralPath $packageFile -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    # NSIS cuts off strings at 1,024 characters, so half of them go into a
    # second one.
    $half = [int][Math]::Ceiling($digests.Count / 2)
    $hashes = $digests[0..($half - 1)] -join ';'
    $hashes2 = $digests[$half..($digests.Count - 1)] -join ';'
    if ([Math]::Max($hashes.Length, $hashes2.Length) -ge 1024) { throw 'Too many digests for two strings.' }
    $options = @(
        "/DPAYLOAD_HASHES=$hashes", "/DPAYLOAD_HASHES_2=$hashes2", "/DPAYLOAD_BYTES=$bytes",
        '/V3', '/WX', "/DAPP_VERSION=$version", "/DAPP_EXE=$($exe.FullName)", "/DSETUP_GUARD=$guardPath",
        "/DRESOURCE_DIR=$($resources.FullName)", "/DOUTPUT_FILE=$temp"
    )
    & $compiler @options (Join-Path $PSScriptRoot 'SpaceClarity.nsi')
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $temp -PathType Leaf)) {
        throw "NSIS failed to build $name."
    }
    Assert-Amd64Image $temp
    Move-Item -LiteralPath $temp -Destination $out -Force
    Write-Output $out
} finally {
    $env:NSISDIR = $originalNsisDir
    foreach ($path in $temporaryGuard, $temp) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
}
