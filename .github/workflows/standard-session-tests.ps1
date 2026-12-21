#Requires -Version 7.0
# SPDX-License-Identifier: GPL-3.0-only
# GitHub-hosted runners are elevated. A test that needs a standard,
# non-elevated session can't establish its result there, so it says so
# instead of passing. Run each such test again here, as a disposable
# standard user, and accept only a real pass.
param(
    [Parameter(Mandatory)][string]$TestExecutable,
    [Parameter(Mandatory)][string]$List
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Create test accounts only on a disposable GitHub-hosted Windows runner.'
}
$tests = @(Get-Content -LiteralPath $List | Where-Object { $_ })
if ($tests.Count -eq 0) {
    Write-Host 'Every test ran in the session it needs.'
    exit 0
}
# Run this launcher inside the new account. Windows can give a new profile
# a short TEMP path that differs from the long path on the directory handle.
# Set both variables after logon and before the Rust test process starts.
$launcherSource = @'
param(
    [Parameter(Mandatory)][string]$TestName,
    [Parameter(Mandatory)][string]$ExpectedSid
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if ($identity.User.Value -ne $ExpectedSid -or
    $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Expected the disposable standard account without administrator rights.'
}
$local = [Environment]::GetFolderPath(
    [Environment+SpecialFolder]::LocalApplicationData,
    [Environment+SpecialFolderOption]::Create
)
if ($local -notmatch '^[A-Za-z]:\\') { throw 'Expected a local Windows profile folder.' }
$root = Join-Path $local ('SC-' + [guid]::NewGuid().ToString('N').Substring(0, 12))
$folder = New-Item -ItemType Directory -Path $root
try {
    for ($p = $folder; $null -ne $p; $p = $p.Parent) {
        if ($p.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Unexpected link or junction in the test path at $($p.FullName)."
        }
    }
    $env:TMP = $env:TEMP = $folder.FullName
    Write-Host "Test directory for $TestName is $env:TMP"
    & (Join-Path $PSScriptRoot 'SpaceClarity-Tests.exe') $TestName --exact --test-threads=1 --nocapture --color never
    $result = $LASTEXITCODE
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
exit $result
'@

# The launcher and test binary stay in a directory the account can only read.
$dir = Join-Path $env:ProgramFiles ('SpaceClarity-CI-Tests-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $dir
$user = $null
try {
    $launcher = Join-Path $dir 'Run-StandardTest.ps1'
    Set-Content -LiteralPath $launcher -Value $launcherSource -Encoding utf8NoBOM
    Copy-Item -LiteralPath $TestExecutable -Destination (Join-Path $dir 'SpaceClarity-Tests.exe')
    $name = 'sc' + [guid]::NewGuid().ToString('N').Substring(0, 6)
    $password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'Az!9') -AsPlainText -Force
    $user = New-LocalUser -Name $name -Password $password
    $usersGroup = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
    if ($user.SID.Value -notin (Get-LocalGroupMember -SID $usersGroup).SID.Value) {
        Add-LocalGroupMember -SID $usersGroup -Member $user
    }
    $account = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
    $failed = @()
    foreach ($test in $tests) {
        $log = Join-Path $env:RUNNER_TEMP ('standard-session-' + [guid]::NewGuid().ToString('N'))
        try {
            if ($test -notmatch '\A[\p{L}\p{N}_:]+\z') { throw "Unexpected Rust test name: $test" }
            $arguments = @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', ('"{0}"' -f $launcher),
                           '-TestName', $test, '-ExpectedSid', $user.SID.Value)
            $process = Start-Process -FilePath (Join-Path $PSHOME 'pwsh.exe') -Credential $account `
                -LoadUserProfile -UseNewEnvironment -PassThru -Wait `
                -WorkingDirectory $env:SystemRoot -RedirectStandardOutput "$log.out" -RedirectStandardError "$log.err" `
                -ArgumentList $arguments
            $output = @(Get-Content -LiteralPath "$log.out") + @(Get-Content -LiteralPath "$log.err")
            $output | ForEach-Object { Write-Host "[standard user] $_" }
            if ($process.ExitCode -ne 0 -or
                !($output -match '^test result: ok\. 1 passed; 0 failed; 0 ignored;') -or
                ($output -match '^INCONCLUSIVE:')) {
                $failed += $test
            }
        } finally {
            Remove-Item -LiteralPath "$log.out", "$log.err" -ErrorAction SilentlyContinue
        }
    }
    if ($failed) { throw "Not established in a standard session: $($failed -join ', ')" }
    Write-Host "PASS $($tests.Count) tests in a standard session: $($tests -join ', ')"
} finally {
    try {
        if ($null -ne $user) { Remove-LocalUser -SID $user.SID }
    } finally {
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
}
