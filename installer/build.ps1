# SPDX-License-Identifier: GPL-3.0-only
[CmdletBinding()]
param(
    [string] $Executable = (Join-Path $PSScriptRoot '../target/release/spaceclarity.exe'),
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '../target/installer'),
    [string] $PayloadDirectory = (Join-Path $PSScriptRoot '..'),
    [string] $CompilerPath,
    [string] $SetupGuard,
    [version] $RequiredNsisSeries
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

function Assert-Amd64Image([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a regular x64 file at $Path."
    }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($item.FullName))
    try {
        $stream = $reader.BaseStream
        if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5a4d) { throw "Invalid PE image at $Path." }
        $stream.Position = 0x3c
        $offset = $reader.ReadUInt32()
        if ($offset -gt ($stream.Length - 26)) { throw "Invalid PE offset at $Path." }
        $stream.Position = $offset
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "Expected an AMD64 image at $Path."
        }
        $stream.Position = $offset + 24
        if ($reader.ReadUInt16() -ne 0x20b) { throw "Expected a PE32+ image at $Path." }
    } finally {
        $reader.Dispose()
    }
}

# Windows does not include the Visual C++ Redistributable. Both executables
# link the C runtime statically (.cargo/config.toml and the helper's rustc
# options), so reject any image that still imports a Visual C++ runtime DLL.
# Call after Assert-Amd64Image, which establishes a PE32+ image.
function Assert-StaticRuntime([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead((Get-Item -LiteralPath $Path -Force).FullName))
    try {
        $stream = $reader.BaseStream
        $stream.Position = 0x3c
        $header = [long]$reader.ReadUInt32()
        $stream.Position = $header + 6
        $sectionCount = $reader.ReadUInt16()
        $stream.Position = $header + 20
        $optionalSize = $reader.ReadUInt16()
        $optional = $header + 24
        if ($optionalSize -lt 128 -or $optional + $optionalSize + 40 * $sectionCount -gt $stream.Length) {
            throw "Invalid PE headers at $Path."
        }
        $sections = @()
        for ($index = 0; $index -lt $sectionCount; $index++) {
            $stream.Position = $optional + $optionalSize + 40 * $index + 8
            $virtualSize = [long]$reader.ReadUInt32()
            $virtualAddress = [long]$reader.ReadUInt32()
            $rawSize = [long]$reader.ReadUInt32()
            $rawPointer = [long]$reader.ReadUInt32()
            $sections += [pscustomobject]@{
                Address = $virtualAddress
                Size = [Math]::Max($virtualSize, $rawSize)
                Pointer = $rawPointer
            }
        }
        # Translate a relative virtual address into a file offset.
        $offsetOf = {
            param([long]$Rva)
            foreach ($section in $sections) {
                if ($Rva -ge $section.Address -and $Rva -lt $section.Address + $section.Size) {
                    return $Rva - $section.Address + $section.Pointer
                }
            }
            throw "Invalid import table at $Path."
        }
        $imports = [Collections.Generic.List[string]]::new()
        # PE32+ keeps the number of data directories at offset 108 and the
        # import directory, entry 1, at offset 120 of the optional header.
        $stream.Position = $optional + 108
        if ($reader.ReadUInt32() -gt 1) {
            $stream.Position = $optional + 120
            $table = [long]$reader.ReadUInt32()
            if ($table) {
                $descriptor = & $offsetOf $table
                $count = 0
                while ($true) {
                    if ($count -ge 4096) { throw "Invalid import table at $Path." }
                    # Each 20-byte descriptor holds the DLL name's address at
                    # offset 12. A zero name ends the table.
                    $stream.Position = $descriptor + 20 * $count + 12
                    $nameRva = [long]$reader.ReadUInt32()
                    if (!$nameRva) { break }
                    $stream.Position = & $offsetOf $nameRva
                    $name = [Text.StringBuilder]::new()
                    while ($true) {
                        $byte = $reader.ReadByte()
                        if ($byte -eq 0) { break }
                        if ($name.Length -ge 256) { throw "Invalid import name at $Path." }
                        [void]$name.Append([char]$byte)
                    }
                    $imports.Add($name.ToString())
                    $count++
                }
            }
        }
    } finally {
        $reader.Dispose()
    }
    $runtime = @($imports | Where-Object { $_ -match '^(vcruntime|msvcp|concrt|vccorlib)\d' })
    if ($runtime.Count) {
        throw "$Path imports $($runtime -join ', '). Link the C runtime statically (target-feature=+crt-static)."
    }
}

Assert-Amd64Image $exe.FullName
Assert-StaticRuntime $exe.FullName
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
        & rustc --edition=2024 --target x86_64-pc-windows-msvc -C opt-level=s -C panic=abort -C strip=symbols `
            -C target-feature=+crt-static (Join-Path $PSScriptRoot 'setup_guard.rs') -o $SetupGuard
        if ($LASTEXITCODE -ne 0) { throw 'Could not compile the native setup helper.' }
    }
    Assert-Amd64Image $SetupGuard
    Assert-StaticRuntime $SetupGuard
    $guardPath = (Get-Item -LiteralPath $SetupGuard).FullName
    $options = @(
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
