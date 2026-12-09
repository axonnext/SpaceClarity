# SPDX-License-Identifier: GPL-3.0-only
# The elevated NSIS installer and uninstaller use this check for the
# selected machine-wide directory, including locations on another drive.
param([Parameter(Mandatory)][ValidateSet('Install', 'Repair', 'Remove')][string] $Mode)
$ErrorActionPreference = 'Stop'

try {
    $path = [IO.Path]::GetFullPath($env:SPACECLARITY_SETUP_DEST).TrimEnd('\')
    if ($path -notmatch '^[A-Za-z]:\\' -or $path.Substring(2).Contains(':')) {
        throw 'Choose a new program folder on a local fixed drive.'
    }
    $root = [IO.Path]::GetPathRoot($path)
    $drive = [IO.DriveInfo]::new($root)
    if ($drive.DriveType -ne [IO.DriveType]::Fixed -or $path -eq $root.TrimEnd('\')) {
        throw 'Choose a program folder below the root of a local fixed drive.'
    }
    if ($drive.DriveFormat -notin 'NTFS', 'ReFS') { throw 'Choose an NTFS or ReFS program drive.' }
    foreach ($folder in 'DesktopDirectory', 'CommonDesktopDirectory') {
        $desktop = [Environment]::GetFolderPath([Environment+SpecialFolder]$folder)
        if (!$desktop) { continue }
        $data = [IO.Path]::Combine($desktop, 'spaceclarity').TrimEnd('\')
        if ($path -eq $data -or $path.StartsWith($data + '\', [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Choose a program folder outside the SpaceClarity data folder on the Desktop.'
        }
    }

    $trusted = @(
        'S-1-5-18',       # SYSTEM
        'S-1-5-32-544',   # Builtin Administrators
        'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464' # TrustedInstaller
    )
    function Confirm-Directory([IO.DirectoryInfo] $Directory, [bool] $ProgramFiles) {
        $Directory.Refresh()
        if (!$Directory.Exists -or ($Directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Choose an existing parent folder without links or junctions: $($Directory.FullName)"
        }
        $acl = $Directory.GetAccessControl()
        $descriptor = [Security.AccessControl.RawSecurityDescriptor]::new($acl.GetSecurityDescriptorBinaryForm(), 0)
        if ($null -eq $descriptor.DiscretionaryAcl) { throw "Missing access controls: $($Directory.FullName)" }
        $sid = [Security.Principal.SecurityIdentifier]
        if ($acl.GetOwner($sid).Value -notin $trusted) {
            throw "A system administrator must own the chosen folder and its parents: $($Directory.FullName)"
        }
        # Reject rights to replace this ancestor, delete its children, change
        # its permissions or set its attributes. The application directory
        # and its Languages subdirectory must also prevent ordinary file writes.
        $unsafeRights = 0x500D0150L
        if ($ProgramFiles) { $unsafeRights = $unsafeRights -bor 0x6 }
        foreach ($rule in $acl.GetAccessRules($true, $true, $sid)) {
            if ($rule.AccessControlType -eq 'Allow' -and
                !($rule.PropagationFlags -band [Security.AccessControl.PropagationFlags]::InheritOnly) -and
                $rule.IdentityReference.Value -notin $trusted -and
                ([int64] $rule.FileSystemRights -band $unsafeRights)) {
                throw "Choose a protected program folder. This location grants other accounts write or removal rights: $($Directory.FullName)"
            }
        }
    }

    $dir = [IO.DirectoryInfo]::new($path)
    $parents = [Collections.Generic.Stack[IO.DirectoryInfo]]::new()
    for ($parent = $dir.Parent; $null -ne $parent; $parent = $parent.Parent) {
        $parents.Push($parent)
    }
    while ($parents.Count) { Confirm-Directory $parents.Pop() $false }

    if ($Mode -eq 'Install' -and (Test-Path -LiteralPath $path)) {
        throw 'This folder already exists. Choose a new folder for SpaceClarity.'
    }
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;RC;;;OW)')
    if (!$dir.Exists -and $Mode -ne 'Remove') {
        $dir = [IO.Directory]::CreateDirectory($path, $acl)
    }
    if ($Mode -ne 'Remove' -or $dir.Exists) {
        Confirm-Directory $dir $true
        $languages = [IO.DirectoryInfo]::new([IO.Path]::Combine($path, 'Languages'))
        if (!$languages.Exists -and $Mode -ne 'Remove') {
            $languages = [IO.Directory]::CreateDirectory($languages.FullName, $acl)
        }
        if ($Mode -ne 'Remove' -or $languages.Exists) { Confirm-Directory $languages $true }
    }
    exit 0
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
