# SPDX-License-Identifier: GPL-3.0-or-later
<#
.SYNOPSIS
  Runs the desktop app's QML tests (desktop/app/tests/qml/tst_*.qml).

.DESCRIPTION
  Puts the app's shared components and its Theme, Tokens and Icons
  singletons in a QML module named app.nectarlink under target/qml-tests,
  with the stubs in desktop/app/tests/qml/stubs standing in for the Rust
  singletons they read, and runs qmltestrunner over the tests, off screen.
  Needs Qt (qmake on PATH, or QT_ROOT_DIR / -QtRoot).
#>
param(
    [string]$QtRoot
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot

if (-not $QtRoot) { $QtRoot = $env:QT_ROOT_DIR }
if (-not $QtRoot) {
    $qmake = Get-Command qmake6, qmake -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($qmake) { $QtRoot = Split-Path -Parent (Split-Path -Parent $qmake.Source) }
}
if (-not $QtRoot) { $QtRoot = 'C:\Qt\6.12.0\msvc2022_64' }
$runner = Join-Path $QtRoot 'bin\qmltestrunner.exe'
if (-not (Test-Path $runner)) { throw "qmltestrunner not found under $QtRoot; pass -QtRoot" }

$qml = Join-Path $repo 'desktop\app\qml'
$tests = Join-Path $repo 'desktop\app\tests\qml'
$imports = Join-Path $repo 'target\qml-tests'
$module = Join-Path $imports 'app\nectarlink'
if (Test-Path $imports) { Remove-Item -Recurse -Force $imports }
New-Item -ItemType Directory -Force $module | Out-Null

$singletons = @('Theme', 'Tokens', 'Icons', 'Links')
foreach ($name in $singletons) { Copy-Item (Join-Path $qml "$name.qml") $module }
$components = Get-ChildItem (Join-Path $qml 'components') -Filter *.qml
$components | Copy-Item -Destination $module
Copy-Item (Join-Path $qml 'IslandWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\NotificationsPage.qml') $module
Copy-Item (Join-Path $qml 'MediaFlyoutWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\MessagesPage.qml') $module
Copy-Item (Join-Path $qml 'pages\PhotosPage.qml') $module
Copy-Item (Join-Path $qml 'MirrorWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\AppsPage.qml') $module
$stubs = Get-ChildItem (Join-Path $tests 'stubs') -Filter *.qml
$stubs | Copy-Item -Destination $module
# Stand-ins for the app's C++ items, such as the mirror window's VideoView.
$itemStubs = Get-ChildItem (Join-Path $tests 'stubs\items') -Filter *.qml
$itemStubs | Copy-Item -Destination $module

$lines = @('module app.nectarlink')
foreach ($name in $singletons + @($stubs | ForEach-Object BaseName)) {
    $lines += "singleton $name 1.0 $name.qml"
}
foreach ($component in $components) {
    $lines += "$($component.BaseName) 1.0 $($component.Name)"
}
foreach ($item in $itemStubs) {
    $lines += "$($item.BaseName) 1.0 $($item.Name)"
}
$lines += 'IslandWindow 1.0 IslandWindow.qml'
$lines += 'NotificationsPage 1.0 NotificationsPage.qml'
$lines += 'MediaFlyoutWindow 1.0 MediaFlyoutWindow.qml'
$lines += 'MessagesPage 1.0 MessagesPage.qml'
$lines += 'PhotosPage 1.0 PhotosPage.qml'
$lines += 'MirrorWindow 1.0 MirrorWindow.qml'
$lines += 'AppsPage 1.0 AppsPage.qml'
[System.IO.File]::WriteAllLines((Join-Path $module 'qmldir'), $lines)

$env:PATH = "$(Join-Path $QtRoot 'bin');$env:PATH"
$failed = $false
foreach ($t in Get-ChildItem $tests -Filter 'tst_*.qml') {
    $log = Join-Path $imports "$($t.BaseName).txt"
    & $runner -platform offscreen -import $imports -input $t.FullName -o "$log,txt"
    $code = $LASTEXITCODE
    Write-Host ("==== {0}: exit {1} (0x{2:X8})" -f $t.Name, $code, $code)
    if (Test-Path $log) { Get-Content $log | Where-Object { $_ -notmatch '^PASS' } | Write-Host }
    if ($code -ne 0) { $failed = $true }
}
if ($failed) { throw "QML tests failed" }
