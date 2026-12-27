# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Opens the Windows app's main window for a few seconds and fails on any
  QML warning or error.

.DESCRIPTION
  Runs nectarlink-desktop.exe --ui-check with a new data folder under
  target\ui-check, so the user's own data is never touched, and without
  USB (NECTARLINK_NO_ADB=1). The app shows the main window, quits after a
  few seconds and exits with an error if QML reported a problem, such as a
  component that didn't load. The QML tests can't catch that for the app's
  windows, which need the Rust singletons and NativeWindow.

  It runs four times: once on a fresh folder (the first-run walkthrough),
  once with the walkthrough done, so Home opens, and twice more opening
  Settings, once in each layout (-Passes picks some of them). Each time the app adds a pretend paired
  phone to the folder, so the pages that only show with a phone load too.

  -Exe defaults to the staged package (scripts\package.ps1), which has its
  Qt libraries next to it; for target\release, pass -Exe and have Qt's bin
  folder on PATH.

.EXAMPLE
  .\scripts\package.ps1 -StageOnly; .\scripts\ui-check.ps1
#>
param(
    [string]$Exe,
    [ValidateSet('walkthrough', 'home', 'settings-sidebar', 'settings-one-page')]
    [string[]]$Passes = @('walkthrough', 'home', 'settings-sidebar', 'settings-one-page')
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if (-not $Exe) { $Exe = Join-Path $repo 'target\package\Nectarlink\nectarlink-desktop.exe' }
if (-not (Test-Path $Exe)) { throw "$Exe not found; run scripts\package.ps1 -StageOnly first, or pass -Exe" }

# Settings loads only when opened: one pass for each layout, the sidebar
# one with the one-time offer to try the other.
$settingsPasses = @{
    'settings-sidebar' = '{ "walkthroughCompleted": true, "settingsLayout": "sidebar", "settingsLayoutOffer": true }'
    'settings-one-page' = '{ "walkthroughCompleted": true, "settingsLayout": "one_page", "settingsLayoutOfferDone": true }'
}
foreach ($pass in $Passes) {
    Write-Host "UI check: $pass"
    $data = Join-Path $repo "target\ui-check\$pass"
    if (Test-Path $data) { Remove-Item -Recurse -Force $data }
    New-Item -ItemType Directory -Force $data | Out-Null
    if ($pass -eq 'home') {
        [System.IO.File]::WriteAllText((Join-Path $data 'desktop-settings.json'), '{ "walkthroughCompleted": true }')
    }
    if ($settingsPasses.ContainsKey($pass)) {
        [System.IO.File]::WriteAllText((Join-Path $data 'desktop-settings.json'), $settingsPasses[$pass])
        $env:NECTARLINK_UI_CHECK_PAGE = 'settings'
    } else {
        $env:NECTARLINK_UI_CHECK_PAGE = ''
    }
    $stderr = Join-Path $data 'stderr.txt'

    $env:NECTARLINK_NO_ADB = '1'
    # A debug build keeps to this PC, so Windows Firewall doesn't ask about it.
    $env:NECTARLINK_LOOPBACK_ONLY = '1'
    $app = Start-Process $Exe -ArgumentList '--ui-check', '--data-dir', "`"$data`"" `
        -RedirectStandardError $stderr -PassThru -NoNewWindow
    # Without the handle, ExitCode stays empty after the process exits.
    $null = $app.Handle
    if (-not $app.WaitForExit(120000)) {
        $app.Kill()
        # What it printed says why: a window that failed to load never quits.
        $null = $app.WaitForExit(10000)
        Get-Content $stderr | Write-Host
        throw "the app didn't quit within 2 minutes"
    }
    Get-Content $stderr | Write-Host
    if ($app.ExitCode -ne 0) { throw "UI check ($pass) failed (exit code $($app.ExitCode))" }
}
