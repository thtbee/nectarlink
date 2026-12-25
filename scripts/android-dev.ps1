# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
    Builds a single-ABI Android debug APK, installs it and tails NectarLink logs.

.PARAMETER Abi
    Android ABI to build. Defaults to arm64-v8a.
.PARAMETER Flavor
    Debug flavor: github (default), play or fdroid.
.PARAMETER Serial
    ADB device serial, as shown by adb devices.
.PARAMETER NoBuild
    Reuses an existing debug APK.
.PARAMETER NoInstall
    Skips APK installation.
.PARAMETER NoLogcat
    Skips the log tail. Otherwise press Ctrl+C to stop it.
.PARAMETER Launch
    Opens NectarLink on the device after any install.
.PARAMETER DryRun
    Prints the commands without checking for a device or build tools.

.NOTES
    A debug build is signed with the debug key, so it can't replace a
    NectarLink installed from a release: the install fails and leaves that
    one as it is. Use an emulator or a test phone.

.EXAMPLE
    ./scripts/android-dev.ps1 -Launch
.EXAMPLE
    ./scripts/android-dev.ps1 -Abi x86_64 -Serial emulator-5554 -NoLogcat -DryRun
#>
param(
    [ValidateSet("arm64-v8a", "x86_64", "armeabi-v7a", "x86")][string]$Abi = "arm64-v8a",
    [ValidateSet("github", "play", "fdroid")][string]$Flavor = "github",
    [ValidatePattern('^[\w.:%\[\]-]+$')][string]$Serial,
    [switch]$NoBuild,
    [switch]$NoInstall,
    [switch]$NoLogcat,
    [switch]$Launch,
    [switch]$DryRun
)
$ErrorActionPreference = "Stop"
$android = Join-Path (Split-Path -Parent $PSScriptRoot) "android"
$adbTarget = @()
if ($Serial) { $adbTarget = @("-s", $Serial) }

function Invoke-DevCommand {
    param([string]$Command, [string[]]$Arguments, [string]$Failure)
    $display = @($Command) + $Arguments | ForEach-Object {
        if ($_ -match '^[\w./:\\=-]+$') { $_ } else { "'" + $_.Replace("'", "''") + "'" }
    }
    Write-Host ("& " + ($display -join " "))
    if ($DryRun) { return }

    # Native tools may write progress to stderr under Windows PowerShell.
    $ErrorActionPreference = "Continue"
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Failure (exit $LASTEXITCODE)." }
}

if (-not $NoInstall -or -not $NoLogcat -or $Launch) {
    if (-not $DryRun -and -not (Get-Command adb -CommandType Application -ErrorAction SilentlyContinue)) {
        throw "adb was not found. Add Android SDK platform-tools to PATH."
    }
    $deviceError = "No usable Android device. Connect and authorize one, or use -Serial if several are attached"
    $state = Invoke-DevCommand adb ($adbTarget + "get-state") $deviceError
    if (-not $DryRun -and $state -ne "device") { throw $deviceError }
}

$Abi = $Abi.ToLowerInvariant()
$Flavor = $Flavor.ToLowerInvariant()
$task = "assemble" + $Flavor.Substring(0, 1).ToUpperInvariant() + $Flavor.Substring(1) + "Debug"
$apk = Join-Path $android "app/build/outputs/apk/$Flavor/debug/app-$Flavor-debug.apk"
if (-not $NoBuild) {
    $javaHome = $env:JAVA_HOME
    $gradle = if ($IsLinux -or $IsMacOS) { "./gradlew" } else { ".\gradlew.bat" }
    Push-Location $android
    try {
        if ($DryRun) {
            Write-Host ("Build directory: $android")
        } elseif (-not $javaHome) {
            if ($IsLinux -or $IsMacOS) {
                foreach ($candidate in @("/opt/android-studio/jbr", "$HOME/android-studio/jbr", "/usr/lib/jvm/java-21-openjdk-amd64", "/usr/lib/jvm/java-17-openjdk-amd64")) {
                    if (Test-Path $candidate) { $env:JAVA_HOME = $candidate; break }
                }
            } else {
                $candidate = "C:\Program Files\Android\Android Studio\jbr"
                if (Test-Path $candidate) { $env:JAVA_HOME = $candidate }
            }
        }
        Invoke-DevCommand $gradle @("--console=plain", $task, "-Pnectarlink.abis=$Abi") "The Android debug build failed"
    } finally {
        $env:JAVA_HOME = $javaHome
        Pop-Location
    }
}

if (-not $NoInstall) {
    if (-not $DryRun -and -not (Test-Path -LiteralPath $apk -PathType Leaf)) {
        throw "APK not found at $apk. Build this flavor before using -NoBuild."
    }
    Invoke-DevCommand adb ($adbTarget + @("install", "-r", $apk)) "APK installation failed"
}
if ($Launch) {
    Invoke-DevCommand adb ($adbTarget + @("shell", "am", "start", "-W", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "-p", "app.nectarlink")) "NectarLink did not launch"
}
if (-not $NoLogcat) {
    # Everything the running app logs (its screens use many tags); before it
    # runs, the core's and unlock's own tags.
    $filter = @("Nectarlink:V", "NectarLinkUnlock:V", "*:S")
    if (-not $DryRun) {
        $ErrorActionPreference = "Continue"
        $appPid = (& adb @adbTarget shell pidof -s app.nectarlink 2>$null | Out-String).Trim()
        $ErrorActionPreference = "Stop"
        if ($appPid -match '^\d+$') { $filter = @("--pid=$appPid") }
    }
    Invoke-DevCommand adb ($adbTarget + @("logcat", "-v", "threadtime", "-T", "1") + $filter) "Logcat stopped with an error"
}
