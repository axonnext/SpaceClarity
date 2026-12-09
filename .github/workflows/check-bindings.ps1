# Check the Windows graph, including build dependencies and procedural macros.
param(
    [ValidateSet('x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnu')]
    [string] $Target = 'x86_64-pc-windows-msvc',
    [switch] $Frozen
)
$ErrorActionPreference = 'Stop'
# Fresh CI runners may need to download crates. Neither mode can change Cargo.lock.
$lockMode = if ($Frozen) { '--frozen' } else { '--locked' }
function Tree([string[]] $Options, [string] $Edges = 'normal,build') {
    $rows = & cargo tree $lockMode --target $Target --edges $Edges --prefix none @Options
    if ($LASTEXITCODE -ne 0 -or !$rows) { throw "Cannot resolve the locked dependency tree for $Target." }
    return $rows
}

# These are ceilings. Upstream consolidation and patch releases can pass without
# editing this file. Every other crate, including windows and windows-core,
# must resolve to at most one version.
$limits = @{
    hashbrown     = 3
    miniz_oxide   = 2
    smol_str      = 2
    syn           = 2
    'windows-sys' = 2
}
function Check-Versions([hashtable] $Limits, [string] $Edges) {
    $versions = @{}
    foreach ($row in (Tree @() $Edges)) {
        # Ignore repeated sightings marked (*) and preserve prerelease/build suffixes.
        if ($row -notmatch '^(\S+) v(\d+\.\d+\.\d+\S*)(?:\s|$)') {
            throw "Unexpected cargo tree output for $Target : $row"
        }
        $name, $version = $Matches[1], $Matches[2]
        if (!$versions.ContainsKey($name)) {
            $versions[$name] = [System.Collections.Generic.HashSet[string]]::new()
        }
        [void]$versions[$name].Add($version)
    }
    foreach ($name in ($versions.Keys | Sort-Object)) {
        $limit = if ($limits.ContainsKey($name)) { $limits[$name] } else { 1 }
        if ($versions[$name].Count -gt $limit) {
            $found = ($versions[$name] | Sort-Object) -join ', '
            throw "Duplicate versions of $name exceed the limit of $limit for $Target ($Edges). Found $found."
        }
    }
}
Check-Versions $limits 'normal,build'
# A version previously needed only by build tools must not silently enter the app.
Check-Versions @{ hashbrown = 2; miniz_oxide = 2; 'windows-sys' = 2 } 'normal,no-proc-macro'

# A direct binding must share its exact version with another consumer.
foreach ($row in (Tree @('--depth', '1'))) {
    if ($row -notmatch '^(windows|windows-core|windows-sys) v(\S+)') { continue }
    $id = "$($Matches[1])@$($Matches[2])"
    $parents = @(Tree @('--depth', '1', '--invert', $id) | Select-Object -Skip 1)
    if (!($parents | Where-Object { $_ -notmatch '^spaceclarity v' })) {
        throw "Only SpaceClarity uses $id. Align with an existing binding before release."
    }
    Write-Host "$id shared by $($parents -join ', ')"
}
