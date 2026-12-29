# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Measures how smooth switching between the Windows app's pages is.

.DESCRIPTION
  Starts a test copy of the app with its own data folder and a pretend phone
  (--ui-check), so the installed app and its data aren't touched and can keep
  running. It goes through the pages once, so each is built, and then several
  times more, and quits. That's about half a minute for each -Exe. The frame log
  (NECTARLINK_FRAME_LOG) has a line for each switch; this sums them up.

  Leave the PC alone meanwhile, on mains power, with nothing else busy: the
  test window has to stay in front for the comb to move. To compare two builds,
  pass both: they take turns, -Runs times each.

  Limits for a page that's kept, on a real PC: no long frame in the fade in the
  median switch, 50 ms at most until the new page shows. docs\technical\
  measuring-smoothness.md says what each number is.

.EXAMPLE
  .\scripts\perf\page-switch.ps1 -Exe target\package\Nectarlink\nectarlink-desktop.exe
.EXAMPLE
  .\scripts\perf\page-switch.ps1 -Exe C:\base\nectarlink-desktop.exe, C:\new\nectarlink-desktop.exe -Runs 3
#>
param(
    [string[]]$Exe,
    [int]$Runs = 1,
    # How often each page is visited once it's built.
    [ValidateRange(1, 20)]
    [int]$Rounds = 5,
    [string[]]$Pages = @('settings', 'notifications', 'messages', 'calls', 'photos', 'home'),
    [string]$Theme = 'hive',
    # Hive's comb holds still.
    [switch]$StillComb,
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'nl-page-switch')
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Exe) { $Exe = @(Join-Path $repo 'target\package\Nectarlink\nectarlink-desktop.exe') }
$Exe = @($Exe | ForEach-Object { (Resolve-Path $_).Path })
New-Item -ItemType Directory -Force $OutDir | Out-Null

$battery = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1
if ($battery -and $battery.BatteryStatus -ne 2) { Write-Warning 'on battery: the numbers will be worse than on mains power' }

function Get-Median([double[]]$values) {
    $sorted = @($values | Sort-Object)
    if ($sorted.Count -eq 0) { return $null }
    return $sorted[[int][math]::Floor(($sorted.Count - 1) / 2)]
}

function Measure-Switches([string]$app, [string]$name) {
    $data = Join-Path $OutDir $name
    if (Test-Path $data) { Remove-Item -Recurse -Force $data }
    New-Item -ItemType Directory -Force $data | Out-Null
    $comb = if ($StillComb) { 'false' } else { 'true' }
    [System.IO.File]::WriteAllText((Join-Path $data 'desktop-settings.json'),
        "{ `"walkthroughCompleted`": true, `"theme`": `"$Theme`", `"combMotion`": $comb }")
    $stderr = Join-Path $data 'stderr.txt'
    $set = @{
        NECTARLINK_NO_ADB = '1'
        NECTARLINK_LOOPBACK_ONLY = '1'
        NECTARLINK_FRAME_LOG = '1'
        NECTARLINK_UI_CHECK_SECONDS = '300'
        NECTARLINK_UI_CHECK_SWITCHES = (@($Pages) * ($Rounds + 1)) -join ','
    }
    $before = @{}
    foreach ($key in $set.Keys) {
        $before[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $set[$key])
    }
    try {
        $process = Start-Process $app -ArgumentList '--ui-check', '--data-dir', "`"$data`"" `
            -RedirectStandardError $stderr -PassThru -NoNewWindow
    } finally {
        foreach ($key in $set.Keys) { [Environment]::SetEnvironmentVariable($key, $before[$key]) }
    }
    $null = $process.Handle
    if (-not $process.WaitForExit(310000)) {
        $process.Kill()
        throw "the app didn't quit; see $stderr"
    }
    $number = [cultureinfo]::InvariantCulture
    foreach ($line in Get-Content $stderr) {
        if ($line -notmatch ' switch (\S+) (kept|built) (.*)$') { continue }
        $row = [ordered]@{ run = $name; pages = $Matches[1]; kind = $Matches[2] }
        foreach ($pair in [regex]::Matches($Matches[3], '(\w+)=(-?[\d.]+)')) {
            $row[$pair.Groups[1].Value] = [double]::Parse($pair.Groups[2].Value, $number)
        }
        [pscustomobject]$row
    }
}

$all = @()
for ($run = 1; $run -le $Runs; $run++) {
    for ($i = 0; $i -lt $Exe.Count; $i++) {
        $name = "build$($i + 1)-run$run"
        Write-Host "${name}: $($Exe[$i])"
        $rows = @(Measure-Switches $Exe[$i] $name)
        if ($rows.Count -eq 0) { throw "no switches in the log: a build without them? See $(Join-Path $OutDir $name)" }
        $all += $rows
    }
}
$all | Export-Csv -NoTypeInformation -Path (Join-Path $OutDir 'switches.csv')

$summary = foreach ($group in ($all | Group-Object { "$(($_.run -split '-')[0]) $($_.kind)" })) {
    $rows = $group.Group
    [pscustomobject][ordered]@{
        what = $group.Name
        switches = $rows.Count
        rail = Get-Median $rows.rail
        build = Get-Median $rows.build
        new = Get-Median $rows.new
        frames = Get-Median $rows.n
        max = Get-Median $rows.max
        long_median = Get-Median $rows.long
        with_long = @($rows | Where-Object { $_.long -gt 0 }).Count
        gap = Get-Median $rows.gap
        worst_gap = ($rows.gap | Measure-Object -Maximum).Maximum
    }
}
$summary | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
Write-Host "each switch is in $(Join-Path $OutDir 'switches.csv')"
