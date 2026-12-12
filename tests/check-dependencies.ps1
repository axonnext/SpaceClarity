# Run from the project root in a fresh PowerShell process. Only test data is used.
$ErrorActionPreference = 'Stop'
$check = (Resolve-Path .github/workflows/check-bindings.ps1).Path
# Use the current package version with synthetic dependency rows. No network access.
$version = (Select-String -LiteralPath Cargo.toml -Pattern '^version = "([0-9.]+)"').Matches[0].Groups[1].Value
if (!$version) { throw 'Expected the application version in Cargo.toml.' }
$direct = @("spaceclarity v$version",'windows v0.62.2','windows-core v0.62.2','windows-sys v0.61.2')
$targetRows = $direct + @('hashbrown v0.16.1','hashbrown v0.17.2','miniz_oxide v0.8.9',
    'miniz_oxide v0.9.1','smol_str v0.2.2','windows-sys v0.52.0','serde v1.0.229')
$fullRows = $targetRows + @('hashbrown v0.14.5','smol_str v0.3.7','syn v2.0.119','syn v3.0.10')
$orphan = ''
$extra = @()
$targetExtra = @()
function cargo {
    if ($args[0] -ne 'tree' -or $args[1] -ne '--frozen') { throw 'Unexpected Cargo call' }
    $global:LASTEXITCODE = 0
    if ($args -contains '--invert') {
        $id = $args[-1]
        $row = $id.Replace('@',' v')
        if ($id -eq $orphan) { return @($row, $direct[0]) }
        return @($row, $direct[0], 'another-consumer v1.2.3')
    }
    if ($args -contains '--depth') { return $direct }
    if ($args -contains 'normal,no-proc-macro') { return $targetRows + $targetExtra }
    if ($args -contains 'normal,build') { return $fullRows + $extra }
    throw 'Unexpected dependency scope'
}
function Expect-Error([string] $Expected) {
    $failure = ''
    try { & $script:check -Frozen 6>$null } catch { $failure = $_.Exception.Message }
    if (!$failure.Contains($Expected)) { throw "Expected '$Expected', got '$failure'" }
    Write-Host "PASS rejection $Expected"
}
& $check -Frozen 6>$null
foreach ($name in 'hashbrown','miniz_oxide','smol_str','syn','windows-sys','windows','windows-core','serde') {
    $extra = @("$name v55.77.88")
    Expect-Error "Duplicate versions of $name exceed"
}
$extra = @('unseen v1.2.3-rc.1','unseen v1.2.3-rc.2')
Expect-Error 'Duplicate versions of unseen exceed'
$extra = @('unparsed output')
Expect-Error 'Unexpected cargo tree output'
$extra = @()
foreach ($name in 'hashbrown','smol_str','syn') {
    $targetExtra = @($fullRows | Where-Object { $_ -like "$name v*" })
    Expect-Error "Duplicate versions of $name exceed"
}
$targetExtra = @()
foreach ($binding in ($direct | Select-Object -Skip 1)) {
    $orphan = $binding.Replace(' v','@')
    Expect-Error "Only SpaceClarity uses $orphan."
}
$orphan = ''
$fullRows = $targetRows + @('new_singleton v1.2.3+abc','new_singleton v1.2.3+abc (*)')
& $check -Frozen 6>$null
Write-Host 'PASS reduced counts and repeated references'
