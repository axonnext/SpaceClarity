#Requires -Version 7.0
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$PayloadDirectory,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Run installer smoke tests on a disposable GitHub-hosted Windows runner.'
}
$payload = (Resolve-Path -LiteralPath $PayloadDirectory).Path
$setupPath = (Resolve-Path -LiteralPath $Setup).Path
$admin = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$admin.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or ![Environment]::Is64BitProcess) {
    throw 'The machine-wide installer requires a 64-bit elevated test process.'
}
function Test-InstallDirectoryRights([string]$HelperPath) {
    # Exercise the production policy with synthetic ACEs. Never alter a drive's permissions.
    $ast = [Management.Automation.Language.Parser]::ParseFile($HelperPath, [ref]$null, [ref]$null)
    $policy = $ast.Find({
        param($node)
        $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Get-UnsafeDirectoryRights'
    }, $true)
    if (!$policy) { throw 'The installer directory permission policy is missing.' }
    . ([scriptblock]::Create($policy.Extent.Text))
    $masks = @(
        (Get-UnsafeDirectoryRights $true $false)
        (Get-UnsafeDirectoryRights $false $false)
        (Get-UnsafeDirectoryRights $false $true)
    )
    # Expected rejection by role: Windows volume root, regular ancestor, application directory.
    $cases = @(
        @('ReadAndExecute',             $false, $false, $false),
        @('CreateFiles',                $false, $false, $true),
        @('CreateDirectories',          $false, $false, $true),
        @('WriteAttributes',            $false, $true,  $true),
        @('WriteExtendedAttributes',    $false, $true,  $true),
        @('Delete',                     $false, $true,  $true),
        @('DeleteSubdirectoriesAndFiles', $true,  $true,  $true),
        @('ChangePermissions',           $true,  $true,  $true),
        @('TakeOwnership',               $true,  $true,  $true)
    )
    foreach ($case in $cases) {
        $rights = [int64]([Security.AccessControl.FileSystemRights]$case[0])
        for ($i = 0; $i -lt $masks.Count; $i++) {
            if ([bool]($masks[$i] -band $rights) -ne $case[$i + 1]) {
                throw "Unexpected installer permission decision for $($case[0]) in directory role $i."
            }
        }
    }
    Write-Host 'PASS volume-root, ancestor and application directory permission checks'
}
Test-InstallDirectoryRights (Join-Path $PSScriptRoot '../../installer/prepare-install-dir.ps1')
$appDir = Join-Path $env:ProgramFiles 'SpaceClarity'
$programs = [Environment]::GetFolderPath('CommonPrograms')
$commonDesktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
$shortcut = Join-Path $programs 'SpaceClarity/SpaceClarity.lnk'
$uninstallShortcut = Join-Path $programs 'SpaceClarity/Uninstall SpaceClarity.lnk'
$desktopShortcut = Join-Path $commonDesktop 'SpaceClarity.lnk'
$registration = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SpaceClarity'
foreach ($entry in @($appDir, $registration, $shortcut, $uninstallShortcut, $desktopShortcut)) {
    if (Test-Path -LiteralPath $entry) { throw "Expected a clean runner but found an existing entry: $entry" }
}
function Run-Setup([string]$Path) {
    $process = Start-Process -FilePath $Path -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 0) { throw "$Path exited with code $($process.ExitCode)." }
}
Run-Setup $setupPath
$app = Join-Path $appDir 'spaceclarity.exe'
$uninstall = Join-Path $appDir 'Uninstall.exe'
$entry = Get-ItemProperty -LiteralPath $registration
if ($entry.DisplayVersion -ne $Version -or $entry.InstallLocation.TrimEnd('\') -ne $appDir -or
    !(Test-Path -LiteralPath $uninstall -PathType Leaf)) {
    throw 'Missing or incorrect installed application, shortcut or uninstall registration.'
}
$links = @{
    $shortcut = $app
    $uninstallShortcut = $uninstall
    $desktopShortcut = $app
}
$shell = New-Object -ComObject WScript.Shell
foreach ($path in $links.Keys) {
    if (!(Test-Path -LiteralPath $path -PathType Leaf) -or $shell.CreateShortcut($path).TargetPath -ne $links[$path]) {
        throw "Missing or incorrect all-users shortcut: $path"
    }
}

$assets = @('demo-sample_report.axn2', 'ThirdParty.txt', 'SpaceClarity-Help.html', 'LICENSE', 'GPLv3.html',
    'Languages/en.axn2', 'Languages/fr-CA.axn2', 'Languages/ru.axn2', 'Languages/vi.axn2',
    'Languages/pt-BR.axn2', 'Languages/zh-CN.axn2', 'Languages/SpaceClarity-Translation-Guide.html')
foreach ($name in @('spaceclarity.exe') + $assets) {
    $source = Join-Path $payload $name
    $installed = Join-Path $appDir $name
    if ((Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
        throw "Installed file differs from the build: $name"
    }
}
$reportedVersion = & $app --version | Out-String
if ($LASTEXITCODE -ne 0 -or $reportedVersion.Trim() -ne "SpaceClarity $Version") {
    throw "Installed application returned an unexpected version: $reportedVersion"
}
$reportName = "ci-$([guid]::NewGuid()).axn2"
$desktop = [Environment]::GetFolderPath('DesktopDirectory', 'DoNotVerify')
$report = Join-Path $desktop "spaceclarity/$reportName"
& $app --scan-report $reportName --demo | Out-Host
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $report -PathType Leaf)) {
    throw 'The installed application did not save its demo report in the user data folder.'
}
& $app --compare $report $report | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'The installed application could not reopen the saved report.' }
$reportHash = (Get-FileHash -LiteralPath $report).Hash
$marker = Join-Path $appDir 'user-owned-ci-marker.txt'
[IO.File]::WriteAllText($marker, 'preserve across reinstall and uninstall')
Run-Setup $setupPath
if ((Get-FileHash -LiteralPath $report).Hash -ne $reportHash -or !(Test-Path -LiteralPath $marker)) {
    throw 'Reinstallation removed or changed user files.'
}
Run-Setup $uninstall
$deadline = [DateTime]::UtcNow.AddSeconds(30)
while ((Test-Path -LiteralPath $uninstall) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 250 }
foreach ($removed in @($registration, $shortcut, $uninstallShortcut, $desktopShortcut, $uninstall, $app) + @($assets | ForEach-Object { Join-Path $appDir $_ })) {
    if (Test-Path -LiteralPath $removed) { throw "Uninstaller left an owned entry: $removed" }
}
if ((Get-FileHash -LiteralPath $report).Hash -ne $reportHash -or !(Test-Path -LiteralPath $marker)) {
    throw 'Uninstallation removed or changed user files.'
}
Remove-Item -LiteralPath $report, $marker
Write-Host 'PASS installation, installed payload, version, report, reinstall and uninstall'
