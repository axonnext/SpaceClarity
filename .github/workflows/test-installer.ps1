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
# Run the installed application as real standard users. An elevated runner alone
# cannot verify directory access for the people who will actually use the app.
function Test-UserData([pscredential]$Account, [ValidateSet('Fresh','Legacy','Installed','Removed')][string]$Phase, [Security.Principal.SecurityIdentifier]$PeerSid) {
    $check = {
        param([string]$Phase, [string]$PeerSid)
        $ErrorActionPreference = 'Stop'
        trap {
            [Console]::Error.WriteLine("[$Phase] $($_.Exception.Message)")
            [Console]::Error.WriteLine($_.InvocationInfo.PositionMessage)
            exit 1
        }
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        if ([Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
            throw 'Expected a standard user.'
        }
        $dir = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'SpaceClarity'
        $app = Join-Path $dir 'spaceclarity.exe'
        $data = Join-Path $dir ('Data\' + $identity.User.Value)
        $report = Join-Path $data 'ci-report.axn2'
        $profileDir = [Environment]::GetFolderPath('UserProfile')
        Write-Host "[$Phase] $($identity.Name), SID $($identity.User.Value), profile '$profileDir', USERPROFILE '$env:USERPROFILE'."
        $reference = Join-Path $profileDir 'ci-report.sha256'
        $desktop = [Environment]::GetFolderPath('DesktopDirectory', 'Create')
        $legacy = Join-Path $desktop 'spaceclarity'
        Write-Host "[$Phase] Checking Desktop '$desktop' and installed data '$data'."
        if ($Phase -in 'Fresh','Legacy') {
            if (Test-Path -LiteralPath $legacy) { throw 'The new account already has a Desktop data folder.' }
            if ($Phase -eq 'Legacy') {
                $acl = [Security.AccessControl.DirectorySecurity]::new()
                $acl.SetSecurityDescriptorSddlForm('D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)')
                $null = [IO.Directory]::CreateDirectory($legacy, $acl)
                $oldReport = Join-Path $legacy 'ci-previous.axn2'
                $sample = Join-Path $dir 'demo-sample_report.axn2'
                [IO.File]::WriteAllBytes($oldReport, [IO.File]::ReadAllBytes($sample))
                $previousHash = (Get-FileHash -LiteralPath $oldReport).Hash
            }
            & $app --scan-report ci-report.axn2 --demo | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --scan-report exited with code $LASTEXITCODE while saving '$report'." }
            if (!(Test-Path -LiteralPath $report -PathType Leaf)) {
                throw "SpaceClarity reported success but the report is missing at '$report'."
            }
            [IO.File]::WriteAllText($reference, (Get-FileHash -LiteralPath $report).Hash)
            if ($Phase -eq 'Legacy') {
                $moved = Join-Path $data 'ci-previous.axn2'
                if ((Get-FileHash -LiteralPath $moved).Hash -ne $previousHash) { throw 'Legacy report changed during migration.' }
            }
        }
        if (Test-Path -LiteralPath $legacy) { throw "Unexpected Desktop data folder after $Phase." }
        $dataRoot = Join-Path $dir 'Data'
        if ($identity.User.Value -notin @(Get-ChildItem -LiteralPath $dataRoot -Directory -Name)) {
            throw 'The account data folder is missing from the Data listing.'
        }
        if ($PeerSid) {
            $peerFile = Join-Path $dataRoot "$PeerSid\ci-report.axn2"
            try {
                [IO.File]::OpenRead($peerFile).Dispose()
                throw "An account could read another account's report."
            } catch [UnauthorizedAccessException] {
                # The installed Data folder is browsable; each account's records are private.
            }
        }
        if ((Get-FileHash -LiteralPath $report).Hash -ne [IO.File]::ReadAllText($reference)) {
            throw "Report contents changed after $Phase."
        }
        if ($Phase -eq 'Installed') {
            $testName = 'ci-write-' + [guid]::NewGuid().ToString('N') + '.axn2'
            & $app --scan-report $testName --demo | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --scan-report exited with code $LASTEXITCODE after reinstalling." }
            Remove-Item -LiteralPath (Join-Path $data $testName)
        }
        if ($Phase -ne 'Removed') {
            & $app --compare $report $report | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --compare exited with code $LASTEXITCODE while reopening '$report'." }
        }
    }
    # A credentialed Windows launch allows only 1,024 command-line characters.
    # Program Files lets the test account read the script while protecting it from changes.
    $checkName = "SpaceClarity-CI-{0}" -f [guid]::NewGuid()
    $checkFile = Join-Path $env:ProgramFiles "$checkName.ps1"
    $stdout = Join-Path $env:RUNNER_TEMP "$checkName.stdout.log"
    $stderr = Join-Path $env:RUNNER_TEMP "$checkName.stderr.log"
    $shell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    try {
        Set-Content -LiteralPath $checkFile -Value $check.ToString() -Encoding utf8BOM
        $arguments = @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'RemoteSigned',
            '-File', ('"{0}"' -f $checkFile), '-Phase', $Phase)
        if ($PeerSid) { $arguments += '-PeerSid', $PeerSid.Value }
        # Load the test account's environment as well as its registry profile.
        $process = Start-Process -FilePath $shell -Credential $Account -LoadUserProfile -UseNewEnvironment -PassThru -Wait `
            -RedirectStandardOutput $stdout -RedirectStandardError $stderr `
            -WorkingDirectory $env:SystemRoot -ArgumentList $arguments
        if ($process.ExitCode -ne 0) { throw "Standard-user check $Phase failed with exit code $($process.ExitCode)." }
    } finally {
        foreach ($log in $stdout, $stderr) {
            if (Test-Path -LiteralPath $log) {
                Get-Content -LiteralPath $log | ForEach-Object { Write-Host "[standard-user $Phase] $_" }
                Remove-Item -LiteralPath $log
            }
        }
        if (Test-Path -LiteralPath $checkFile) { Remove-Item -LiteralPath $checkFile }
    }
}

function Remove-TestInstallation {
    Run-Setup $uninstall
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while ((Test-Path -LiteralPath $uninstall) -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 250
    }
    foreach ($removed in @($registration, $shortcut, $uninstallShortcut, $desktopShortcut, $uninstall, $app) + @($assets | ForEach-Object { Join-Path $appDir $_ })) {
        if (Test-Path -LiteralPath $removed) { throw "Uninstaller left an owned entry: $removed" }
    }
}

$accounts = @{}
$created = @()
$peer = $null
try {
    foreach ($scenario in 'Fresh','Legacy') {
        $name = 'sc-ci-' + [guid]::NewGuid().ToString('N').Substring(0, 12)
        $password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'Az!9') -AsPlainText -Force
        $user = New-LocalUser -Name $name -Password $password
        $created += $user
        $usersGroup = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
        if ($user.SID.Value -notin (Get-LocalGroupMember -SID $usersGroup).SID.Value) {
            Add-LocalGroupMember -SID $usersGroup -Member $user
        }
        $accounts[$scenario] = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
        Test-UserData $accounts[$scenario] $scenario $peer
        $peer = $user.SID
    }
    $marker = Join-Path $appDir 'user-owned-ci-marker.txt'
    [IO.File]::WriteAllText($marker, 'preserve across repair and uninstall')
    Run-Setup $setupPath
    Test-UserData $accounts.Fresh Installed
    Remove-TestInstallation
    if (!(Test-Path -LiteralPath $marker)) { throw 'Uninstallation removed an unrelated file.' }
    Test-UserData $accounts.Fresh Removed
    Remove-Item -LiteralPath $marker
    # Setup must accept the retained Data folder at the original installation path.
    Run-Setup $setupPath
    foreach ($account in $accounts.Values) { Test-UserData $account Installed }
    Remove-TestInstallation
} finally {
    foreach ($user in $created) { Remove-LocalUser -SID $user.SID }
}
Write-Host 'PASS installation, standard-user storage, Desktop migration, repair, uninstallation and reinstallation'
