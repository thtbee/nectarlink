# SPDX-License-Identifier: GPL-3.0-or-later
<#
.SYNOPSIS
  Makes sure NSIS is installed, for building the Windows installer.

.DESCRIPTION
  Installs NSIS 3.13 if it's missing. Downloads the official installer first
  and checks it against a pinned SHA-256 hash since it goes into releases.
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

function Test-Nsis {
    (Get-Command makensis -ErrorAction SilentlyContinue) -or
        (Test-Path (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'))
}

if (Test-Nsis) {
    Write-Host 'NSIS is already installed.'
    exit 0
}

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
        if (Test-Nsis) {
            Write-Host 'NSIS is installed.'
            exit 0
        }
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
    choco install nsis --version $nsisVersion --yes --no-progress
    if (Test-Nsis) {
        Write-Host 'NSIS is installed.'
        exit 0
    }
}

throw "NSIS couldn't be installed."
