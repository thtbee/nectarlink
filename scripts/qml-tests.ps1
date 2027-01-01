# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Runs the desktop app's QML tests (desktop/app/tests/qml/tst_*.qml).

.DESCRIPTION
  Puts the app's shared components and its Theme, Tokens and Icons
  singletons in a QML module named app.nectarlink under target/qml-tests,
  with the stubs in desktop/app/tests/qml/stubs standing in for the Rust
  singletons they read, and runs qmltestrunner over the tests, off screen.
  The tests mostly wait for the app's own timers, so they run in up to four
  groups side by side. Each group's results are in target/qml-tests.
  Needs Qt (qmake on PATH, or QT_ROOT_DIR / -QtRoot).
  With -Pictures it also draws Home with its cards, in a window, and keeps the
  pictures in target/qml-tests/pictures: look at them before a release.
#>
param(
    [string]$QtRoot,
    [switch]$Pictures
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

$singletons = @('Theme', 'Tokens', 'Icons', 'StrokeIcons', 'Links', 'ModalStack', 'Format', 'Iphone')
foreach ($name in $singletons) { Copy-Item (Join-Path $qml "$name.qml") $module }
$components = Get-ChildItem (Join-Path $qml 'components') -Filter *.qml
$components | Copy-Item -Destination $module
Copy-Item (Join-Path $qml 'IslandWindow.qml') $module
Copy-Item (Join-Path $qml 'LaserDot.qml') $module
Copy-Item (Join-Path $qml 'LaserOverlay.qml') $module
Copy-Item (Join-Path $qml 'pages\NotificationsPage.qml') $module
Copy-Item (Join-Path $qml 'MediaFlyoutWindow.qml') $module
Copy-Item (Join-Path $qml 'ShelfWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\MessagesPage.qml') $module
Copy-Item (Join-Path $qml 'pages\PhotosPage.qml') $module
Copy-Item (Join-Path $qml 'MirrorWindow.qml') $module
Copy-Item (Join-Path $qml 'PcScreenWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\AdbPage.qml') $module
Copy-Item (Join-Path $qml 'pages\AppsPage.qml') $module
Copy-Item (Join-Path $qml 'CameraWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\SettingsPage.qml') $module
Copy-Item (Join-Path $qml 'pages\DeckPage.qml') $module
Copy-Item (Join-Path $qml 'pages\HomePage.qml') $module
Copy-Item (Join-Path $qml 'pages\CallsPage.qml') $module
Copy-Item (Join-Path $qml 'pages\ChatPage.qml') $module
Copy-Item (Join-Path $qml 'EdgeDropWindow.qml') $module
Copy-Item (Join-Path $qml 'pages\WalkthroughPage.qml') $module
Copy-Item (Join-Path $qml 'pages\WelcomePage.qml') $module
# The walkthrough's Pair step shows it.
Copy-Item (Join-Path $qml 'pages\PairingPanel.qml') $module
$stubs = Get-ChildItem (Join-Path $tests 'stubs') -Filter *.qml
$stubs | Copy-Item -Destination $module
# Stand-ins for the app's C++ items, such as the mirror window's VideoView.
$itemStubs = Get-ChildItem (Join-Path $tests 'stubs\items') -Filter *.qml
$itemStubs | Copy-Item -Destination $module

# And for Quickshell, which the guide's lock screen example runs in.
Copy-Item -Recurse (Join-Path $tests 'stubs\quickshell\Quickshell') $imports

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
$lines += 'LaserDot 1.0 LaserDot.qml'
$lines += 'LaserOverlay 1.0 LaserOverlay.qml'
$lines += 'NotificationsPage 1.0 NotificationsPage.qml'
$lines += 'MediaFlyoutWindow 1.0 MediaFlyoutWindow.qml'
$lines += 'ShelfWindow 1.0 ShelfWindow.qml'
$lines += 'MessagesPage 1.0 MessagesPage.qml'
$lines += 'PhotosPage 1.0 PhotosPage.qml'
$lines += 'MirrorWindow 1.0 MirrorWindow.qml'
$lines += 'PcScreenWindow 1.0 PcScreenWindow.qml'
$lines += 'AdbPage 1.0 AdbPage.qml'
$lines += 'AppsPage 1.0 AppsPage.qml'
$lines += 'CameraWindow 1.0 CameraWindow.qml'
$lines += 'SettingsPage 1.0 SettingsPage.qml'
$lines += 'DeckPage 1.0 DeckPage.qml'
$lines += 'HomePage 1.0 HomePage.qml'
$lines += 'CallsPage 1.0 CallsPage.qml'
$lines += 'WelcomePage 1.0 WelcomePage.qml'
$lines += 'ChatPage 1.0 ChatPage.qml'
$lines += 'EdgeDropWindow 1.0 EdgeDropWindow.qml'
$lines += 'WalkthroughPage 1.0 WalkthroughPage.qml'
$lines += 'PairingPanel 1.0 PairingPanel.qml'
[System.IO.File]::WriteAllLines((Join-Path $module 'qmldir'), $lines)

$env:PATH = "$(Join-Path $QtRoot 'bin');$env:PATH"
# The app's own fonts on every machine: off screen, Qt finds the system's on
# some and none on others, and text is a box a character without one.
$env:QT_QPA_FONTDIR = Join-Path $repo 'assets\fonts'

# qmltestrunner takes one folder, so each group gets a copy of its tests, as
# deep in a small copy of the repository as in the real one: some reach for
# ../../qml, or the fonts and the guide's example in ../../../..
$run = Join-Path $imports 'run'
foreach ($files in 'assets\fonts\*.ttf', 'assets\icons\*.ttf') {
    $to = Join-Path $run (Split-Path -Parent $files)
    New-Item -ItemType Directory -Force $to | Out-Null
    Copy-Item (Join-Path $repo $files) $to
}
New-Item -ItemType Directory -Force (Join-Path $run 'desktop\app\tests') | Out-Null
Copy-Item -Recurse $qml (Join-Path $run 'desktop\app\qml')
New-Item -ItemType Directory -Force (Join-Path $run 'docs\guide\examples') | Out-Null
Copy-Item (Join-Path $repo 'docs\guide\examples\*.qml') (Join-Path $run 'docs\guide\examples')

# About how long the slow ones take, in seconds, to spread them evenly. One
# that's missing here only makes its group a little longer.
$slow = @{
    tst_settingspage = 23; tst_islandwindow = 16; tst_phonecontroltoggles = 13; tst_mirrorwindow = 10
    tst_messagesmanage = 9; tst_homelayout = 8; tst_homepage = 7; tst_wheelscroll = 5; tst_shelfwindow = 5
    tst_scrollrail = 4; tst_webcamsources = 4; tst_starprompt = 4; tst_pagehost = 3; tst_segmented = 3
    tst_phonefiles = 3; tst_trayclickrows = 3; tst_toggle = 3; tst_nowplaying = 2; tst_messageslist = 2
    tst_railnavlist = 2; tst_phonecontrolssections = 2; tst_mirrordragtray = 2
}
$files = Get-ChildItem $tests -Filter 'tst_*.qml' | ForEach-Object {
    $seconds = if ($slow.ContainsKey($_.BaseName)) { $slow[$_.BaseName] } else { 0.5 }
    [pscustomobject]@{ Path = $_.FullName; Name = $_.Name; Seconds = $seconds }
}
$groups = @(1..[Math]::Min(4, [Environment]::ProcessorCount) | ForEach-Object {
    $folder = Join-Path $run "desktop\app\tests\group$_"
    New-Item -ItemType Directory -Force $folder | Out-Null
    Copy-Item -Recurse (Join-Path $tests 'pagehost') $folder
    [pscustomobject]@{ Number = $_; Folder = $folder; Seconds = 0.0; Results = Join-Path $imports "results-$_.txt"; Process = $null }
})
foreach ($file in $files | Sort-Object @{ Expression = 'Seconds'; Descending = $true }, Name) {
    $group = $groups | Sort-Object Seconds, Number | Select-Object -First 1
    Copy-Item $file.Path $group.Folder
    $group.Seconds += $file.Seconds
}

# The results go to files: CI's log doesn't show the runner's own output.
foreach ($group in $groups) {
    $arguments = '-platform', 'offscreen', '-import', "`"$imports`"", '-input', "`"$($group.Folder)`"",
        '-o', "`"$($group.Results),txt`""
    $group.Process = Start-Process $runner -ArgumentList $arguments -PassThru -NoNewWindow `
        -RedirectStandardError "$($group.Results).stderr"
    # Without the handle, ExitCode stays empty after the process exits.
    $null = $group.Process.Handle
}
$deadline = (Get-Date).AddMinutes(10)
$failed = @()
foreach ($group in $groups) {
    $left = [Math]::Max(0, [int]($deadline - (Get-Date)).TotalMilliseconds)
    $ended = $group.Process.WaitForExit($left)
    if (-not $ended) {
        $group.Process.Kill()
        $null = $group.Process.WaitForExit(10000)
    }
    $lines = @(if (Test-Path $group.Results) { Get-Content $group.Results })
    $totals = $lines -match '^Totals:'
    if ($ended -and $group.Process.ExitCode -eq 0 -and $totals) {
        Write-Host "Group $($group.Number): $totals"
        continue
    }
    $failed += $group.Number
    $lines | Write-Host
    if (Test-Path "$($group.Results).stderr") { Get-Content "$($group.Results).stderr" | Write-Host }
    $why = if ($ended) { "exit code $($group.Process.ExitCode)" } else { 'still running after 10 minutes' }
    Write-Host "Group $($group.Number) failed: $why"
}
if ($failed) { throw "QML tests failed (group $($failed -join ', '))" }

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

# Home as people see it, in a real window: off screen, some of it isn't drawn.
if ($Pictures) {
    $drawn = Join-Path $imports 'pictures'
    New-Item -ItemType Directory -Force $drawn | Out-Null
    $pictureResults = Join-Path $imports 'picture-results.txt'
    Push-Location $drawn
    try {
        & $runner -import $imports -input (Join-Path $tests 'pictures') -o "-,txt" -o "$pictureResults,txt"
        $pictureExit = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($pictureExit -ne 0) {
        if (Test-Path $pictureResults) { Get-Content $pictureResults }
        throw "couldn't draw Home"
    }
}

# With each translation: that no text runs out of its row, sheet or panel.
# Qt's language tools (lrelease) come with Qt; without them only English runs.
$lrelease = Join-Path $QtRoot 'bin\lrelease.exe'
if (Test-Path $lrelease) {
    $languages = Join-Path $tests 'languages'
    $languageResults = Join-Path $imports 'language-results.txt'
    foreach ($ts in Get-ChildItem (Join-Path $repo 'desktop\app\i18n') -Filter 'nectarlink_*.ts') {
        $qm = Join-Path $imports "$($ts.BaseName).qm"
        & $lrelease -silent $ts.FullName -qm $qm
        if ($LASTEXITCODE -ne 0) { throw "couldn't compile $($ts.Name)" }
        & $runner -platform offscreen -translation $qm -import $imports -input $languages -o "-,txt" -o "$languageResults,txt"
        if ($LASTEXITCODE -ne 0) {
            if (Test-Path $languageResults) { Get-Content $languageResults }
            throw "text doesn't fit with $($ts.BaseName)"
        }
    }
} else {
    Write-Warning "lrelease not found under $QtRoot; the pages were checked in English only"
}
