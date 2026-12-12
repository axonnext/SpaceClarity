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
$appDir = Join-Path $env:ProgramFiles 'SpaceClarity'
$dataRoot = Join-Path $appDir 'Data'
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
function Assert-ReinstallBlocked([string]$Reason) {
    $process = Start-Process -FilePath $setupPath -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 1 -or (Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $app)) {
        throw "Setup failed to reject $Reason before writing program files."
    }
}
# Windows records every profile folder for the whole PC.
function Get-ProfileFolder([Security.Principal.SecurityIdentifier]$Sid) {
    (Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$($Sid.Value)").ProfileImagePath
}
# A Data folder kept from 0.14.6 to 0.14.8 lets signed-in accounts list it,
# but no account may add a folder after Setup has checked it.
function Assert-DataLocked {
    $acl = Get-Acl -LiteralPath $dataRoot
    $rules = @($acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) | ForEach-Object {
        '{0}|{1}|{2}|{3}|{4}' -f $_.IdentityReference.Value, [int]$_.FileSystemRights, $_.InheritanceFlags, $_.AccessControlType, $_.IsInherited
    } | Sort-Object)
    $expected = @(
        'S-1-5-11|1179817|None|Allow|False',
        'S-1-5-18|2032127|ContainerInherit, ObjectInherit|Allow|False',
        'S-1-5-32-544|2032127|ContainerInherit, ObjectInherit|Allow|False'
    ) | Sort-Object
    if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ne 'S-1-5-32-544' -or
        !$acl.AreAccessRulesProtected -or ($rules -join ';') -cne ($expected -join ';')) {
        throw "Setup did not stop accounts from adding folders to Data: $($acl.Sddl)"
    }
}
# Leaving the interactive directory page must be read-only.
$env:SPACECLARITY_SETUP_DEST = $appDir
try {
    & (Join-Path $payload 'setup-guard.exe') Verify | Out-Host
    if ($LASTEXITCODE -ne 0 -or (Test-Path -LiteralPath $appDir)) {
        throw 'Directory verification failed or created the program folder before installation.'
    }
} finally {
    Remove-Item Env:SPACECLARITY_SETUP_DEST -ErrorAction SilentlyContinue
}
Run-Setup $setupPath
if (Test-Path -LiteralPath (Join-Path $appDir 'setup-guard.exe')) { throw 'The setup helper should not be installed.' }
if (Test-Path -LiteralPath $dataRoot) { throw 'Setup created a shared Data folder.' }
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
function Test-UserData([pscredential]$Account, [ValidateSet('Profile','Fresh','Legacy','Seed','Upgrade','Occupied','Recovered','Installed','Unloaded','Removed')][string]$Phase, [Security.Principal.SecurityIdentifier]$PeerSid) {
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
        if ($Phase -eq 'Profile') {
            # Loading the profile for this launch creates it.
            exit 0
        }
        $dir = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'SpaceClarity'
        $app = Join-Path $dir 'spaceclarity.exe'
        $oldRoot = Join-Path $dir 'Data'
        $sid = $identity.User.Value
        # SpaceClarity finds the profile through the record Windows keeps for
        # the whole PC, so a launch without the loaded profile uses the same folder.
        function Get-DataFolder([string]$Account) {
            $record = Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$Account"
            Join-Path $record.ProfileImagePath 'AppData\Local\SpaceClarity'
        }
        $data = Get-DataFolder $sid
        if ($Phase -eq 'Unloaded') {
            # Started like runas /noprofile, without the account's registry hive.
            # Skip profile folders. The account's existing data folder must hold the report.
            $testName = 'ci-unloaded-' + [guid]::NewGuid().ToString('N') + '.axn2'
            & $app --scan-report $testName --demo | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --scan-report exited with code $LASTEXITCODE without a loaded profile." }
            $saved = Join-Path $data $testName
            if (!(Test-Path -LiteralPath $saved -PathType Leaf)) { throw "Missing saved report at '$saved'." }
            Remove-Item -LiteralPath $saved
            exit 0
        }
        $local = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'SpaceClarity'
        if ($local -ne $data) { throw "The data folder '$data' is not '$local'." }
        if ($Phase -eq 'Seed') {
            # Recreate the account folder that 0.14.6 to 0.14.8 made under Data.
            $acl = [Security.AccessControl.DirectorySecurity]::new()
            $acl.SetSecurityDescriptorSddlForm('D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)')
            $old = [IO.Directory]::CreateDirectory((Join-Path $oldRoot $sid), $acl).FullName
            [IO.File]::WriteAllBytes((Join-Path $old 'ci-previous.axn2'), [IO.File]::ReadAllBytes((Join-Path $dir 'demo-sample_report.axn2')))
            [IO.File]::WriteAllText((Join-Path $old 'ci-copy.txt'), 'text copy')
            [IO.File]::WriteAllBytes((Join-Path $old 'ci-card.png'), [byte[]](137, 80, 78, 71, 13, 10, 26, 10))
            exit 0
        }
        $profileDir = [Environment]::GetFolderPath('UserProfile')
        Write-Host "[$Phase] $($identity.Name), SID $sid, profile '$profileDir', USERPROFILE '$env:USERPROFILE'."
        $reference = Join-Path $profileDir 'ci-report.sha256'
        $desktop = [Environment]::GetFolderPath('DesktopDirectory', 'Create')
        $legacy = Join-Path $desktop 'spaceclarity'
        Write-Host "[$Phase] Checking Desktop '$desktop' and account data in '$data'."
        $first = $Phase -in 'Fresh','Legacy','Upgrade','Occupied','Recovered'
        if ($first) {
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
            if ($Phase -eq 'Upgrade') {
                if (!(Test-Path -LiteralPath (Join-Path $oldRoot "$sid\ci-previous.axn2"))) {
                    throw 'The old account folder is missing before the first launch.'
                }
                $probe = Join-Path $oldRoot ('ci-' + [guid]::NewGuid().ToString('N'))
                try {
                    $null = [IO.Directory]::CreateDirectory($probe)
                    throw 'A standard account could still add a folder to Data.'
                } catch [UnauthorizedAccessException] {
                    # Setup has locked the Data folder kept from the earlier version.
                }
            }
            if ($Phase -eq 'Recovered') {
                # Follow the advice for a folder that isn't private to the account.
                Rename-Item -LiteralPath $data -NewName 'SpaceClarity-old'
            }
            & $app --scan-report ci-report.axn2 --demo | Out-Host
            if ($Phase -eq 'Occupied') {
                # An administrator created the folder. SpaceClarity must neither use nor repair it.
                if ($LASTEXITCODE -eq 0 -or (Test-Path -LiteralPath (Join-Path $data 'ci-report.axn2'))) {
                    throw 'SpaceClarity saved a report in a folder that the account does not own.'
                }
                exit 0
            }
            if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --scan-report exited with code $LASTEXITCODE." }
        }
        if (Test-Path -LiteralPath $legacy) { throw "Unexpected Desktop data folder after $Phase." }
        $report = Join-Path $data 'ci-report.axn2'
        if (!(Test-Path -LiteralPath $report -PathType Leaf)) { throw "Missing saved report at '$report'." }
        if ($first) {
            # Only the account, through OWNER RIGHTS, and Windows itself have access.
            $acl = Get-Acl -LiteralPath $data
            $rules = @($acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) | ForEach-Object {
                '{0}|{1}|{2}|{3}' -f $_.IdentityReference.Value, [int]$_.FileSystemRights, $_.AccessControlType, $_.IsInherited
            } | Sort-Object)
            if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $sid -or !$acl.AreAccessRulesProtected -or
                ($rules -join ';') -cne 'S-1-3-4|2032127|Allow|False;S-1-5-18|2032127|Allow|False') {
                throw "The data folder is not private to the account: $($acl.Sddl)"
            }
            [IO.File]::WriteAllText($reference, (Get-FileHash -LiteralPath $report).Hash)
        }
        if ($Phase -eq 'Legacy') {
            $moved = Join-Path $data 'ci-previous.axn2'
            if ((Get-FileHash -LiteralPath $moved).Hash -ne $previousHash) { throw 'Legacy report changed during migration.' }
        }
        if ($Phase -eq 'Upgrade') {
            $sample = (Get-FileHash -LiteralPath (Join-Path $dir 'demo-sample_report.axn2')).Hash
            if ((Get-FileHash -LiteralPath (Join-Path $data 'ci-previous.axn2')).Hash -ne $sample -or
                [IO.File]::ReadAllText((Join-Path $data 'ci-copy.txt')) -cne 'text copy' -or
                ([IO.File]::ReadAllBytes((Join-Path $data 'ci-card.png')) -join ',') -ne '137,80,78,71,13,10,26,10') {
                throw 'A file from the old account folder is missing or changed.'
            }
            if (Test-Path -LiteralPath (Join-Path $oldRoot $sid)) { throw 'The emptied account folder is still in Data.' }
        }
        if ($PeerSid) {
            $peerFile = Join-Path (Get-DataFolder $PeerSid) 'ci-report.axn2'
            try {
                [IO.File]::OpenRead($peerFile).Dispose()
                throw "An account could read another account's report."
            } catch [UnauthorizedAccessException] {
                # Each account's profile, including its data folder, is private.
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
        # Load the test account's environment and, except when testing a launch
        # without it, the account's registry profile.
        $process = Start-Process -FilePath $shell -Credential $Account -LoadUserProfile:($Phase -ne 'Unloaded') -UseNewEnvironment -PassThru -Wait `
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
    foreach ($scenario in 'Fresh','Legacy','Upgrade','Occupied') {
        $name = 'sc-ci-' + [guid]::NewGuid().ToString('N').Substring(0, 12)
        $password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'Az!9') -AsPlainText -Force
        $user = New-LocalUser -Name $name -Password $password
        $created += $user
        $usersGroup = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
        if ($user.SID.Value -notin (Get-LocalGroupMember -SID $usersGroup).SID.Value) {
            Add-LocalGroupMember -SID $usersGroup -Member $user
        }
        $accounts[$scenario] = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
        if ($scenario -eq 'Upgrade') {
            # Recreate the Data folder that Setup made in 0.14.6 to 0.14.8, where
            # every signed-in account could add a folder, and an account folder in it.
            $null = New-Item -ItemType Directory -Path $dataRoot
            $acl = Get-Acl -LiteralPath $dataRoot
            $acl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;0x1200ad;;;AU)', 'Owner, Group, Access')
            Set-Acl -LiteralPath $dataRoot -AclObject $acl
            $null = New-Item -ItemType File -Path (Join-Path $dataRoot '.spaceclarity-data-v1')
            Test-UserData $accounts.Upgrade Seed
            Run-Setup $setupPath
            Assert-DataLocked
        }
        if ($scenario -eq 'Occupied') {
            # An administrator creates the account's data folder before its first launch.
            Test-UserData $accounts.Occupied Profile
            $occupied = Join-Path (Get-ProfileFolder $user.SID) 'AppData\Local\SpaceClarity'
            $null = New-Item -ItemType Directory -Path $occupied
            $sentinel = Join-Path $occupied 'leave-alone.txt'
            [IO.File]::WriteAllText($sentinel, 'unrelated')
            $originalAcl = (Get-Acl -LiteralPath $occupied).Sddl
        }
        Test-UserData $accounts[$scenario] $scenario $peer
        if ($scenario -eq 'Fresh') {
            # A launch without the profile must still use the account's data folder.
            # Wait for Windows to unload the hive that the first launch loaded.
            $hive = 'Registry::HKEY_USERS\' + $user.SID.Value
            $deadline = [DateTime]::UtcNow.AddSeconds(60)
            while ((Test-Path -LiteralPath $hive) -and [DateTime]::UtcNow -lt $deadline) {
                Start-Sleep -Milliseconds 500
            }
            if (Test-Path -LiteralPath $hive) {
                Write-Warning "The registry hive of $name is still loaded during the launch without a profile."
            }
            Test-UserData $accounts.Fresh Unloaded
        }
        if ($scenario -eq 'Occupied') {
            if ([IO.File]::ReadAllText($sentinel) -cne 'unrelated' -or
                (Get-Acl -LiteralPath $occupied).Sddl -cne $originalAcl -or
                @(Get-ChildItem -Force -LiteralPath $occupied).Count -ne 1) {
                throw 'The occupied folder was changed.'
            }
            Test-UserData $accounts.Occupied Recovered $peer
            $renamed = Join-Path (Split-Path -LiteralPath $occupied) 'SpaceClarity-old'
            if ([IO.File]::ReadAllText((Join-Path $renamed 'leave-alone.txt')) -cne 'unrelated') {
                throw 'The renamed folder lost its contents.'
            }
        }
        $peer = $user.SID
    }
    $marker = Join-Path $appDir 'user-owned-ci-marker.txt'
    [IO.File]::WriteAllText($marker, 'preserve across repair and uninstall')
    $dictionary = Join-Path $appDir 'Languages/zz-CI.axn2'
    $english = [IO.File]::ReadAllText((Join-Path $appDir 'Languages/en.axn2'))
    [IO.File]::WriteAllText($dictionary, $english.Replace('code: "en"', 'code: "zz-CI"').Replace('name: "English"', 'name: "CI"'))
    $dictionaryHash = (Get-FileHash -LiteralPath $dictionary).Hash
    Remove-Item -LiteralPath $desktopShortcut
    Run-Setup $setupPath
    if (Test-Path -LiteralPath $desktopShortcut) { throw 'Repair recreated a removed desktop shortcut.' }
    Assert-DataLocked
    Test-UserData $accounts.Fresh Installed
    Remove-TestInstallation
    if (!(Test-Path -LiteralPath $marker)) { throw 'Uninstallation removed an unrelated file.' }
    Test-UserData $accounts.Fresh Removed
    Test-UserData $accounts.Upgrade Removed
    Assert-ReinstallBlocked 'an unexpected top-level file'
    Remove-Item -LiteralPath $marker
    $unexpected = Join-Path $appDir 'Languages/unrelated.txt'
    [IO.File]::WriteAllText($unexpected, 'keep')
    Assert-ReinstallBlocked 'an unrelated file in Languages'
    Remove-Item -LiteralPath $unexpected
    $conflict = Join-Path $appDir 'Languages/en.axn2'
    [IO.File]::WriteAllText($conflict, 'keep')
    Assert-ReinstallBlocked 'a dictionary that would be overwritten'
    if ([IO.File]::ReadAllText($conflict) -ne 'keep') { throw 'Setup overwrote a conflicting dictionary.' }
    Remove-Item -LiteralPath $conflict
    # Retain extra dictionaries and the kept Data folder across both uninstall cycles.
    Run-Setup $setupPath
    if ((Get-FileHash -LiteralPath $dictionary).Hash -ne $dictionaryHash) { throw 'Setup changed a custom dictionary.' }
    Assert-DataLocked
    foreach ($account in $accounts.Values) { Test-UserData $account Installed }
    Remove-TestInstallation
    if ((Get-FileHash -LiteralPath $dictionary).Hash -ne $dictionaryHash) { throw 'Uninstall changed a custom dictionary.' }
} finally {
    foreach ($user in $created) { Remove-LocalUser -SID $user.SID }
}
Write-Host 'PASS installation without a shared Data folder, private storage in each profile, launch without a loaded profile, move and lock of a 0.14.8 Data folder, an account data folder created by another owner, Desktop migration, repair, shortcut and language preservation, uninstallation and reinstallation'
