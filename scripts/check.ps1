# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
    Runs the same checks as CI: formatting, lints, tests (the QML ones too),
    license headers, generated files and the dependency policy. Exits non-zero if any step
    fails.

.DESCRIPTION
    Every step runs even after a failure, so one run shows everything that
    needs fixing. Steps that need Qt (the desktop crates) use QMAKE or the
    qmake on PATH.

.PARAMETER Arm64
    Also cross-compiles the workspace for Windows ARM64.

.PARAMETER Android
    Also builds the Android app, runs its unit tests and lint (needs the Android
    SDK, NDK and cargo-ndk; see android/README.md).

.PARAMETER Fast
    Skips the slow steps (tests and the dependency audit).

.PARAMETER Core
    Runs what CI's Core job runs, with no Qt needed: format, Clippy and tests
    for the core crates, the log privacy and QML file list checks, the ffi's
    Kotlin bindings and the generated files. With -Fast, skips the tests.
    -Arm64 and -Android still opt in to their extra builds.

.EXAMPLE
    ./scripts/check.ps1
    ./scripts/check.ps1 -Arm64
.EXAMPLE
    ./scripts/check.ps1 -Core
#>
param(
    [switch]$Arm64,
    [switch]$Android,
    [switch]$Fast,
    [switch]$Core
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

$results = New-Object System.Collections.Generic.List[object]

function Invoke-Step {
    param([string]$Name, [scriptblock]$Body)
    Write-Host ""
    Write-Host "==> $Name" -ForegroundColor Cyan
    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    $ok = $true
    $global:LASTEXITCODE = 0 # a previous step's exit code must not leak in
    # Windows PowerShell turns a native tool's stderr (cargo's progress
    # output) into errors when output is redirected; judge by exit code.
    $ErrorActionPreference = "Continue"
    try {
        & $Body
        if ($LASTEXITCODE -ne 0) { $ok = $false }
    } catch {
        Write-Host $_ -ForegroundColor Red
        $ok = $false
    }
    $results.Add([pscustomobject]@{ Step = $Name; Ok = $ok; Seconds = [math]::Round($timer.Elapsed.TotalSeconds, 1) })
}

function Find-Python {
    # Windows' "python" from the Microsoft Store only says how to install it,
    # on stderr: under Stop, Windows PowerShell turns that into an error.
    $ErrorActionPreference = "Continue"
    foreach ($name in @("python", "python3", "py")) {
        $command = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $command) { continue }
        $options = @()
        if ($name -eq "py") { $options = @("-3") }
        & $command.Source @options -c "import sys; sys.exit(sys.version_info.major != 3)" 2>$null
        if ($LASTEXITCODE -eq 0) { return @($command.Source) + $options }
    }
}

try {
    Invoke-Step "Format" { cargo fmt --all --check }
    if ($Core) {
        # Keep in sync with CORE_CRATES in .github/workflows/ci.yml.
        $coreCrates = @(
            "-p", "nectarlink-protocol", "-p", "nectarlink-feed-signature", "-p", "nectarlink-core",
            "-p", "nectarlink-actions", "-p", "nectarlink-mcp", "-p", "nectarlink-ffi",
            "-p", "nectarlink-cli", "-p", "nectarlink-adb", "-p", "nectarlink-desktop-logic", "-p", "xtask"
        )
        Invoke-Step "Core Clippy" { cargo clippy --locked @coreCrates --all-targets -- -D warnings }
        if (-not $Fast) {
            Invoke-Step "Core tests" { cargo test --locked @coreCrates }
        }
    } else {
        Invoke-Step "Clippy" { cargo clippy --workspace --all-targets --locked -- -D warnings }
    }
    if (-not ($Fast -or $Core)) {
        Invoke-Step "Tests" { cargo test --workspace --locked }
        Invoke-Step "QML tests" { & (Join-Path $PSScriptRoot "qml-tests.ps1") }
    }
    Invoke-Step "License headers" { & (Join-Path $PSScriptRoot "check-headers.ps1") }
    if ($Core) {
        Invoke-Step "Generated tokens" { cargo xtask tokens --check }
        Invoke-Step "Generated strings" { cargo xtask strings --check }
        Invoke-Step "Generated icons" { cargo xtask icons --check }
        Invoke-Step "Generated capabilities" { cargo xtask capabilities --check }

    } else {
        Invoke-Step "Generated files" {
            cargo xtask tokens --check
            if ($LASTEXITCODE -eq 0) { cargo xtask strings --check }
            if ($LASTEXITCODE -eq 0) { cargo xtask icons --check }
            if ($LASTEXITCODE -eq 0) { cargo xtask capabilities --check }
        }
    }

    $python = @(Find-Python)
    if ($python.Count -gt 0) {
        $pythonExe = $python[0]
        $pythonOptions = @($python | Select-Object -Skip 1)
        Invoke-Step "Log privacy" {
            & $pythonExe @pythonOptions -m unittest discover -s .github/scripts -p "test_*.py"
            if ($LASTEXITCODE -eq 0) { & $pythonExe @pythonOptions .github/scripts/check_log_privacy.py }
        }
        Invoke-Step "What's new in Chinese" { & $pythonExe @pythonOptions .github/scripts/whats_new_zh.py }
        Invoke-Step "Move check and QML files" {
            & $pythonExe @pythonOptions scripts/move-check.py --self-test
            if ($LASTEXITCODE -eq 0) { & $pythonExe @pythonOptions scripts/record-moves.py --self-test }
            if ($LASTEXITCODE -eq 0) { & $pythonExe @pythonOptions scripts/check-qml-files.py }
        }
        Invoke-Step "QML mirroring" {
            & $pythonExe @pythonOptions scripts/check-qml-mirroring.py --self-test
            if ($LASTEXITCODE -eq 0) { & $pythonExe @pythonOptions scripts/check-qml-mirroring.py }
        }
        Invoke-Step "FFI Kotlin bindings" { & $pythonExe @pythonOptions core/nectarlink-ffi/check-bindings.py }
    } else {
        # CI runs these, so the local run doesn't pass without them.
        Invoke-Step "Python checks" { throw "Python 3 wasn't found: the log privacy, QML file and ffi binding checks need it." }
    }

    if (-not ($Fast -or $Core)) {
        Invoke-Step "Dependency policy" {
            if (-not (Get-Command cargo-deny -ErrorAction SilentlyContinue)) {
                throw "cargo-deny is not installed: cargo install --locked cargo-deny"
            }
            $output = cargo deny --log-level error check 2>&1 | Out-String
            if ($LASTEXITCODE -ne 0 -and $output -match "unable to access|Could not resolve host|failed to fetch") {
                # Offline: check against the advisories fetched last time.
                Write-Host "  advisory database unreachable; using the cached copy" -ForegroundColor Yellow
                $output = cargo deny --offline --log-level error check 2>&1 | Out-String
            }
            Write-Host $output.Trim()
        }
    }
    if ($Arm64) {
        Invoke-Step "ARM64 build" {
            $previous = $env:QMAKE
            try {
                $env:QMAKE = & (Join-Path $PSScriptRoot "qmake-arm64.ps1")
                cargo build --workspace --release --locked --target aarch64-pc-windows-msvc
            } finally {
                $env:QMAKE = $previous
            }
        }
    }
    if ($Android) {
        Invoke-Step "Android" {
            Push-Location (Join-Path $root "android")
            try {
                if ($IsLinux -or $IsMacOS) {
                    if (-not $env:JAVA_HOME) {
                        foreach ($candidate in @("/opt/android-studio/jbr", "$HOME/android-studio/jbr", "/usr/lib/jvm/java-21-openjdk-amd64", "/usr/lib/jvm/java-17-openjdk-amd64")) {
                            if (Test-Path $candidate) { $env:JAVA_HOME = $candidate; break }
                        }
                    }
                    & ./gradlew --console=plain -q testGithubDebugUnitTest testPlayDebugUnitTest testFdroidDebugUnitTest lintGithubDebug lintPlayDebug lintFdroidDebug assembleGithubDebug
                } else {
                    if (-not $env:JAVA_HOME) { $env:JAVA_HOME = "C:\Program Files\Android\Android Studio\jbr" }
                    & .\gradlew.bat --console=plain -q testGithubDebugUnitTest testPlayDebugUnitTest testFdroidDebugUnitTest lintGithubDebug lintPlayDebug lintFdroidDebug assembleGithubDebug
                }
            } finally {
                Pop-Location
            }
        }
    }
} finally {
    Pop-Location
}

Write-Host ""
$results | Format-Table -AutoSize @{ L = "Step"; E = { $_.Step } }, @{ L = "Result"; E = { if ($_.Ok) { "ok" } else { "FAILED" } } }, @{ L = "Time (s)"; E = { $_.Seconds } }
$failed = @($results | Where-Object { -not $_.Ok }).Count
if ($failed -gt 0) {
    Write-Host "$failed step(s) failed." -ForegroundColor Red
    exit 1
}
Write-Host "All checks passed." -ForegroundColor Green
