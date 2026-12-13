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

$singletons = @('Theme', 'Tokens', 'Icons', 'StrokeIcons', 'Links', 'ModalStack')
foreach ($name in $singletons) { Copy-Item (Join-Path $qml "$name.qml") $module }
$components = Get-ChildItem (Join-Path $qml 'components') -Filter *.qml
$components | Copy-Item -Destination $module
Copy-Item (Join-Path $qml 'IslandWindow.qml') $module
Copy-Item (Join-Path $qml 'LaserOverlay.qml') $module
Copy-Item (Join-Path $qml 'pages\NotificationsPage.qml') $module
Copy-Item (Join-Path $qml 'MediaFlyoutWindow.qml') $module
Copy-Item (Join-Path $qml 'ShelfWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\MessagesPage.qml') $module
Copy-Item (Join-Path $qml 'pages\PhotosPage.qml') $module
Copy-Item (Join-Path $qml 'MirrorWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\AppsPage.qml') $module
Copy-Item (Join-Path $qml 'CameraWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\SettingsPage.qml') $module
Copy-Item (Join-Path $qml 'pages\DeckPage.qml') $module
Copy-Item (Join-Path $qml 'pages\HomePage.qml') $module
Copy-Item (Join-Path $qml 'pages\ChatPage.qml') $module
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
$lines += 'LaserOverlay 1.0 LaserOverlay.qml'
$lines += 'NotificationsPage 1.0 NotificationsPage.qml'
$lines += 'MediaFlyoutWindow 1.0 MediaFlyoutWindow.qml'
$lines += 'ShelfWindow 1.0 ShelfWindow.qml'
$lines += 'MessagesPage 1.0 MessagesPage.qml'
$lines += 'PhotosPage 1.0 PhotosPage.qml'
$lines += 'MirrorWindow 1.0 MirrorWindow.qml'
$lines += 'AppsPage 1.0 AppsPage.qml'
$lines += 'CameraWindow 1.0 CameraWindow.qml'
$lines += 'SettingsPage 1.0 SettingsPage.qml'
$lines += 'DeckPage 1.0 DeckPage.qml'
$lines += 'HomePage 1.0 HomePage.qml'
$lines += 'ChatPage 1.0 ChatPage.qml'
[System.IO.File]::WriteAllLines((Join-Path $module 'qmldir'), $lines)

$env:PATH = "$(Join-Path $QtRoot 'bin');$env:PATH"
# The results also go to a file: CI's log doesn't show the runner's own output.
$results = Join-Path $imports 'results.txt'
& $runner -platform offscreen -import $imports -input $tests -o "-,txt" -o "$results,txt"
if ($LASTEXITCODE -ne 0) {
    if (Test-Path $results) { Get-Content $results }
    throw "QML tests failed"
}

# A window moved to a monitor with another scale (#1260): the tests in scale/
# run again with two screens, the second at twice the scale. The platform's
# options are split at ':', so the screens file is named from its own folder.
$scale = Join-Path $tests 'scale'
$scaleResults = Join-Path $imports 'scale-results.txt'
Push-Location $scale
try {
    & $runner -platform offscreen:configfile=screens.json -import $imports -input $scale -o "-,txt" -o "$scaleResults,txt"
    $scaleExit = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($scaleExit -ne 0) {
    if (Test-Path $scaleResults) { Get-Content $scaleResults }
    throw "QML tests with two screens failed"
}
