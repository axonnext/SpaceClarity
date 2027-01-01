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
$languageFiles = @('en.axn2', 'fr-CA.axn2', 'ru.axn2', 'vi.axn2', 'pt-BR.axn2', 'zh-CN.axn2', 'de.axn2', 'es.axn2', 'ja.axn2', 'ko.axn2', 'tr.axn2', 'SpaceClarity-Translation-Guide.html')
$languages = @($languageFiles | ForEach-Object { Join-Path 'Languages' $_ })
$files = @('spaceclarity.exe') + $rootFiles + $languages
# Extract only literal names from the staging area, without running Setup,
# the helper or any plug-in. Flatten each group into its own known directory
# instead of allowing the archive to choose the paths written to disk.
$payload = Join-Path '$PLUGINSDIR' 'payload'
$members = @(
    Join-Path '$PLUGINSDIR' 'setup-guard.exe'
    Join-Path $payload 'spaceclarity.exe'
    foreach ($name in $rootFiles) {
        # NSIS may retain the explicit current-directory component.
        Join-Path $payload '.' $name
        Join-Path $payload $name
    }
)
& $sevenZip e -tNSIS -spd -ssc -r- -y "-o$target" $setupPath @members | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the application, resources and setup helper.' }
$languageTarget = (New-Item -ItemType Directory -Path (Join-Path $target 'Languages')).FullName
$members = @($languages | ForEach-Object { Join-Path $payload $_ })
& $sevenZip e -tNSIS -spd -ssc -r- -y "-o$languageTarget" $setupPath @members | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'Could not extract the bundled languages and translation guide.' }
if (@(Get-ChildItem -LiteralPath $target -Force).Count -ne ($rootFiles.Count + 3) -or
    @(Get-ChildItem -LiteralPath $languageTarget -Force).Count -ne $languageFiles.Count) {
    throw 'Unexpected installation payload contents.'
}
foreach ($name in $files + @('setup-guard.exe')) {
    $entry = Get-Item -LiteralPath (Join-Path $target $name) -Force
    if ($entry.PSIsContainer -or !$entry.Length -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Missing or invalid installation payload: $name"
    }
}
