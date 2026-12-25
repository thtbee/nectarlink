# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Makes sure NSIS is installed, for building the Windows installer.

.DESCRIPTION
  Installs NSIS 3.13 unless that version is there: another one a machine
  came with isn't used, since it would go into releases unnoticed. In a
  GitHub job its folder goes first on the next steps' PATH. Downloads the
  official installer first and checks it against a pinned SHA-256 hash.
  If the download fails, falls back to Chocolatey pinned to version 3.13.0
  with retries.
#>
param(
    [int]$Attempts = 2,
    [int]$WaitSeconds = 15,
    [string]$InstallerUrl = 'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13-setup.exe'
)

$ErrorActionPreference = 'Stop'

$nsisVersion = '3.13.0'
# The same hash Chocolatey's nsis.install 3.13.0 lists.
$installerSha256 = 'DB9A1038BBC0E53FEF24F423FD609979BD578E942F1BE1198DB186D1C42652A3'

# makensis from the pinned version, wherever it is; nothing when there's none.
function Find-Nsis {
    $found = @(Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe')
    $found += @(Get-Command makensis -All -CommandType Application -ErrorAction SilentlyContinue | ForEach-Object Source)
    foreach ($exe in $found) {
        if (-not (Test-Path $exe)) { continue }
        # It answers "v3.13".
        $version = (& $exe /VERSION | Out-String).Trim().TrimStart('v')
        if ("$version.0" -eq $nsisVersion) { return $exe }
        Write-Host "Not using NSIS $version ($exe)."
    }
}

function Complete-Nsis([string]$exe, [string]$message) {
    Write-Host "$message ($exe)"
    if ($env:GITHUB_PATH) { Split-Path -Parent $exe | Out-File $env:GITHUB_PATH -Append -Encoding utf8 }
    exit 0
}

$nsis = Find-Nsis
if ($nsis) { Complete-Nsis $nsis "NSIS $nsisVersion is already installed." }

$installer = Join-Path ([IO.Path]::GetTempPath()) 'nsis-setup.exe'
try {
    # curl, not Invoke-WebRequest: SourceForge answers PowerShell with a web page.
    curl.exe -fsSL --retry 3 --retry-delay 10 -o $installer $InstallerUrl
    if ($LASTEXITCODE -eq 0 -and (Test-Path $installer)) {
        $hash = (Get-FileHash $installer -Algorithm SHA256).Hash
        if ($hash -ne $installerSha256) {
            throw "The NSIS download has the wrong hash: $hash"
        }
        Start-Process $installer -ArgumentList '/S' -Wait
        $nsis = Find-Nsis
        if ($nsis) { Complete-Nsis $nsis 'NSIS is installed.' }
    }
} finally {
    if (Test-Path $installer) {
        Remove-Item $installer -Force
    }
}

if ($LASTEXITCODE -ne 0) {
    Write-Host "Official NSIS download failed (curl exit $LASTEXITCODE). Falling back to Chocolatey ($nsisVersion)."
} else {
    Write-Host "Official NSIS installer did not produce makensis. Falling back to Chocolatey ($nsisVersion)."
}

for ($attempt = 1; $attempt -le $Attempts; $attempt++) {
    if ($attempt -gt 1) {
        Write-Host "Trying Chocolatey again in $WaitSeconds s (attempt $attempt of $Attempts)."
        Start-Sleep -Seconds $WaitSeconds
    }
    choco install nsis --version $nsisVersion --yes --no-progress --force
    $nsis = Find-Nsis
    if ($nsis) { Complete-Nsis $nsis 'NSIS is installed.' }
}

throw "NSIS couldn't be installed."
