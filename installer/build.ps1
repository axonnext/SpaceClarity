# SPDX-License-Identifier: GPL-3.0-only
[CmdletBinding()]
param(
    [string] $Executable = (Join-Path $PSScriptRoot '../target/release/spaceclarity.exe'),
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '../target/installer'),
    [string] $PayloadDirectory = (Join-Path $PSScriptRoot '..')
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

$command = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if ($command) {
    $compiler = $command.Source
} else {
    $compiler = Join-Path ${env:ProgramFiles(x86)} 'NSIS/makensis.exe'
    if (!(Test-Path -LiteralPath $compiler -PathType Leaf)) {
        throw 'Install NSIS 3.11 or later for Windows, or add its directory to PATH.'
    }
}

$dir = [IO.Directory]::CreateDirectory($OutputDirectory).FullName
$name = "SpaceClarity-$version-Windows-x64-Setup.exe"
$out = Join-Path $dir $name
$temp = Join-Path $dir ("SpaceClarity-build-" + [guid]::NewGuid() + ".exe")
try {
    $options = @(
        '/V3', "/DAPP_VERSION=$version", "/DAPP_EXE=$($exe.FullName)",
        "/DRESOURCE_DIR=$($resources.FullName)", "/DOUTPUT_FILE=$temp"
    )
    $compilerRoot = Split-Path -Parent $compiler
    if (Test-Path -LiteralPath (Join-Path $compilerRoot 'Stubs/lzma_solid-amd64-unicode') -PathType Leaf) {
        $options += '/DNATIVE_SETUP'
    }
    & $compiler @options (Join-Path $PSScriptRoot 'SpaceClarity.nsi')
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $temp -PathType Leaf)) {
        throw "NSIS failed to build $name."
    }
    Move-Item -LiteralPath $temp -Destination $out -Force
    Write-Output $out
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
}
