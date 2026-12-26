# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
    Checks that every source file starts with an SPDX license header that
    matches the license map in LICENSES/LICENSING.md, and that the GPL ones the app-store
    permission covers name it right below. Exits non-zero on any problem.
#>
$ErrorActionPreference = "Stop"
Push-Location (Split-Path -Parent $PSScriptRoot)

# Which license a source file must declare (mirrors LICENSES/LICENSING.md).
function Get-ExpectedLicense([string]$path) {
    if ($path -like "core/nectarlink-cli/*") { return "GPL-3.0-or-later" }
    if ($path -like "core/nectarlink-mcp/*") { return "GPL-3.0-or-later" }
    if ($path -like "core/*") { return "MPL-2.0" }
    return "GPL-3.0-or-later"
}

# The line under the SPDX one in every GPL file, but those LICENSING.md gives no
# app-store permission (docs/) and generated ones, whose header `cargo xtask` writes.
$permission = "Additional permission: LICENSES/APP-STORE-EXCEPTION.md"
function Test-NeedsPermission([string]$path, [string[]]$head) {
    if ((Get-ExpectedLicense $path) -ne "GPL-3.0-or-later" -or $path -like "docs/*") { return $false }
    return -not ($head -match "Generated (from|by) .*cargo xtask")
}

try {
    $extensions = @(".rs", ".qml", ".cpp", ".h", ".hpp", ".ps1", ".sh", ".kt", ".kts", ".swift")
    # third_party/ is other projects' code under its own license (LICENSES/LICENSING.md).
    $paths = @(git ls-files --cached --others --exclude-standard)
    if ($LASTEXITCODE -ne 0) { throw "git ls-files exited with $LASTEXITCODE" }
    $files = @($paths |
        Where-Object { $_ -notlike "third_party/*" } |
        Where-Object { $extensions -contains [System.IO.Path]::GetExtension($_) } |
        Where-Object { Test-Path $_ })
    if ($files.Count -eq 0) { throw "No source files found for the license check" }
    $problems = 0
    foreach ($file in $files) {
        $head = @(Get-Content $file -TotalCount 5 -ErrorAction SilentlyContinue)
        $line = $head | Where-Object { $_ -match "SPDX-License-Identifier:\s*(\S+)" } | Select-Object -First 1
        if (-not $line) {
            Write-Host "  missing SPDX header: $file" -ForegroundColor Red
            $problems++
            continue
        }
        $null = $line -match "SPDX-License-Identifier:\s*(\S+)"
        $expected = Get-ExpectedLicense $file
        if ($Matches[1] -ne $expected) {
            Write-Host "  wrong license in $file ($($Matches[1]), expected $expected)" -ForegroundColor Red
            $problems++
            continue
        }
        $below = $head[[array]::IndexOf($head, $line) + 1]
        $named = "$below" -match "^\W+$([regex]::Escape($permission))\W*$"
        if ($named -ne (Test-NeedsPermission $file $head)) {
            $what = if ($named) { "doesn't have the app-store permission it names" } else { "missing under the SPDX line: $permission" }
            Write-Host "  ${file}: $what" -ForegroundColor Red
            $problems++
        }
    }
    Write-Host "  $($files.Count) files checked, $problems problem(s)"
    exit [int]($problems -gt 0)
} finally {
    Pop-Location
}
