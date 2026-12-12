#Requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$setupPath = (Get-Item -LiteralPath $Setup).FullName
if (Test-Path -LiteralPath $Destination) { throw 'Expected a fresh extraction directory.' }
$target = (New-Item -ItemType Directory -Path $Destination).FullName
$sevenZip = if ($IsWindows) {
    Join-Path $env:ProgramFiles '7-Zip/7z.exe'
} else {
    (Get-Command 7z -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
}
$rootFiles = @('demo-sample_report.axn2', 'ThirdParty.txt', 'SpaceClarity-Help.html', 'LICENSE', 'GPLv3.html')
$languageFiles = @('en.axn2', 'fr-CA.axn2', 'ru.axn2', 'vi.axn2', 'pt-BR.axn2', 'zh-CN.axn2', 'SpaceClarity-Translation-Guide.html')
$languages = @($languageFiles | ForEach-Object { Join-Path 'Languages' $_ })
$files = @('spaceclarity.exe') + $rootFiles + $languages
# NSIS can encode a root resource as either name or ./name. Extract only
# literal manifest entries. Setup, its plug-ins and its helper never execute here.
$members = $files + @($rootFiles | ForEach-Object { Join-Path '.' $_ })
& $sevenZip x -tNSIS -spd -y "-o$target" $setupPath @members | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the NSIS installation payload.' }
# The native helper is packed separately and runs only during setup and removal.
# Extract it alongside the other files for hashing and signing.
$guardMember = Join-Path '$PLUGINSDIR' 'setup-guard.exe'
& $sevenZip e -tNSIS -spd -y "-o$target" $setupPath $guardMember | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the native setup helper.' }
foreach ($name in $files + @('setup-guard.exe')) {
    $entry = Get-Item -LiteralPath (Join-Path $target $name) -Force
    if ($entry.PSIsContainer -or !$entry.Length -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Missing or invalid installation payload: $name"
    }
}
