# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md

<#
.SYNOPSIS
    Desktop startup time and memory (H9, H9b): launches the Windows app on a
    throwaway data folder, reads its startup timing, and samples its working
    set and private bytes on Home, on every page and after visiting them all.

.DESCRIPTION
    Each launch uses one data folder under -OutDir, never the user's own, and
    runs without USB (NECTARLINK_NO_ADB=1). The first launch only warms the
    folder and the disk cache and is not counted; then -Runs launches are
    measured. -FreshEachRun gives every launch a new folder instead (a
    first-run start).

    Per launch it records:
      - window_ms: process start to the main window existing (an outside
        measure that needs nothing from the app). Empty with -Minimized.
      - every "[PERF] <name> <number>" line the app logs, for example
        cold_start_first_frame_ms (the main window's first frame) or, with
        -Minimized, cold_start_tray_ms (the tray icon up). If the app has no
        such line (it didn't at the W0 base), the column is empty.
      - home_ws_mb / home_private_mb after -SettleSeconds on Home, and the
        app's CPU over -IdleSeconds there (percent of one core).
      - <page>_ws_mb after opening each page, and all_pages_ws_mb /
        all_pages_private_mb after the last one (H9b).

    Pages are opened by starting a second copy of the app with the same
    --data-dir and "--task page:<name>", which hands the request to the
    running app. The "page:" task exists in debug builds only. A release build
    can open timeline, guide and settings ("open-<page>"); -Navigation release
    visits just those. -Navigation manual asks you to open each page and press
    Enter. -Navigation none skips pages.

    Results go to -OutDir: results.csv (one row per launch), summary.json
    (median, min and max per column, plus the machine), and logs\run-N.log.
    No secrets needed. Close the installed app first only if it shares the
    folder; it doesn't by default.

.PARAMETER Exe
    nectarlink-desktop.exe to measure. Default: target\release\nectarlink-desktop.exe
    in this checkout. A target\ build needs Qt's bin folder on PATH; the staged
    package (scripts\package.ps1 -StageOnly) doesn't.

.PARAMETER OutDir
    Where results and the data folders go (required).

.PARAMETER Runs
    Measured launches (default 5; SPEC §7.1 wants at least 5).

.PARAMETER Pages
    Pages to visit, in order. Default: every top-level page in MainWindow.qml.

.PARAMETER Navigation
    auto (default: task for a path containing \debug\, else release), task,
    release, manual or none.

.PARAMETER Minimized
    Start with --minimized (tray start, H9's "< 400 ms tray" budget). No window
    opens, so each launch waits for the app's "[PERF] cold_start_tray_ms" line
    instead and records it as cold_start_tray_ms. Pages are skipped.

.EXAMPLE
    .\scripts\perf\desktop-startup-memory.ps1 -Exe target\debug\nectarlink-desktop.exe -OutDir $env:TEMP\nl-h9

.EXAMPLE
    .\scripts\perf\desktop-startup-memory.ps1 -OutDir C:\perf\h9-release -Navigation manual -Runs 3

.EXAMPLE
    .\scripts\perf\desktop-startup-memory.ps1 -OutDir $env:TEMP\nl-h9-tray -Minimized
#>
[CmdletBinding(PositionalBinding = $false)]
param(
    [string]$Exe,
    [string]$OutDir,
    [int]$Runs = 5,
    [string[]]$Pages = @('home', 'notifications', 'timeline', 'chat', 'messages', 'calls', 'photos', 'apps', 'deck', 'guide', 'settings'),
    [ValidateSet('auto', 'task', 'release', 'manual', 'none')]
    [string]$Navigation = 'auto',
    [int]$SettleSeconds = 3,
    [int]$IdleSeconds = 30,
    [int]$StartupTimeoutSeconds = 60,
    [switch]$Minimized,
    [switch]$FreshEachRun,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Rest
)

$ErrorActionPreference = 'Stop'
if ($Rest -and ($Rest -contains '--help' -or $Rest -contains '-help' -or $Rest -contains '/?')) {
    # The help block above, as written (Get-Help -Full shows it too).
    $text = Get-Content -Raw $PSCommandPath
    $start = $text.IndexOf('<#') + 2
    $text.Substring($start, $text.IndexOf('#>') - $start).Trim()
    exit 0
}
if ($Rest) { throw "unknown arguments: $($Rest -join ' ') (see --help)" }
if (-not $OutDir) { throw '-OutDir is required (see --help)' }

$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Exe) { $Exe = Join-Path $repo 'target\release\nectarlink-desktop.exe' }
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
New-Item -ItemType Directory -Force (Join-Path $OutDir 'logs') | Out-Null

if ($Navigation -eq 'auto') { $Navigation = if ($Exe -match '\\debug\\') { 'task' } else { 'release' } }
$releasePages = @{ timeline = 'open-timeline'; guide = 'open-guide'; settings = 'open-settings' }

function New-DataDir([string]$name) {
    $dir = Join-Path $OutDir "data\$name"
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    New-Item -ItemType Directory -Force $dir | Out-Null
    # Home, not the first-run walkthrough.
    [System.IO.File]::WriteAllText((Join-Path $dir 'desktop-settings.json'), '{ "walkthroughCompleted": true }')
    return $dir
}

function Get-Memory([System.Diagnostics.Process]$p) {
    $p.Refresh()
    return [pscustomobject]@{
        ws = [math]::Round($p.WorkingSet64 / 1MB, 2)
        private = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
    }
}

function Invoke-Second([string]$data, [string[]]$more) {
    $args2 = @('--data-dir', "`"$data`"") + $more
    $second = Start-Process $Exe -ArgumentList $args2 -PassThru -WindowStyle Hidden
    $null = $second.WaitForExit(30000)
}

function Read-PerfLines([string]$log) {
    $found = [ordered]@{}
    if (Test-Path $log) {
        # "[PERF] cold_start_first_frame_ms=310 minimized=false": every numeric key=value.
        foreach ($line in (Select-String -Path $log -Pattern '\[PERF\]')) {
            foreach ($g in [regex]::Matches($line.Line, '([A-Za-z_]\w*)=(\d+(?:\.\d+)?)\b')) {
                $found[$g.Groups[1].Value] = [double]$g.Groups[2].Value
            }
        }
    }
    return $found
}

function Measure-Launch([string]$data, [int]$index) {
    $env:NECTARLINK_NO_ADB = '1'
    $argv = @('--data-dir', "`"$data`"")
    if ($Minimized) { $argv += '--minimized' }
    $log = Join-Path $data 'logs\nectarlink.log'
    if (Test-Path $log) { Remove-Item -Force $log }
    $p = Start-Process $Exe -ArgumentList $argv -PassThru
    $null = $p.Handle
    $row = [ordered]@{ run = $index }

    $deadline = [DateTime]::Now.AddSeconds($StartupTimeoutSeconds)
    $windowMs = $null
    $perf = [ordered]@{}
    while ([DateTime]::Now -lt $deadline) {
        $p.Refresh()
        if ($p.HasExited) { throw "the app exited during startup (code $($p.ExitCode)); see $log" }
        if ($null -eq $windowMs -and -not $Minimized -and $p.MainWindowHandle -ne 0) {
            $windowMs = [math]::Round(([DateTime]::Now - $p.StartTime).TotalMilliseconds)
        }
        $perf = Read-PerfLines $log
        # A tray start draws no window, so it has only the tray's line.
        $haveStart = if ($Minimized) {
            $perf.Contains('cold_start_tray_ms')
        } else {
            ($perf.Keys | Where-Object { $_ -like 'cold_start*' }).Count -gt 0
        }
        if (($Minimized -or $null -ne $windowMs) -and $haveStart) { break }
        # Without the log line, the window is enough once a few seconds have passed.
        if ($null -ne $windowMs -and ([DateTime]::Now - $p.StartTime).TotalSeconds -gt 10) { break }
        Start-Sleep -Milliseconds 20
    }
    $row.window_ms = $windowMs
    if ($Minimized) {
        if (-not $perf.Contains('cold_start_tray_ms')) {
            Write-Warning "no [PERF] cold_start_tray_ms line in $StartupTimeoutSeconds s (a build without it?); see $log"
        }
        # Always a column, so results.csv has it even when the first launch missed it.
        $row.cold_start_tray_ms = $perf['cold_start_tray_ms']
    }
    foreach ($k in $perf.Keys) { $row[$k] = $perf[$k] }

    Start-Sleep -Seconds $SettleSeconds
    $m = Get-Memory $p
    $row.home_ws_mb = $m.ws
    $row.home_private_mb = $m.private
    $cpu0 = $p.TotalProcessorTime
    $t0 = [DateTime]::Now
    Start-Sleep -Seconds $IdleSeconds
    $p.Refresh()
    $row.home_idle_cpu_pct = [math]::Round(100 * ($p.TotalProcessorTime - $cpu0).TotalMilliseconds / ([DateTime]::Now - $t0).TotalMilliseconds, 3)

    if (-not $Minimized -and $Navigation -ne 'none') {
        foreach ($page in $Pages) {
            if ($Navigation -eq 'task') {
                Invoke-Second $data @('--task', "page:$page")
            } elseif ($Navigation -eq 'release') {
                # Home is where the app starts; the rest can't be opened from outside a release build.
                if (-not $releasePages.ContainsKey($page)) { continue }
                Invoke-Second $data @('--task', $releasePages[$page])
            } else {
                $null = Read-Host "Open the '$page' page in the app, then press Enter"
            }
            Start-Sleep -Seconds $SettleSeconds
            $row["${page}_ws_mb"] = (Get-Memory $p).ws
        }
        Start-Sleep -Seconds $SettleSeconds
        $m = Get-Memory $p
        $row.all_pages_ws_mb = $m.ws
        $row.all_pages_private_mb = $m.private
    }

    Invoke-Second $data @('--quit')
    if (-not $p.WaitForExit(30000)) {
        Write-Warning "the app didn't quit in 30 s; stopping it"
        Stop-Process -Id $p.Id -Force
    }
    if (Test-Path $log) { Copy-Item $log (Join-Path $OutDir "logs\run-$index.log") -Force }
    return [pscustomobject]$row
}

# The machine, for the record (SPEC §7.1).
$cpuName = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
$os = Get-CimInstance Win32_OperatingSystem
$battery = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1
$machine = [ordered]@{
    computer_cpu = $cpuName
    os = "$($os.Caption) $($os.Version)"
    power_plan = ((powercfg /getactivescheme) -join ' ').Trim()
    on_mains = if ($battery) { $battery.BatteryStatus -eq 2 } else { $true }
    exe = $Exe
    exe_sha256 = (Get-FileHash $Exe -Algorithm SHA256).Hash.ToLowerInvariant()
    exe_version = (Get-Item $Exe).VersionInfo.ProductVersion
    git_head = (git -C $repo rev-parse HEAD 2>$null)
    navigation = $Navigation
    minimized = [bool]$Minimized
    settle_s = $SettleSeconds
    idle_s = $IdleSeconds
}
if (-not $machine.on_mains) { Write-Warning 'on battery: SPEC §7.1 wants mains power for timing runs' }

$shared = New-DataDir 'shared'
Write-Host 'warm-up launch (not counted)'
$null = Measure-Launch $shared 0
$rows = @()
for ($i = 1; $i -le $Runs; $i++) {
    $data = if ($FreshEachRun) { New-DataDir "run-$i" } else { $shared }
    Write-Host "launch $i of $Runs"
    $rows += Measure-Launch $data $i
}

$rows | Export-Csv -NoTypeInformation -Path (Join-Path $OutDir 'results.csv')
$columns = $rows | ForEach-Object { $_.PSObject.Properties.Name } | Select-Object -Unique | Where-Object { $_ -ne 'run' }
$stats = [ordered]@{}
foreach ($c in $columns) {
    $values = @($rows | ForEach-Object { $_.$c } | Where-Object { $null -ne $_ -and "$_" -ne '' } | ForEach-Object { [double]$_ } | Sort-Object)
    if ($values.Count -eq 0) { continue }
    $mid = [int][math]::Floor($values.Count / 2)
    $median = if ($values.Count % 2) { $values[$mid] } else { ($values[$mid - 1] + $values[$mid]) / 2 }
    $stats[$c] = [ordered]@{ n = $values.Count; median = $median; min = $values[0]; max = $values[-1] }
}
[ordered]@{ machine = $machine; runs = $Runs; stats = $stats } | ConvertTo-Json -Depth 5 |
    Set-Content -Encoding utf8 (Join-Path $OutDir 'summary.json')
$stats.GetEnumerator() | ForEach-Object {
    '{0,-34} median {1,10}  range {2} to {3}  (n={4})' -f $_.Key, $_.Value.median, $_.Value.min, $_.Value.max, $_.Value.n
}
Write-Host "results in $OutDir"
