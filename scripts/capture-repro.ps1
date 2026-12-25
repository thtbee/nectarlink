# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
    Captures desktop and Android logs for one NectarLink repro window.
.DESCRIPTION
    Start this before reproducing the bug. The desktop log is sliced by byte
    offset, including across a rotation. Logcat starts at the phone's own
    clock and displays UTC. Skim android.log before posting it publicly:
    logcat can contain lines outside NectarLink's private logger. The
    phone's serial number isn't written anywhere.
.PARAMETER Serial
    ADB device serial, as shown by adb devices.
.PARAMETER NoAdb
    Captures the desktop log only.
.PARAMETER DurationSeconds
    Captures for this many seconds. Omit to stop by pressing Enter.
.PARAMETER DataDir
    NectarLink desktop data folder (the parent of logs/). Defaults to
    LocalAppData/Nectarlink on Windows, $XDG_DATA_HOME/Nectarlink or
    ~/.local/share/Nectarlink on Linux, and ~/Library/Application Support/Nectarlink on macOS.
.PARAMETER OutDir
    New or empty output folder. Defaults to target/repro/repro-<timestamp>.
.PARAMETER DryRun
    Prints paths and the capture plan without contacting adb or writing files.
.EXAMPLE
    ./scripts/capture-repro.ps1 -DurationSeconds 30
.EXAMPLE
    ./scripts/capture-repro.ps1 -NoAdb -DataDir ./target/dev-profile
#>
param(
    [ValidatePattern('^[\w.:%\[\]-]+$')][string]$Serial,
    [switch]$NoAdb,
    [ValidateRange(1, 2147483647)][int]$DurationSeconds,
    [string]$DataDir,
    [string]$OutDir,
    [switch]$DryRun
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $DataDir) {
    $base = if ($IsLinux) {
        if ($env:XDG_DATA_HOME -like '/*') { $env:XDG_DATA_HOME } else { Join-Path $HOME ".local/share" }
    } elseif ($IsMacOS) {
        Join-Path $HOME "Library/Application Support"
    } else {
        [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    }
    if (-not $base) { $base = [IO.Path]::GetTempPath() }
    $DataDir = Join-Path $base "Nectarlink"
}
if (-not $OutDir) { $OutDir = Join-Path $root ("target/repro/repro-" + (Get-Date -Format "yyyyMMdd-HHmmss")) }
$DataDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DataDir)
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
$currentLog = Join-Path $DataDir "logs/nectarlink.log"
$previousLog = Join-Path $DataDir "logs/nectarlink.1.log"
$androidLog = Join-Path $OutDir "android.log"
$adbTarget = @()
if ($Serial) { $adbTarget = @("-s", $Serial) }
$serialPattern = '^[\w.:%\[\]-]+$'
$logcatOptions = @("-v", "threadtime", "-v", "UTC", "-v", "year")
$logcatTags = @("Nectarlink:V", "NectarLinkUnlock:V", "*:S")
$waitMessage = if ($DurationSeconds) { "Capture for $DurationSeconds second(s)." } else { "Press Enter to stop capturing" }

if ($DryRun) {
    Write-Host "Desktop logs: $currentLog and $previousLog"
    Write-Host "Output: $OutDir (pc.log, android.log, meta.txt)"
    if ($NoAdb) {
        Write-Host "Android capture disabled (-NoAdb)."
    } else {
        $plan = @("adb") + $adbTarget + "logcat" + $logcatOptions + @("-T", "<phone-epoch-time>") + $logcatTags
        Write-Host ($plan -join " ")
    }
    Write-Host $waitMessage
    return
}

function Read-LogBytes([string]$Path) {
    # Let the desktop keep writing and rotating while the snapshot is read.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    try {
        $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, $share)
    } catch [IO.FileNotFoundException], [IO.DirectoryNotFoundException] {
        return ,([byte[]]@())
    }
    try {
        $reader = New-Object IO.BinaryReader($stream)
        return ,($reader.ReadBytes([int]$stream.Length))
    } finally {
        $stream.Dispose()
    }
}

function Get-LogHash([byte[]]$Bytes, [int]$Length) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return [Convert]::ToBase64String($sha.ComputeHash($Bytes, 0, $Length)) }
    finally { $sha.Dispose() }
}

function Read-Adb([string[]]$Arguments) {
    $ErrorActionPreference = "Continue"
    $output = & $adb.Source @adbTarget @Arguments 2>$null
    if ($LASTEXITCODE -eq 0) { return ($output -join " ").Trim() }
}

if (Test-Path -LiteralPath $OutDir) {
    if (-not (Test-Path -LiteralPath $OutDir -PathType Container) -or (Get-ChildItem -LiteralPath $OutDir -Force | Select-Object -First 1)) {
        throw "Choose a new or empty output folder: $OutDir"
    }
} else {
    [void][IO.Directory]::CreateDirectory($OutDir)
}

$deviceSerial = ""
$deviceModel = ""
$androidNote = "Android capture disabled (-NoAdb)."
if (-not $NoAdb) {
    $adb = Get-Command adb -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    $androidNote = "adb was not found on PATH."
    if ($adb) {
        $androidNote = "No usable Android device. Connect and authorize one, or pass -Serial if several are attached."
        if ((Read-Adb @("get-state")) -eq "device") {
            $deviceSerial = Read-Adb @("get-serialno")
            if ($deviceSerial -cmatch $serialPattern) {
                $adbTarget = @("-s", $deviceSerial)
                $deviceModel = Read-Adb @("shell", "getprop", "ro.product.model")
            }
        }
    }
}

$androidStart = ""
if ($deviceSerial -cmatch $serialPattern) {
    $androidNote = "Couldn't read the Android clock; skipped logcat to avoid capturing older logs."
    $androidStart = Read-Adb @("shell", "date", "+%s.%N")
}
$previousAtStart = Read-LogBytes $previousLog
$previousHash = Get-LogHash $previousAtStart $previousAtStart.Length
$initial = Read-LogBytes $currentLog
$offset = $initial.Length
$initialHash = Get-LogHash $initial $offset
$start = [DateTimeOffset]::Now
$logcat = $null
$adbErrors = Join-Path $OutDir "adb-stderr.tmp"
$logcatCommand = ""
try {
    if ($androidStart -match '^\d{10,}\.\d{9}$') {
        $logcatArgs = $adbTarget + "logcat" + $logcatOptions + @("-T", $androidStart) + $logcatTags
        # A serial number identifies the phone (over Wi-Fi it's its address).
        $logcatCommand = "adb -s <serial> " + (($logcatArgs | Select-Object -Skip 2) -join " ")
        $logcat = Start-Process -FilePath $adb.Source -ArgumentList $logcatArgs -NoNewWindow -PassThru `
            -RedirectStandardOutput $androidLog -RedirectStandardError $adbErrors
        $androidNote = "Logcat streamed from the device clock at $androidStart (Unix seconds)."
    }
    Write-Host $waitMessage
    if ($DurationSeconds) { Start-Sleep -Seconds $DurationSeconds } else { [void](Read-Host) }
    $end = [DateTimeOffset]::Now
    $rotated = Read-LogBytes $previousLog
    $active = Read-LogBytes $currentLog
} finally {
    if ($logcat) {
        if ($logcat.HasExited) {
            $androidNote = "Logcat stopped early (exit $($logcat.ExitCode)); output may be incomplete."
        } else {
            Stop-Process -InputObject $logcat -ErrorAction SilentlyContinue
        }
        $logcat.WaitForExit()
        $logcat.Dispose()
    }
}

$pcNote = "Desktop log sliced from the start offset."
$pcLog = [IO.File]::Open((Join-Path $OutDir "pc.log"), [IO.FileMode]::CreateNew)
try {
    $activeOffset = $offset
    if ((Get-LogHash $rotated $rotated.Length) -ne $previousHash -and $rotated.Length -gt 0) {
        $rotatedOffset = 0
        $pcNote = "Desktop log rotated during capture; both segments included."
        if ($rotated.Length -ge $offset -and (Get-LogHash $rotated $offset) -eq $initialHash) {
            $rotatedOffset = $offset
        } elseif ($offset -gt 0) {
            $pcNote = "Desktop log rotated more than once or was replaced; only surviving new bytes included."
        }
        $pcLog.Write($rotated, $rotatedOffset, $rotated.Length - $rotatedOffset)
        $activeOffset = 0
    } elseif ($active.Length -lt $offset -or (Get-LogHash $active $offset) -ne $initialHash) {
        $activeOffset = 0
        $pcNote = "Desktop log was truncated or replaced; only surviving new bytes included."
    }
    $pcLog.Write($active, $activeOffset, $active.Length - $activeOffset)
    if ($pcLog.Length -eq 0) { $pcNote += " No new desktop log bytes found." }
} finally {
    $pcLog.Dispose()
}

if (Test-Path -LiteralPath $adbErrors) {
    $logcatError = Get-Content -LiteralPath $adbErrors -Raw
    if ($deviceSerial -and $logcatError) { $logcatError = $logcatError.Replace($deviceSerial, "<serial>") }
    if ($logcatError) { $androidNote += " adb stderr: $($logcatError.Trim())" }
    Remove-Item -LiteralPath $adbErrors
}
if (-not (Test-Path -LiteralPath $androidLog)) { Set-Content -LiteralPath $androidLog -Value $androidNote -Encoding UTF8 }

$revision = "unavailable"
if (Get-Command git -CommandType Application -ErrorAction SilentlyContinue) {
    $head = & git -C $root rev-parse HEAD 2>$null
    if ($LASTEXITCODE -eq 0) { $revision = $head }
}
@(
    "Start UTC: $($start.UtcDateTime.ToString('o'))"
    "Start local: $($start.ToString('o'))"
    "End UTC: $($end.UtcDateTime.ToString('o'))"
    "End local: $($end.ToString('o'))"
    "OS: $([Environment]::OSVersion.VersionString)"
    "Git revision: $revision"
    "Desktop start byte offset: $offset"
    "PC: $pcNote"
    "ADB model: $deviceModel"
    "Command: $logcatCommand"
    "Android: $androidNote"
) | Set-Content -LiteralPath (Join-Path $OutDir "meta.txt") -Encoding UTF8
Write-Host "Capture saved to $OutDir"
Write-Host "Skim android.log before sharing it publicly."
