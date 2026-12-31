# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Builds nectarlink-updater.exe (desktop/update) with the C runtime in it.

.DESCRIPTION
  The app ships Microsoft's C++ runtime beside itself. The updater runs from folders of its own
  (setup's temporary one, and `updater` in the install folder), so it can't use that, and a PC
  without the Visual C++ Redistributable has no other.

  Everything in it has to be compiled for that, the C libraries too, and nothing of the app may be,
  as that shares its runtime with Qt. So it's a build of its own, in target\updater:
    target\updater\release\nectarlink-updater.exe
    target\updater\aarch64-pc-windows-msvc\release\nectarlink-updater.exe   (-Arch arm64)
#>
param(
    [ValidateSet('x64', 'arm64')]
    [string]$Arch = 'x64',
    # Only for .github/workflows/updater.yml: the one for tests, and the app's stand-in.
    [switch]$TestFeed
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$arguments = @('build', '--locked', '--release', '-p', 'nectarlink-update', '--target-dir', (Join-Path $root 'target\updater'))
if ($Arch -eq 'arm64') { $arguments += '--target', 'aarch64-pc-windows-msvc' }
if ($TestFeed) { $arguments += '--features', 'test-feed', '--bins', '--examples' }

# Beside what's there already: CI's flags keep its folders out of the build (build-paths.py).
$flags = $env:RUSTFLAGS
$env:RUSTFLAGS = "$flags -C target-feature=+crt-static".Trim()
Push-Location $root
try {
    # Windows PowerShell takes anything on stderr for an error otherwise.
    $ErrorActionPreference = 'Continue'
    & cargo @arguments 2>&1 | ForEach-Object { Write-Host "$_" }
    $code = $LASTEXITCODE
} finally {
    $ErrorActionPreference = 'Stop'
    Pop-Location
    $env:RUSTFLAGS = $flags
}
if ($code -ne 0) { throw "the updater's build failed (exit code $code)" }
