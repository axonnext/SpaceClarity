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
$helpShortcut = Join-Path $programs 'SpaceClarity/SpaceClarity Help.lnk'
$desktopShortcut = Join-Path $commonDesktop 'SpaceClarity.lnk'
$registration = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\SpaceClarity'
$shortcutPaths = @($shortcut, $uninstallShortcut, $helpShortcut, $desktopShortcut)
foreach ($entry in @($appDir, $registration) + $shortcutPaths) {
    if (Test-Path -LiteralPath $entry) { throw "Expected a clean runner but found an existing entry: $entry" }
}
# The final line claims only what this run established. A case whose
# precondition couldn't be met is reported as inconclusive instead.
$script:inconclusive = @()
$cases = @('installation without a shared Data folder', 'protected installed files', 'private storage in each profile',
    'the profile folder with Local AppData moved elsewhere', 'launch without a loaded profile', 'move and lock of a 0.14.8 Data folder', 'a recorded alternate account folder and its settings',
    'an unchanged earlier installation after a refused or failed update', 'one Setup at a time',
    'an account data folder created by another owner', 'Desktop migration', 'repair',
    'read-only verification of installed files', 'shortcut restoration without reinstalling',
    'repair of a program that Windows cannot read', 'an interrupted update and its removal', 'a temporary folder behind a junction',
    'the required desktop shortcut and Start menu Help shortcut',
    'refusal of unprotected kept items and reused folders', 'shortcut ownership', 'shortcut and language preservation',
    'uninstallation and reinstallation', 'a held uninstaller and a registration that cannot be removed',
    'a copy that Windows no longer lists')
function Get-Summary([string[]]$Inconclusive) {
    'PASS ' + (@($cases | Where-Object { $_ -notin $Inconclusive }) -join ', ')
    foreach ($case in $Inconclusive) { "INCONCLUSIVE $case. Its precondition could not be established on this runner." }
}
# A run that couldn't establish a precondition must never print a full pass.
if ((Get-Summary @('launch without a loaded profile'))[0] -match 'without a loaded profile') {
    throw 'The summary would claim a case that did not run.'
}
function Run-Setup([string]$Path) {
    $process = Start-Process -FilePath $Path -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 0) { throw "$Path exited with code $($process.ExitCode)." }
}
# The uninstaller copies itself to the temporary folder and runs the copy,
# which may stop. Wait for the copy too, whatever its result.
function Invoke-Uninstaller {
    $process = Start-Process -FilePath $uninstall -ArgumentList '/S' -PassThru
    $process.WaitForExit()
    Get-CimInstance Win32_Process -Filter "ParentProcessId=$($process.Id)" |
        ForEach-Object { Wait-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
    Wait-SetupLock $false
}
function Assert-ReinstallBlocked([string]$Reason) {
    $process = Start-Process -FilePath $setupPath -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 1 -or (Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $app)) {
        throw "Setup failed to reject $Reason before writing program files."
    }
}
function Assert-RepairBlocked([string]$Reason) {
    $process = Start-Process -FilePath $setupPath -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 1 -or !(Test-Path -LiteralPath $registration) -or !(Test-Path -LiteralPath $app)) {
        throw "Setup failed to refuse an update with $Reason."
    }
}
# Change only the DACL of Setup's existing 64-bit uninstall entry.
function Open-RegistrationForPermissions {
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', 'Registry64')
    try {
        $path = $registration.Substring('HKLM:\'.Length)
        $rights = [Security.AccessControl.RegistryRights]'ReadPermissions, ChangePermissions'
        $key = $hive.OpenSubKey($path, [Microsoft.Win32.RegistryKeyPermissionCheck]::ReadWriteSubTree, $rights)
        if ($null -eq $key) { throw "Missing 64-bit uninstall registration: $registration" }
        return $key
    } finally {
        $hive.Dispose()
    }
}
# Replace only the permissions, never the owner.
function Set-Dacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, 'Access')
    Set-Acl -LiteralPath $Path -AclObject $acl
}
# Every installed file belongs to Administrators. Only administrators and
# Windows may change it, every user may read and run it, and it no longer
# depends on what its folder passes on.
function Assert-InstalledFilesProtected {
    $expected = @(
        'S-1-3-4|131072|Allow|False',
        'S-1-5-18|2032127|Allow|False',
        'S-1-5-32-544|2032127|Allow|False',
        'S-1-5-32-545|1179817|Allow|False'
    ) | Sort-Object
    foreach ($name in @('spaceclarity.exe', 'uninstall.exe') + $assets) {
        $acl = Get-Acl -LiteralPath (Join-Path $appDir $name)
        $rules = @($acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) | ForEach-Object {
            '{0}|{1}|{2}|{3}' -f $_.IdentityReference.Value, [int]$_.FileSystemRights, $_.AccessControlType, $_.IsInherited
        } | Sort-Object)
        if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ne 'S-1-5-32-544' -or
            !$acl.AreAccessRulesProtected -or ($rules -join ';') -cne ($expected -join ';')) {
            throw "Setup did not protect the installed file $name : $($acl.Sddl)"
        }
    }
}
# Everything an update that stops must leave as it was: registration, the
# installed files and their permissions, and the folders' permissions.
function Get-InstallState([switch]$Maintenance, [switch]$RestoringLinks) {
    $lines = @()
    if (Test-Path -LiteralPath $registration) {
        $entry = Get-ItemProperty -LiteralPath $registration
        foreach ($name in 'DisplayName', 'DisplayVersion', 'InstallLocation', 'UninstallString', 'QuietUninstallString') {
            $lines += '{0}={1}' -f $name, $entry.$name
        }
        if (!$RestoringLinks) {
            foreach ($name in 'ShortcutDesktop', 'ShortcutStartMenu', 'ShortcutUninstall', 'ShortcutHelp') {
                $lines += '{0}={1}' -f $name, $entry.$name
            }
        }
    } elseif (!$Maintenance) {
        throw 'The uninstall registration disappeared.'
    }
    $paths = @(@('spaceclarity.exe', 'Uninstall.exe') + $assets | ForEach-Object { Join-Path $appDir $_ })
    if (!$RestoringLinks) { $paths += $shortcutPaths }
    foreach ($path in $paths) {
        if ($Maintenance -and !(Test-Path -LiteralPath $path)) {
            $lines += "$path=missing"
            continue
        }
        $lines += '{0}={1}|{2}' -f $path, (Get-FileHash -LiteralPath $path).Hash, (Get-Acl -LiteralPath $path).Sddl
        if ($Maintenance) {
            # A fresh copy of the same bytes is still a write.
            $file = Get-Item -LiteralPath $path
            $lines += '{0}|{1}' -f $file.CreationTimeUtc.Ticks, $file.LastWriteTimeUtc.Ticks
        }
    }
    foreach ($folder in $appDir, (Join-Path $appDir 'Languages'), $dataRoot) {
        if (Test-Path -LiteralPath $folder) { $lines += '{0}={1}' -f $folder, (Get-Acl -LiteralPath $folder).Sddl }
    }
    $lines -join "`n"
}
# Only a successful link restoration may change shortcuts and their ownership records.
function Assert-Maintenance([ValidateSet('/VERIFY', '/RESTORELINKS')][string]$Action, [int]$Expected) {
    $restoring = $Action -eq '/RESTORELINKS' -and $Expected -eq 0
    $snapshot = Get-InstallState -Maintenance -RestoringLinks:$restoring
    $process = Start-Process -FilePath $setupPath -ArgumentList '/S', $Action -PassThru -Wait
    if ($process.ExitCode -ne $Expected) {
        throw "$Action returned $($process.ExitCode), expected $Expected."
    }
    if ((Get-InstallState -Maintenance -RestoringLinks:$restoring) -cne $snapshot) {
        throw "$Action changed files, permissions or registration outside the requested operation."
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
$helpFile = Join-Path $appDir 'SpaceClarity-Help.html'
$entry = Get-ItemProperty -LiteralPath $registration
if ($entry.DisplayVersion -ne $Version -or $entry.InstallLocation.TrimEnd('\') -ne $appDir -or
    !(Test-Path -LiteralPath $uninstall -PathType Leaf)) {
    throw 'Missing or incorrect installed application, shortcut or uninstall registration.'
}
$links = @{
    $shortcut = $app
    $uninstallShortcut = $uninstall
    $helpShortcut = $helpFile
    $desktopShortcut = $app
}
$shell = New-Object -ComObject WScript.Shell
function Assert-AllShortcuts {
    foreach ($path in $links.Keys) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf) -or $shell.CreateShortcut($path).TargetPath -ne $links[$path]) {
            throw "Missing or incorrect all-users shortcut: $path"
        }
    }
    Assert-ShortcutRecords 1 1 1 1
}
# Setup records each shortcut it made, so removal never goes by name alone.
function Assert-ShortcutRecords([int]$Desktop, [int]$StartMenu, [int]$Uninstaller, [int]$Help) {
    $entry = Get-ItemProperty -LiteralPath $registration
    $actual = $entry.ShortcutDesktop, $entry.ShortcutStartMenu, $entry.ShortcutUninstall, $entry.ShortcutHelp
    $expected = $Desktop, $StartMenu, $Uninstaller, $Help
    if (($actual -join ',') -ne ($expected -join ',')) {
        throw "Setup recorded shortcuts $($actual -join ', ') instead of $($expected -join ', ')."
    }
}
# Point a shortcut at another program, as a person or another app might.
function Set-ShortcutTarget([string]$Path, [string]$Target) {
    $link = $shell.CreateShortcut($Path)
    $link.TargetPath = $Target
    $link.Save()
}
$notepad = Join-Path $env:SystemRoot 'System32\notepad.exe'
Assert-AllShortcuts

$assets = @('demo-sample_report.axn2', 'ThirdParty.txt', 'SpaceClarity-Help.html', 'LICENSE', 'GPLv3.html',
    'Languages/en.axn2', 'Languages/fr-CA.axn2', 'Languages/ru.axn2', 'Languages/vi.axn2',
    'Languages/pt-BR.axn2', 'Languages/zh-CN.axn2', 'Languages/de.axn2', 'Languages/es.axn2',
    'Languages/ja.axn2', 'Languages/ko.axn2', 'Languages/tr.axn2', 'Languages/SpaceClarity-Translation-Guide.html')
foreach ($name in @('spaceclarity.exe') + $assets) {
    $source = Join-Path $payload $name
    $installed = Join-Path $appDir $name
    if ((Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
        throw "Installed file differs from the build: $name"
    }
}
Assert-InstalledFilesProtected
$reportedVersion = & $app --version | Out-String
if ($LASTEXITCODE -ne 0 -or $reportedVersion.Trim() -ne "SpaceClarity $Version") {
    throw "Installed application returned an unexpected version: $reportedVersion"
}
# Maintenance must not act as an upgrade when the registered version differs.
try {
    Set-ItemProperty -LiteralPath $registration -Name DisplayVersion -Value '0.14.9'
    Assert-Maintenance /VERIFY 1
    Assert-Maintenance /RESTORELINKS 1
} finally {
    Set-ItemProperty -LiteralPath $registration -Name DisplayVersion -Value $Version
}
# Checking installed files must not recreate any missing shortcuts.
# Restoring links must work even with the program open for reading only.
Assert-Maintenance /VERIFY 0
Remove-Item -LiteralPath $shortcutPaths
Assert-Maintenance /VERIFY 0
$held = [IO.File]::Open($app, 'Open', 'Read', 'Read')
try {
    Assert-Maintenance /RESTORELINKS 0
} finally {
    $held.Dispose()
}
Assert-AllShortcuts
Assert-InstalledFilesProtected

# Keep the length of Help unchanged so checking the size alone cannot pass.
# A failed restoration must not recreate even the first missing shortcut.
Remove-Item -LiteralPath $desktopShortcut, $helpShortcut
$stream = [IO.File]::Open($helpFile, 'Open', 'ReadWrite', 'None')
try {
    $first = $stream.ReadByte()
    if ($first -lt 0) { throw 'The installed Help file was empty.' }
    $stream.Position = 0
    $stream.WriteByte($first -bxor 1)
} finally {
    $stream.Dispose()
}
Assert-Maintenance /VERIFY 4
Assert-Maintenance /RESTORELINKS 1
Run-Setup $setupPath
if ((Get-FileHash -LiteralPath $helpFile).Hash -ne (Get-FileHash -LiteralPath (Join-Path $payload 'SpaceClarity-Help.html')).Hash) {
    throw 'Repair did not restore the original Help file.'
}
Assert-AllShortcuts
Assert-InstalledFilesProtected
Assert-Maintenance /VERIFY 0

# Missing files and changed files both need repair. A check must leave
# the missing file absent until repair is explicitly requested.
Remove-Item -LiteralPath $helpFile
Assert-Maintenance /VERIFY 4
Assert-Maintenance /RESTORELINKS 1
Run-Setup $setupPath
Assert-AllShortcuts
Assert-InstalledFilesProtected
Assert-Maintenance /VERIFY 0

# Compare the generated uninstaller with this package, even when a
# changed copy has the same length. Never run the changed copy.
$originalHash = (Get-FileHash -LiteralPath $uninstall).Hash
$bytes = [IO.File]::ReadAllBytes($uninstall)
$bytes[-1] = $bytes[-1] -bxor 1
[IO.File]::WriteAllBytes($uninstall, $bytes)
Assert-Maintenance /VERIFY 4
Assert-Maintenance /RESTORELINKS 1
Run-Setup $setupPath
if ((Get-FileHash -LiteralPath $uninstall).Hash -ne $originalHash) {
    throw 'Repair did not restore the matching uninstaller.'
}
Assert-Maintenance /VERIFY 0

# A read-only file must not strand a backup and block a subsequent repair.
$originalAttributes = [IO.File]::GetAttributes($uninstall)
try {
    [IO.File]::SetAttributes($uninstall, ($originalAttributes -bor [IO.FileAttributes]::ReadOnly))
    Assert-RepairBlocked 'a read-only uninstaller'
    if (Test-Path -LiteralPath (Join-Path $appDir '.SpaceClarity-transaction')) {
        throw 'Failed repair left an unfinished transaction.'
    }
} finally {
    [IO.File]::SetAttributes($uninstall, $originalAttributes)
}

# A damaged program has no version to read. The registration still says what
# is installed, so an unattended repair works.
[IO.File]::WriteAllBytes($app, [byte[]](1..64))
Assert-Maintenance /VERIFY 4
Run-Setup $setupPath
Assert-InstalledFilesProtected
Assert-Maintenance /VERIFY 0

# Setup puts right an earlier run that stopped part way, for example when the
# power went as it replaced the program. Until then a check only says what is
# missing. A file that Setup can't have put there is never touched.
$transaction = Join-Path $appDir '.SpaceClarity-transaction'
$savedApp = Join-Path $transaction 'old/spaceclarity.exe'
function New-InterruptedSetup {
    foreach ($folder in 'new', 'old') {
        $null = New-Item -ItemType Directory -Path (Join-Path $transaction "$folder/Languages")
    }
    Move-Item -LiteralPath $app -Destination $savedApp
}
New-InterruptedSetup
Assert-Maintenance /VERIFY 4
$note = Join-Path $transaction 'old/note.txt'
[IO.File]::WriteAllText($note, 'keep')
$process = Start-Process -FilePath $setupPath -ArgumentList '/S' -PassThru -Wait
if ($process.ExitCode -ne 1 -or [IO.File]::ReadAllText($note) -cne 'keep' -or !(Test-Path -LiteralPath $savedApp)) {
    throw 'Setup changed a transaction folder that holds an unknown file.'
}
Remove-Item -LiteralPath $note
Run-Setup $setupPath
if (Test-Path -LiteralPath $transaction) { throw 'Setup left the interrupted transaction in place.' }
Assert-AllShortcuts
Assert-InstalledFilesProtected
Assert-Maintenance /VERIFY 0

# People move the temporary folder or a whole profile to another drive and
# leave a junction in its place. Setup unpacks there and must follow it.
$movedTemp = Join-Path $env:RUNNER_TEMP ('sc-temp-' + [guid]::NewGuid().ToString('N'))
$junction = "$movedTemp-link"
$null = New-Item -ItemType Directory -Path $movedTemp
$null = New-Item -ItemType Junction -Path $junction -Value $movedTemp
$usualTemp = $env:TEMP
$usualTmp = $env:TMP
try {
    $env:TEMP = $junction
    $env:TMP = $junction
    Remove-Item -LiteralPath $helpFile
    Assert-Maintenance /VERIFY 4
    Run-Setup $setupPath
    Assert-Maintenance /VERIFY 0
} finally {
    $env:TEMP = $usualTemp
    $env:TMP = $usualTmp
    [IO.Directory]::Delete($junction)
    Remove-Item -LiteralPath $movedTemp -Recurse -Force
}

# Setup generates its uninstaller locally. A zero-length file is not valid.
[IO.File]::WriteAllBytes($uninstall, [byte[]]::new(0))
Assert-Maintenance /VERIFY 4
Assert-Maintenance /RESTORELINKS 1
Run-Setup $setupPath
if ((Get-Item -LiteralPath $uninstall).Length -eq 0) { throw 'Repair left an empty uninstaller.' }
Assert-AllShortcuts
Assert-InstalledFilesProtected
Assert-Maintenance /VERIFY 0

# One Setup or uninstaller at a time on the PC. Another Setup window stops
# before it reads or changes anything.
$setupLock = 'Global\SpaceClarity-Setup'
function Wait-SetupLock([bool]$Held) {
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while ($true) {
        $handle = $null
        $exists = [Threading.Mutex]::TryOpenExisting($setupLock, [ref]$handle)
        if ($handle) { $handle.Dispose() }
        if ($exists -eq $Held) { return }
        if ([DateTime]::UtcNow -gt $deadline) { throw "The setup lock was not $(if ($Held) { 'taken' } else { 'released' })." }
        Start-Sleep -Milliseconds 100
    }
}
$before = Get-InstallState
$otherWindow = [Threading.Mutex]::new($false, $setupLock)
try {
    Assert-RepairBlocked 'another Setup window open'
} finally {
    $otherWindow.Dispose()
}
if ((Get-InstallState) -cne $before) { throw 'Setup changed the installation while another Setup window was open.' }
# The uninstaller holds the lock while its confirmation page is open.
$removal = Start-Process -FilePath $uninstall -PassThru
try {
    Wait-SetupLock $true
    Assert-RepairBlocked 'the uninstaller open'
} finally {
    # The uninstaller runs from a copy that it starts in the temporary folder.
    Get-CimInstance Win32_Process -Filter "ParentProcessId=$($removal.Id)" |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Stop-Process -Id $removal.Id -Force -ErrorAction SilentlyContinue
}
Wait-SetupLock $false
if ((Get-InstallState) -cne $before) { throw 'Setup or the stopped uninstaller changed the installation.' }
# Run the installed application as real standard users. An elevated runner alone
# cannot verify directory access for the people who will actually use the app.
function Test-UserData([pscredential]$Account, [ValidateSet('Profile','Fresh','Legacy','Seed','Unlocked','Upgrade','Occupied','Recovered','Installed','Redirected','Unloaded','Removed')][string]$Phase, [Security.Principal.SecurityIdentifier]$PeerSid) {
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
            # If Windows still has the hive loaded from an earlier launch, this
            # launch can't show what happens without it: say so and stop.
            if (Test-Path -LiteralPath "Registry::HKEY_USERS\$sid") { exit 3 }
            # Skip profile folders. The account's existing data folder must hold the report.
            $testName = 'ci-unloaded-' + [guid]::NewGuid().ToString('N') + '.axn2'
            & $app --scan-report $testName --demo | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --scan-report exited with code $LASTEXITCODE without a loaded profile." }
            $saved = Join-Path $data $testName
            if (!(Test-Path -LiteralPath $saved -PathType Leaf)) { throw "Missing saved report at '$saved'." }
            Remove-Item -LiteralPath $saved
            exit 0
        }
        if ($Phase -eq 'Redirected') {
            # Moving the account's Local AppData folder elsewhere doesn't move
            # SpaceClarity's documents. Every launch, with or without the loaded
            # profile, uses the profile's own folder, so they are never split.
            $folders = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
            $moved = Join-Path $env:USERPROFILE ('ci-moved-' + [guid]::NewGuid().ToString('N'))
            $null = New-Item -ItemType Directory -Path $moved
            $previous = (Get-Item -LiteralPath $folders).GetValue('Local AppData', $null, 'DoNotExpandEnvironmentNames')
            Set-ItemProperty -LiteralPath $folders -Name 'Local AppData' -Value $moved -Type ExpandString
            try {
                $testName = 'ci-redirected-' + [guid]::NewGuid().ToString('N') + '.axn2'
                & $app --scan-report $testName --demo | Out-Host
                if ($LASTEXITCODE -ne 0) { throw "SpaceClarity --scan-report exited with code $LASTEXITCODE with Local AppData moved." }
                $saved = Join-Path $data $testName
                if (!(Test-Path -LiteralPath $saved -PathType Leaf)) { throw "Missing saved report at '$saved'." }
                if (Test-Path -LiteralPath (Join-Path $moved 'SpaceClarity')) { throw 'SpaceClarity used the moved Local AppData folder.' }
                Remove-Item -LiteralPath $saved
            } finally {
                if ($null -eq $previous) {
                    Remove-ItemProperty -LiteralPath $folders -Name 'Local AppData'
                } else {
                    Set-ItemProperty -LiteralPath $folders -Name 'Local AppData' -Value $previous -Type ExpandString
                }
                Remove-Item -LiteralPath $moved -Recurse -Force
            }
            exit 0
        }
        $local = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'SpaceClarity'
        if ($local -ne $data) { throw "The data folder '$data' is not '$local'." }
        if ($Phase -eq 'Unlocked') {
            # The earlier version still works for an account that has never
            # used it: the account can add its own folder to Data.
            $acl = [Security.AccessControl.DirectorySecurity]::new()
            $acl.SetSecurityDescriptorSddlForm('D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)')
            $probe = Join-Path $oldRoot ('ci-' + [guid]::NewGuid().ToString('N'))
            $null = [IO.Directory]::CreateDirectory($probe, $acl)
            Remove-Item -LiteralPath $probe
            exit 0
        }
        if ($Phase -eq 'Seed') {
            # Recreate the account folder that 0.14.6 to 0.14.8 made under Data.
            $acl = [Security.AccessControl.DirectorySecurity]::new()
            $acl.SetSecurityDescriptorSddlForm('D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)')
            $old = [IO.Directory]::CreateDirectory((Join-Path $oldRoot $sid), $acl).FullName
            [IO.File]::WriteAllBytes((Join-Path $old 'ci-previous.axn2'), [IO.File]::ReadAllBytes((Join-Path $dir 'demo-sample_report.axn2')))
            [IO.File]::WriteAllText((Join-Path $old 'ci-copy.txt'), 'text copy')
            [IO.File]::WriteAllBytes((Join-Path $old 'ci-card.png'), [byte[]](137, 80, 78, 71, 13, 10, 26, 10))
            # 0.14.8 used an alternate folder when another account had taken the
            # usual one. It recorded the folder in the account's profile, under
            # the identity of the Data folder. That folder holds the newest files.
            Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class CiFolderIdentity {
    [StructLayout(LayoutKind.Sequential)]
    struct Info {
        public uint Attributes, CreatedLow, CreatedHigh, AccessedLow, AccessedHigh, WrittenLow, WrittenHigh;
        public uint Serial, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle file, out Info info);
    // Volume, file index and creation time, as SpaceClarity names the folder.
    public static string Of(string path) {
        using (SafeFileHandle file = CreateFileW(path, 0x80, 3, IntPtr.Zero, 3, 0x02200000, IntPtr.Zero)) {
            Info info;
            if (file.IsInvalid || !GetFileInformationByHandle(file, out info)) throw new Win32Exception();
            return String.Format("{0:x8}-{1:x8}{2:x8}-{3:x8}{4:x8}", info.Serial, info.IndexHigh, info.IndexLow, info.CreatedHigh, info.CreatedLow);
        }
    }
}
'@
            $token = [byte[]](1..16)
            $alternate = Join-Path $oldRoot ("$sid-" + (($token | ForEach-Object { $_.ToString('x2') }) -join ''))
            $null = [IO.Directory]::CreateDirectory($alternate, $acl)
            [IO.File]::WriteAllText((Join-Path $alternate 'settings.axn2'),
                "axondoc{`n  document_type: `"spaceclarity/settings`"`n  data: {`n    schema: 1`n    automatic_report_limit: 7`n  }`n}`n")
            $record = 'HKCU:\Software\SpaceClarity\DataFolders'
            $null = New-Item -Path $record -Force
            $null = New-ItemProperty -Path $record -Name ([CiFolderIdentity]::Of($oldRoot)) -PropertyType Binary -Value $token -Force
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
            # The settings saved in the recorded alternate folder are the ones in use.
            if ((Get-Content -Raw -LiteralPath (Join-Path $data 'settings.axn2')) -notmatch 'automatic_report_limit: 7') {
                throw 'The settings from the recorded alternate folder did not arrive.'
            }
            if (@(Get-ChildItem -LiteralPath $oldRoot -Directory -Filter "$sid-*").Count -ne 0) {
                throw 'The emptied alternate folder is still in Data.'
            }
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
            foreach ($name in 'spaceclarity.exe', 'uninstall.exe', 'Languages\en.axn2') {
                try {
                    [IO.File]::Open((Join-Path $dir $name), 'Open', 'ReadWrite', 'ReadWrite').Dispose()
                    throw "A standard account could change $name."
                } catch [UnauthorizedAccessException] {
                    # Only administrators and Windows may change installed files.
                }
            }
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
        if ($process.ExitCode -eq 3 -and $Phase -eq 'Unloaded') {
            $script:inconclusive += 'launch without a loaded profile'
        } elseif ($process.ExitCode -ne 0) {
            throw "Standard-user check $Phase failed with exit code $($process.ExitCode)."
        }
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

# Shortcuts in Kept are not Setup's and must still be there afterwards.
function Remove-TestInstallation([string[]]$Kept = @()) {
    Run-Setup $uninstall
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while ((Test-Path -LiteralPath $uninstall) -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 250
    }
    foreach ($removed in @($registration, $uninstall, $app) + $shortcutPaths + @($assets | ForEach-Object { Join-Path $appDir $_ })) {
        if ($removed -in $Kept) {
            if (!(Test-Path -LiteralPath $removed -PathType Leaf)) { throw "Uninstaller removed a shortcut it did not make: $removed" }
        } elseif (Test-Path -LiteralPath $removed) {
            throw "Uninstaller left an owned entry: $removed"
        }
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
            # An update that stops leaves the earlier copy exactly as it was,
            # including the Data folder it still relies on.
            $before = Get-InstallState
            $unsafe = Join-Path $appDir 'Languages/zz-unsafe.axn2'
            [IO.File]::WriteAllText($unsafe, 'axondoc{}')
            Set-Dacl $unsafe 'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;BU)'
            Assert-RepairBlocked 'an unsuitable Languages folder'
            Remove-Item -LiteralPath $unsafe
            if ((Get-InstallState) -cne $before) { throw 'An update refused for its Languages folder changed the installation.' }
            # A failure after every check has passed, here an uninstaller that
            # another program holds open, must not change Data either.
            $held = [IO.File]::Open($uninstall, 'Open', 'Read', 'Read')
            try {
                Assert-RepairBlocked 'an uninstaller that cannot be replaced'
            } finally {
                $held.Dispose()
            }
            if ((Get-InstallState) -cne $before) { throw 'A failed update changed the installation.' }
            Test-UserData $accounts.Upgrade Unlocked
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
            Test-UserData $accounts.Fresh Redirected
            # A launch without the profile must still use the account's data folder.
            # Wait for Windows to unload the hive that the first launch loaded.
            $hive = 'Registry::HKEY_USERS\' + $user.SID.Value
            $deadline = [DateTime]::UtcNow.AddSeconds(60)
            while ((Test-Path -LiteralPath $hive) -and [DateTime]::UtcNow -lt $deadline) {
                Start-Sleep -Milliseconds 500
            }
            # The launch checks the hive itself and reports an inconclusive
            # result if it is still loaded.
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
    # An update never runs while something it keeps lets standard users change it.
    $thirdParty = Join-Path $appDir 'ThirdParty.txt'
    Set-Dacl $thirdParty 'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;BU)'
    $markerSddl = (Get-Acl -LiteralPath $marker).Sddl
    Set-Dacl $marker 'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;BU)'
    Assert-Maintenance /RESTORELINKS 1
    Assert-RepairBlocked 'a kept file that standard users can change'
    if ((Get-Acl -LiteralPath $thirdParty).Sddl -notmatch '\(A;;FA;;;BU\)') { throw 'A refused update changed an installed file.' }
    Set-Dacl $marker $markerSddl
    # A correct digest is insufficient if ordinary accounts can change the file.
    Assert-Maintenance /VERIFY 4
    Assert-Maintenance /RESTORELINKS 1
    # Repair must restore protection even when the file contents still match.
    Run-Setup $setupPath
    Assert-InstalledFilesProtected
    Assert-AllShortcuts
    # A shortcut of the same name that opens another program isn't Setup's.
    # Restoring shortcuts, updating and uninstalling must all leave it alone.
    $foreignLinks = @($desktopShortcut, $shortcut, $helpShortcut)
    foreach ($link in $foreignLinks) { Set-ShortcutTarget $link $notepad }
    Assert-Maintenance /RESTORELINKS 0
    foreach ($link in $foreignLinks) {
        if ($shell.CreateShortcut($link).TargetPath -ne $notepad) { throw "Link restoration replaced an unrelated shortcut: $link" }
    }
    Assert-ShortcutRecords 0 0 1 0
    Run-Setup $setupPath
    foreach ($link in $foreignLinks) {
        if ($shell.CreateShortcut($link).TargetPath -ne $notepad) { throw "Setup replaced a shortcut that opens another program: $link" }
    }
    Assert-ShortcutRecords 0 0 1 0
    Assert-DataLocked
    Test-UserData $accounts.Fresh Installed
    Remove-TestInstallation -Kept $foreignLinks
    foreach ($link in $foreignLinks) {
        if ($shell.CreateShortcut($link).TargetPath -ne $notepad) { throw "Removal changed a shortcut that opens another program: $link" }
        Remove-Item -LiteralPath $link
    }
    Remove-Item -LiteralPath (Split-Path -LiteralPath $shortcut)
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
    # A reused folder must protect the files it passes rights on to, and let
    # standard users read and run them. Kept dictionaries must be protected too.
    $folderSddl = (Get-Acl -LiteralPath $appDir).Sddl
    Set-Dacl $appDir 'D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;RC;;;OW)(A;OICIIO;0x1301bf;;;BU)'
    Assert-ReinstallBlocked 'a folder that lets standard users change the files it passes rights on to'
    Set-Dacl $appDir 'D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;RC;;;OW)'
    Assert-ReinstallBlocked 'a folder that standard users cannot open'
    Set-Dacl $appDir $folderSddl
    $dictionarySddl = (Get-Acl -LiteralPath $dictionary).Sddl
    Set-Dacl $dictionary 'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;BU)'
    Assert-ReinstallBlocked 'an extra dictionary that standard users can change'
    Set-Dacl $dictionary $dictionarySddl
    # A new installation never takes over a shortcut of the same name that
    # opens another program.
    Set-ShortcutTarget $desktopShortcut $notepad
    # Retain extra dictionaries and the kept Data folder across both uninstall cycles.
    Run-Setup $setupPath
    Assert-InstalledFilesProtected
    if ((Get-FileHash -LiteralPath $dictionary).Hash -ne $dictionaryHash) { throw 'Setup changed a custom dictionary.' }
    if ($shell.CreateShortcut($desktopShortcut).TargetPath -ne $notepad) { throw 'A new installation replaced an unrelated desktop shortcut.' }
    Assert-ShortcutRecords 0 1 1 1
    Assert-DataLocked
    foreach ($account in $accounts.Values) { Test-UserData $account Installed }
    # Someone's own desktop shortcut to SpaceClarity, made when Setup made
    # none, survives removal even though it opens the installed program.
    Set-ShortcutTarget $desktopShortcut $app
    Remove-TestInstallation -Kept $desktopShortcut
    Remove-Item -LiteralPath $desktopShortcut
    if ((Get-FileHash -LiteralPath $dictionary).Hash -ne $dictionaryHash) { throw 'Uninstall changed a custom dictionary.' }
    # An uninstaller that another program holds open stops while SpaceClarity
    # is still registered, so it can be removed again. The added dictionary
    # and the old Data folder stay on purpose and don't stop removal.
    Run-Setup $setupPath
    $held = [IO.File]::Open($uninstall, 'Open', 'Read', 'Read')
    try {
        Invoke-Uninstaller
    } finally {
        $held.Dispose()
    }
    if (!(Test-Path -LiteralPath $registration) -or !(Test-Path -LiteralPath $uninstall)) {
        throw 'A held uninstaller left SpaceClarity unregistered or without its uninstaller.'
    }
    Remove-TestInstallation
    # A registration that can't be removed is reported. Setup restores the
    # entry, and the next removal finishes.
    Run-Setup $setupPath
    $access = [Security.AccessControl.AccessControlSections]::Access
    $everyone = [Security.Principal.SecurityIdentifier]::new('S-1-1-0')
    $deny = [Security.AccessControl.RegistryAccessRule]::new($everyone, 'Delete', 'Deny')
    $savedDacl = $null
    try {
        $key = Open-RegistrationForPermissions
        try {
            $acl = $key.GetAccessControl($access)
            $savedDacl = $acl.GetSecurityDescriptorBinaryForm()
            $acl.AddAccessRule($deny)
            $key.SetAccessControl($acl)
            $rules = $key.GetAccessControl($access).GetAccessRules($true, $false, [Security.Principal.SecurityIdentifier])
            if (!($rules | Where-Object {
                $_.IdentityReference -eq $everyone -and $_.AccessControlType -eq 'Deny' -and
                    ($_.RegistryRights -band [Security.AccessControl.RegistryRights]::Delete)
            })) {
                throw 'The uninstall registration did not retain the deny-delete rule.'
            }
        } finally {
            # An open handle could delay removal of the key under test.
            $key.Dispose()
        }
        Invoke-Uninstaller
        if (!(Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $app) -or (Test-Path -LiteralPath $uninstall)) {
            throw 'An uninstaller that could not remove its registration did not stop after removing the files.'
        }
    } finally {
        if ($null -ne $savedDacl) {
            $key = Open-RegistrationForPermissions
            try {
                $original = [Security.AccessControl.RegistrySecurity]::new()
                $original.SetSecurityDescriptorBinaryForm($savedDacl, $access)
                $key.SetAccessControl($original)
            } finally {
                $key.Dispose()
            }
        }
    }
    Run-Setup $setupPath
    # A copy that Windows no longer lists, here because its registration was
    # deleted, is replaced in place: Setup protects its files and registers it
    # again. Anything else in the folder still stops Setup before it writes.
    Remove-Item -LiteralPath $registration -Recurse
    Assert-Maintenance /VERIFY 1
    Assert-Maintenance /RESTORELINKS 1
    $stray = Join-Path $appDir 'version.dll'
    [IO.File]::WriteAllText($stray, 'not SpaceClarity')
    $process = Start-Process -FilePath $setupPath -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 1 -or (Test-Path -LiteralPath $registration)) {
        throw 'Setup installed over an unlisted copy that holds an unexpected file.'
    }
    Remove-Item -LiteralPath $stray
    Run-Setup $setupPath
    $entry = Get-ItemProperty -LiteralPath $registration
    if ($entry.DisplayVersion -ne $Version -or $entry.InstallLocation.TrimEnd('\') -ne $appDir) {
        throw 'Setup did not register the unlisted copy again.'
    }
    Assert-AllShortcuts
    Assert-InstalledFilesProtected
    if ((Get-FileHash -LiteralPath $dictionary).Hash -ne $dictionaryHash) { throw 'Setup changed a custom dictionary.' }
    # Removal also deletes the copies that an interrupted Setup left.
    New-InterruptedSetup
    Remove-TestInstallation
    if (Test-Path -LiteralPath $transaction) { throw 'Uninstaller left an interrupted transaction.' }
    if ((Get-FileHash -LiteralPath $dictionary).Hash -ne $dictionaryHash) { throw 'Uninstall changed a custom dictionary.' }
} finally {
    foreach ($user in $created) { Remove-LocalUser -SID $user.SID }
}
$summary = @(Get-Summary $script:inconclusive)
Write-Host $summary[0]
$summary | Select-Object -Skip 1 | ForEach-Object { Write-Warning $_ }
