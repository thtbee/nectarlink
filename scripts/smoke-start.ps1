# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Installs the packaged app, opens its window once and checks it quits
  cleanly. For the ARM64 build, which is made on x64 and can't run there.
  For CI (needs admin; changes this PC), not for everyday use.
#>
param(
    [string]$Setup
)

$ErrorActionPreference = 'Stop'

if (-not $Setup) {
    $Setup = (Get-ChildItem (Join-Path $PSScriptRoot '..\target\package\*-arm64-setup.exe') | Select-Object -First 1).FullName
}
if (-not $Setup -or -not (Test-Path $Setup)) { throw 'no arm64 setup installer to test under target\package' }

Write-Host "Installing $Setup"
$run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
if ($run.ExitCode -ne 0) { throw "setup exited with $($run.ExitCode)" }
& (Join-Path $PSScriptRoot 'ui-check.ps1') -Exe (Join-Path $env:ProgramFiles 'Nectarlink\nectarlink-desktop.exe') -Passes home
