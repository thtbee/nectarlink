# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Whole updates with builds that don't work: the real setup and the real updater, with a small
  stand-in for the app (desktop/update/examples/fake_app.rs), a feed in a folder and a key made for
  the test. For .github/workflows/updater.yml (needs admin; installs and removes NectarLink and
  adds an account), never for a PC somebody uses.

.DESCRIPTION
  -Part picks what to run, so parts can go on machines of their own:
  trial     builds that crash, hang, miss a DLL or can't use the data when they're tried, and one
            that's put off or that nobody tries
  return    builds that only fail once installed: the version before comes back, nightlies too
  refused   asking to go back when that isn't allowed, also from another account
  cut-off   the updater ended at each step of the swap, and of the way back; from a PC with no
            updater yet; with a file held when it goes on; setup ended after the swap
  held      a file another program has open, and a full drive, also in a folder of the user's own
  updaters  an old updater handing over to a new one, and a new one that's gone, broken or half
            written
  blocked   an app that's gone or can't be started once it's installed
  without   a later version that doesn't have this updater, by itself, by hand and with winget, and
            one after that which has it again. Needs -OldInstaller
  only-me   a copy for one account beside one for everyone: installed, updated, taken back, cut off
            and removed without the other one noticing; and by an account without administrator
            rights
  runtime   a PC without the Visual C++ runtime. It's taken out of Windows and not put back
#>
param(
    [Parameter(Mandatory)]
    [ValidateSet('trial', 'return', 'refused', 'cut-off', 'held', 'updaters', 'blocked', 'without', 'only-me', 'runtime')]
    [string]$Part,
    # nectarlink-updater.exe and fake_app.exe, built with the feature test-feed.
    [Parameter(Mandatory)][string]$Updater,
    [Parameter(Mandatory)][string]$FakeApp,
    # desktop/installer of a version without the updater (0.1.8-nightly.9 or older).
    [string]$OldInstaller
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if (-not $env:CI) { throw 'this installs and removes NectarLink: only for CI' }
$repo = Split-Path -Parent $PSScriptRoot
$work = Join-Path $env:RUNNER_TEMP 'updater-test'
New-Item -ItemType Directory -Force $work | Out-Null
$dir = Join-Path $env:ProgramFiles 'Nectarlink'
$exe = Join-Path $dir 'nectarlink-desktop.exe'
$data = Join-Path $env:LOCALAPPDATA 'Nectarlink'
$shared = Join-Path $env:ProgramData 'Nectarlink'
$feedDir = 'C:\nectarlink-test-feed'
$key = 'HKLM:\Software\Nectarlink'
$uninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink'
$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) { $makensis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
$old = '0.1.9'
$oldestOk = (Get-Content (Join-Path $repo '.github\scripts\oldest-ok.txt') -Raw).Trim()

function Check($what, [bool]$ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "  ok: $what"
}
# Looks until it's so. A look that fails counts as no: files, tasks and processes come and go meanwhile.
function WaitUntil($what, [int]$seconds, [scriptblock]$done) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ($true) {
        $wrong = ''
        try { if (& $done) { return } } catch { $wrong = ": $_" }
        if ((Get-Date) -gt $deadline) { throw "FAILED: $what (not within $seconds s$wrong)" }
        Start-Sleep -Milliseconds 300
    }
}
function WaitFor($what, [int]$seconds, [scriptblock]$done) {
    WaitUntil $what $seconds $done
    Write-Host "  ok: $what"
}
# A file others write and replace: they may, while it's read here.
function ReadText([string]$path) {
    $file = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite, Delete')
    try { [IO.StreamReader]::new($file).ReadToEnd() } finally { $file.Dispose() }
}
function Value([string]$name, [string]$from = $key) {
    $item = Get-ItemProperty $from -ErrorAction SilentlyContinue
    if ($item -and $item.PSObject.Properties[$name]) { $item.$name }
}
function Installed { Value 'DisplayVersion' $uninstallKey }
function Result {
    for ($try = 0; $try -lt 10; $try++) {
        try { return ReadText (Join-Path $dir 'update-result.json') | ConvertFrom-Json } catch { Start-Sleep -Milliseconds 50 }
    }
}
function Log { try { ReadText (Join-Path $dir 'update.log') } catch { '' } }
# How often the app was started, and with what.
function Starts([string]$like) {
    try { @((ReadText (Join-Path $data 'starts.txt')) -split "`r?`n" | Where-Object { $_ -like $like }) } catch { @() }
}
# By its name. Get-ScheduledTask lists every task of the PC first, and fails when any of them goes
# meanwhile, as the one that finishes updates does.
$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
function Task([string]$name) { try { $scheduler.GetFolder('\').GetTask($name) } catch { $null } }
function HasTask([string]$name) { $null -ne (Task $name) }
# Queued (2) or running (4).
function IsBusy([string]$name) { $task = Task $name; $task -and $task.State -in 2, 4 }
function WaitForTask([string]$name = 'Nectarlink Update') { WaitUntil "$name is done" 200 { -not (IsBusy $name) } }
# Starts it once it's done with what it was at: busy, it isn't started again. Then waits for this run.
function RunTask([string]$name = 'Nectarlink Update') {
    WaitForTask $name
    $script:taskRun = $null
    WaitUntil "$name starts" 20 { $script:taskRun = (Task $name).Run($null); $null -ne $script:taskRun }
    WaitUntil "$name is done" 200 {
        # Fails once this run is over.
        $over = try { $script:taskRun.Refresh(); $script:taskRun.State -notin 2, 4 } catch { $true }
        $over -and -not (IsBusy $name)
    }
}
# The copy of the updater that setup waits for in its last step, not the one that swaps the files.
function Registering { @(Get-CimInstance Win32_Process -Filter "Name='updater.exe'" | Where-Object CommandLine -like '*--register*') }
# As a shutdown would: setup and what it waits for.
function EndSetup($setup) {
    WaitFor 'setup got to its last steps' 60 { (Registering).Count -gt 0 }
    $setup | Stop-Process -Force
    Get-Process updater -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    WaitUntil 'setup is gone' 20 { -not (Get-Process updater -ErrorAction SilentlyContinue) -and $setup.HasExited }
}
function Running { @(Get-Process nectarlink-desktop -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) }
# Only the copy that's looked at.
function StopMine {
    WaitUntil 'the app ends' 30 { $left = Running; $left | Stop-Process -Force -ErrorAction SilentlyContinue; $left.Count -eq 0 }
}
function StopApps {
    WaitUntil 'the app and the updater end' 30 {
        $left = @(Get-Process nectarlink-desktop, nectarlink-updater* -ErrorAction SilentlyContinue)
        $left | Stop-Process -Force -ErrorAction SilentlyContinue
        $left.Count -eq 0
    }
}

# Two updaters that differ, as those of two releases do: what follows a program's own bytes is left
# alone by Windows.
$updaters = @{}
foreach ($letter in 'a', 'b') {
    $updaters[$letter] = Join-Path $work "nectarlink-updater-$letter.exe"
    Copy-Item $Updater $updaters[$letter]
    $file = [IO.File]::Open($updaters[$letter], 'Append')
    $file.WriteByte([byte][char]$letter)
    $file.Dispose()
}
# A new one beside the one in use, until it takes over.
function UpdaterPath([string]$letter) { Join-Path $dir "updater\nectarlink-updater-$letter.exe" }
# The one in use, whichever it is: the app and the tasks run this file.
function InUse { Join-Path $dir 'updater\nectarlink-updater.exe' }
function IsWhole([string]$letter) {
    (Test-Path (UpdaterPath $letter)) -and (Get-FileHash (UpdaterPath $letter)).Hash -eq (Get-FileHash $updaters[$letter]).Hash
}
# That's the updater in use.
function UsesUpdater([string]$letter) {
    (Test-Path (InUse)) -and (Get-FileHash (InUse)).Hash -eq (Get-FileHash $updaters[$letter]).Hash
}
# The three tasks, as setup registers them: all of them run the one in use.
function HasTasks {
    @('Nectarlink Update', 'Nectarlink Finish Update', 'Nectarlink Watch Update' | Where-Object {
        $task = Task $_
        $task -and $task.Definition.Actions.Item(1).Path.Trim('"') -eq (InUse)
    }).Count -eq 3
}
# What the task runs at a sign-in ends at once when there's nothing to watch.
function NothingToWatch { (Start-Process (InUse) -ArgumentList '--watch' -PassThru).WaitForExit(8000) }
# A shutdown ends the task that finishes updates too, until the next start.
function HoldFinish { Set-Content (Join-Path $feedDir 'hold-finish') '' }
function NextStart {
    WaitForTask 'Nectarlink Finish Update'
    Remove-Item (Join-Path $feedDir 'hold-finish')
    (Task 'Nectarlink Finish Update').Run($null) | Out-Null
}
function Truncate([string]$path) { [IO.File]::WriteAllBytes($path, [IO.File]::ReadAllBytes($updaters['b'])[0..4095]) }

# Setup for a version that behaves as given. Built once.
$script:made = @{}
function Setup([string]$version, [string]$trial = 'ok', [string]$run = 'ok', [string]$canUse = '0', [int]$megabytes = 1, [switch]$MissingDll, [string]$oldest = $oldestOk, [switch]$Without) {
    # The version before has an updater of its own.
    $letter = if ($version -eq $old) { 'a' } else { 'b' }
    $id = "$letter-$version-$trial-$run-$canUse-$megabytes-$MissingDll-$oldest-$Without"
    if ($script:made[$id]) { return $script:made[$id] }
    $stage = Join-Path $work "stage-$id"
    New-Item -ItemType Directory -Force (Join-Path $stage 'platforms') | Out-Null
    Copy-Item $FakeApp (Join-Path $stage 'nectarlink-desktop.exe')
    if ($MissingDll) {
        # The same program, but one of the DLLs it's linked to has another name.
        $bytes = [IO.File]::ReadAllBytes((Join-Path $stage 'nectarlink-desktop.exe'))
        $text = [Text.Encoding]::Latin1.GetString($bytes)
        $at = $text.IndexOf('advapi32.dll', [StringComparison]::OrdinalIgnoreCase)
        if ($at -lt 0) { throw 'the stand-in has no DLL to leave out' }
        $bytes[$at] = [byte][char]'x'
        [IO.File]::WriteAllBytes((Join-Path $stage 'nectarlink-desktop.exe'), $bytes)
    }
    Set-Content (Join-Path $stage 'version.txt') $version
    Set-Content (Join-Path $stage 'behaviour.txt') "trial=$trial", "run=$run", "data=$canUse"
    Set-Content (Join-Path $stage 'Qt6Core.dll') "core of $version"
    Set-Content (Join-Path $stage 'platforms\qwindows.dll') "platform of $version"
    # A file only this version has: going back takes it out.
    Set-Content (Join-Path $stage "only-in-$version.dll") $version
    # Each kind of build in a folder of its own: they have the same name.
    New-Item -ItemType Directory -Force (Join-Path $work "setup-$id") | Out-Null
    $out = Join-Path $work "setup-$id\Nectarlink-$version-x64-setup.exe"
    & $makensis /V2 "/DVERSION=$(($version -split '-')[0])" /DBUILD=999 "/DDISPLAY_VERSION=$version" /DARCH=x64 "/DSTAGE=$stage" `
        "/DUNPACKED_MB=$megabytes" "/DUPDATER=$($updaters[$letter])" "/DUPDATER_NAME=nectarlink-updater-$letter.exe" "/DOLDEST_OK=$oldest" "/DICON=$script:icon" `
        "/DOUTFILE=$out" (Join-Path $(if ($Without) { $OldInstaller } else { Join-Path $repo 'desktop\installer' }) 'nectarlink.nsi') | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "makensis failed for $id" }
    $script:made[$id] = $out
    $out
}
# Any icon will do.
Add-Type -AssemblyName System.Drawing
$script:icon = Join-Path $work 'test.ico'
$stream = [IO.File]::Create($script:icon)
[Drawing.SystemIcons]::Application.Save($stream)
$stream.Dispose()

# Has the feed offer that setup, and leaves it where the app downloads it to.
function Offer([string]$setup, [string]$oldest = $oldestOk) {
    $name = Split-Path $setup -Leaf
    $version = $name -replace '^Nectarlink-(.+)-x64-setup\.exe$', '$1'
    $channel = if ($version -like '*-nightly.*') { 'nightly' } else { 'stable' }
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $feed = @{
        schema = 1; channel = $channel; version = $version; notes = "https://github.com/thtbee/nectarlink/releases/tag/v$version"
        files = @(@{ name = $name; url = "https://github.com/thtbee/nectarlink/releases/download/v$version/$name"
                sha256 = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower(); size = (Get-Item $setup).Length })
        oldest_ok = $oldest; seq = $now; signed_at = $now
    } | ConvertTo-Json -Depth 5
    $plain = Join-Path $work 'feed.json'
    [IO.File]::WriteAllText($plain, $feed)
    & $FakeApp --sign $channel $plain
    if ($LASTEXITCODE -ne 0) { throw "can't sign the feed" }
    Copy-Item $setup (Join-Path $shared 'updates')
}

function Uninstall {
    WaitForTask
    StopApps
    if (Test-Path (Join-Path $dir 'uninstall.exe')) {
        Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -Wait
        # It hands over to a copy of itself, which clears the registry after the folder.
        WaitFor 'the last test is uninstalled' 60 { -not (Test-Path $dir) -and -not (Test-Path $key) -and
            -not (Test-Path $uninstallKey) -and -not (Get-Process Un_*, Au_* -ErrorAction SilentlyContinue) }
    }
}
# A PC with the old version, its data, and the app running.
function Fresh([string]$canUse = '0') {
    Uninstall
    Remove-Item -Recurse -Force $data, $shared, $feedDir -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $data, $feedDir | Out-Null
    Set-Content (Join-Path $data 'data.txt') 'mine'
    $run = Start-Process (Setup $old -canUse $canUse) -ArgumentList '/S' -Wait -PassThru
    Check "$old is installed" ($run.ExitCode -eq 0 -and (Installed) -eq $old)
    Set-Content (Join-Path $shared 'update-channel') $(if ($old -like '*-nightly.*') { 'nightly' } else { 'stable' })
    Start-Process $exe
    WaitFor 'it runs' 20 { (Running).Count -eq 1 }
}
# What **Update** does, until the updater said how it ended.
function Update {
    WaitForTask
    # Into a file, not through a pipe: the app that's opened again inherits it, and a pipe only ends
    # when that app does.
    $said = Join-Path $work "update-$([Guid]::NewGuid()).txt"
    $run = Start-Process $exe -ArgumentList '--update' -PassThru -RedirectStandardOutput $said
    if (-not $run.WaitForExit(200000)) { throw 'FAILED: the app never handed over to the updater' }
    Get-Content $said | ForEach-Object { Write-Host "    $_" }
    WaitFor 'the update ended' 120 { $r = Result; $r -and $r.outcome -notin 'installing', 'unpacking', 'unpacked' }
    WaitForTask
}
# Starts the task with something asked for, and waits until it's done.
function AskTask([string]$ask) {
    WaitForTask
    $file = Join-Path $shared 'update-ask'
    $before = (Log).Length
    if ($ask) { Set-Content $file $ask -NoNewline }
    RunTask
    # Proof that it was this run: it took the question, or it wrote down what it found.
    WaitFor 'the task is done' 20 { -not (Test-Path $file) -and ($ask -or (Log).Length -gt $before) }
    WaitForTask
}
# Exactly the files of a version are there, and nothing of another.
function CheckWhole([string]$version) {
    WaitFor "every file is $version's" 15 {
        $only = @(Get-ChildItem $dir -Filter 'only-in-*' | ForEach-Object Name)
        (Get-Content (Join-Path $dir 'version.txt')) -eq $version -and
        (Get-Content (Join-Path $dir 'Qt6Core.dll')) -eq "core of $version" -and
        (Get-Content (Join-Path $dir 'platforms\qwindows.dll')) -eq "platform of $version" -and
        $only.Count -eq 1 -and $only[0] -eq "only-in-$version.dll"
    }
    # The result is there a moment before the last of it is cleared away.
    WaitFor 'nothing is left over' 15 {
        $left = @('new', 'new.version', 'undone', 'update.busy' | Where-Object { Test-Path (Join-Path $dir $_) })
        if ($left) { throw $left -join ', ' }
        $null -eq (Value 'Updating') -and -not (IsBusy 'Nectarlink Finish Update')
    }
}
# What makes the next update possible, and the way back.
function CheckRegistered {
    WaitFor 'its updater is there and the tasks run it' 15 { (Test-Path (InUse)) -and (HasTasks) }
}
function CheckOldStays([string]$what) {
    Check "${what}: $old is still installed" ((Installed) -eq $old)
    CheckWhole $old
    WaitFor 'and still runs' 15 { (Running).Count -ge 1 }
    Check 'its data is as it was' ((Get-Content (Join-Path $data 'data.txt')) -eq 'mine' -and -not (Test-Path (Join-Path $data 'trial')))
}

switch ($Part) {
    'trial' {
        foreach ($case in @(
                @{ Name = 'a build that crashes at once'; Args = @{ trial = 'crash' } },
                @{ Name = 'a build that hangs'; Args = @{ trial = 'hang' } },
                @{ Name = "a build that can't upgrade the data"; Args = @{ trial = 'database' } },
                @{ Name = 'a build that misses a DLL'; Args = @{ MissingDll = $true } })) {
            Write-Host "== $($case.Name)"
            Fresh
            $arguments = $case.Args
            Offer (Setup '0.1.10' @arguments)
            Update
            Check 'the result says so' ((Result).outcome -eq 'trial' -and (Result).to -eq '0.1.10')
            CheckOldStays $case.Name
        }
        Write-Host '== somebody uses the PC again'
        Fresh
        Offer (Setup '0.1.10')
        (Task 'Nectarlink Update').Run($null) | Out-Null
        WaitFor 'it is unpacked' 60 { (Result).outcome -eq 'unpacked' }
        Set-Content (Join-Path $shared 'update-trial') 'later 0.1.10' -NoNewline
        WaitFor 'the task does not wait any longer' 30 { (Result).outcome -eq 'put_off' }
        WaitForTask
        CheckOldStays 'put off'
        Update
        Check 'and it installs when asked for' ((Installed) -eq '0.1.10' -and (Result).outcome -eq 'worked')

        Write-Host '== nobody there to try it'
        Fresh
        Offer (Setup '0.1.10')
        (Task 'Nectarlink Update').Run($null) | Out-Null
        WaitFor 'it is unpacked' 60 { (Result).outcome -eq 'unpacked' }
        WaitFor 'the task gives up' 240 { (Result).outcome -eq 'no_answer' }
        WaitForTask
        CheckOldStays 'nobody there'
    }
    'return' {
        # once: the first start gets ready and crashes, and the others hang.
        foreach ($run in 'crash', 'hang', 'once') {
            Write-Host "== a build that passes its trial and then: $run"
            Fresh
            Offer (Setup '0.1.10' -run $run)
            Update
            WaitFor "$old comes back by itself" 180 { (Result).outcome -eq 'went_back' }
            WaitFor 'and is recorded' 30 { (Installed) -eq $old -and $null -eq (Value 'Updating') }
            WaitFor 'and opened' 60 { (Running).Count -ge 1 }
            CheckOldStays 'after going back'
            $starts = Starts '0.1.10 *'
            Check "after three starts ($($starts.Count))" ($starts.Count -eq 3)
            AskTask ''
            Check 'nothing is watched any more' (NothingToWatch)
            Check "the bad version isn't installed again" ((Result).outcome -eq 'refused' -and (Installed) -eq $old)
        }
        Write-Host '== and the next one is'
        Offer (Setup '0.1.11')
        Update
        Check '0.1.11 is installed' ((Installed) -eq '0.1.11' -and (Result).outcome -eq 'worked')
        CheckWhole '0.1.11'
        WaitFor 'it runs well' 60 { (Value 'RanWell') -eq 1 }
        Check 'nothing is watched any more' (NothingToWatch)
        Check "$old is kept" ((Value 'Previous') -eq $old -and (Get-Content (Join-Path $dir 'previous\version.txt')) -eq $old)

        Write-Host '== Go back'
        AskTask "back $old"
        Check "$old is back because the user wanted it" ((Result).outcome -eq 'taken_back' -and (Installed) -eq $old)
        CheckWhole $old

        Write-Host '== and with a recording to be saved first'
        Fresh
        StopApps
        Start-Process (Setup '0.1.10' -run 'saves') -ArgumentList '/S' -Wait
        Start-Process $exe
        WaitFor 'it records' 20 { (Get-Content (Join-Path $data 'recording.txt')) -eq 'recording' }
        AskTask "back $old"
        Check "$old is back" ((Result).outcome -eq 'taken_back' -and (Installed) -eq $old)
        Check 'and the recording was saved' ((Get-Content (Join-Path $data 'recording.txt')) -eq 'saved')

        Write-Host '== nightlies of one version'
        $old = '0.1.9-nightly.1'
        Fresh
        Offer (Setup '0.1.9-nightly.2' -run 'crash')
        Update
        WaitFor "$old comes back by itself" 180 { (Result).outcome -eq 'went_back' }
        WaitFor 'and is recorded' 30 { (Installed) -eq $old -and $null -eq (Value 'Updating') }
        WaitFor 'and opened' 60 { (Running).Count -ge 1 }
        CheckOldStays 'after going back'
        Offer (Setup '0.1.9-nightly.3')
        Update
        WaitFor '0.1.9-nightly.3 runs well' 60 { (Installed) -eq '0.1.9-nightly.3' -and (Value 'RanWell') -eq 1 }
        AskTask "back $old"
        Check "$old is back because the user wanted it" ((Result).outcome -eq 'taken_back' -and (Installed) -eq $old)
        CheckWhole $old
        $old = '0.1.9'

        Write-Host "== the version before can't use the data"
        Fresh -canUse '1'
        Offer (Setup '0.1.10' -run 'crash')
        Update
        WaitFor 'it gives up' 120 { (ReadText (Join-Path $data 'update-watch.json') | ConvertFrom-Json).no_way_back }
        Check 'and the new version stays' ((Installed) -eq '0.1.10')
        Check 'it knows why' (ReadText (Join-Path $data 'update-watch.json') | ConvertFrom-Json).cant_use_data

        Write-Host '== the version before is gone'
        Fresh
        Offer (Setup '0.1.10' -run 'hang')
        Update
        Remove-Item -Recurse -Force (Join-Path $dir 'previous')
        WaitFor 'it gives up' 120 { (ReadText (Join-Path $data 'update-watch.json') | ConvertFrom-Json).no_way_back }
        Check "and doesn't blame the data" (-not (ReadText (Join-Path $data 'update-watch.json') | ConvertFrom-Json).cant_use_data)
    }
    'refused' {
        Fresh
        Offer (Setup '0.1.10')
        Update
        WaitFor 'it runs well' 60 { (Value 'RanWell') -eq 1 }
        function Refused($what) {
            Check "$what is refused" ((Installed) -eq '0.1.10' -and (Get-Content (Join-Path $dir 'version.txt')) -eq '0.1.10')
        }
        foreach ($ask in 'back 0.1.7', 'back 0.1.8', 'back 0.1.10', "failed $old", 'back ..\..\x', ('back ' + '0' * 500)) {
            AskTask $ask
            Refused "'$($ask.Substring(0, [Math]::Min(20, $ask.Length)))'"
        }
        Write-Host '== below oldest_ok'
        Offer (Setup '0.1.10') '0.1.10'
        AskTask "back $old"
        Refused 'a version with a hole that was fixed since'
        # An older feed that doesn't say so any more changes nothing.
        Offer (Setup '0.1.10') '0.1.9'
        AskTask "back $old"
        Refused 'also after the feed forgets it'
        Remove-ItemProperty $key OldestOk

        Write-Host '== asked too long ago'
        $ask = Join-Path $shared 'update-ask'
        Set-Content $ask "back $old" -NoNewline
        (Get-Item $ask).LastWriteTimeUtc = [DateTime]::UtcNow.AddMinutes(-5)
        AskTask ''
        Refused 'a question nobody waits for any more'
        Check 'and it is gone' (-not (Test-Path $ask))

        Write-Host '== another account may ask, for the same and no more'
        $password = "Nl-$([Guid]::NewGuid())"
        New-LocalUser 'nltest' -Password (ConvertTo-SecureString $password -AsPlainText -Force) | Out-Null
        Add-LocalGroupMember -SID 'S-1-5-32-545' -Member 'nltest' -ErrorAction SilentlyContinue
        $other = [pscredential]::new('nltest', (ConvertTo-SecureString $password -AsPlainText -Force))
        function AsOther([string]$command) {
            $run = Start-Process cmd.exe -ArgumentList "/d /c $command" -Credential $other -WorkingDirectory 'C:\' -Wait -PassThru
            $run.ExitCode
        }
        Check "it can't change what's installed" ((AsOther "echo x > `"$dir\version.txt`"") -ne 0)
        Check "nor what's kept" ((AsOther "echo x > `"$dir\previous\version.txt`"") -ne 0)
        Check 'nor what the updater goes by' ((AsOther 'reg add HKLM\Software\Nectarlink /v Previous /d 0.1.7 /f /reg:64') -ne 0)
        WaitForTask
        AsOther "echo back 0.1.7> `"$shared\update-ask`" & schtasks /Run /TN `"Nectarlink Update`"" | Out-Null
        WaitFor 'the task takes it' 30 { -not (Test-Path (Join-Path $shared 'update-ask')) }
        WaitForTask
        Refused 'another version asked for by another account'

        Write-Host '== after its time'
        Set-ItemProperty $key PreviousUntil ([string]([DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - 1))
        AskTask "back $old"
        Refused 'after 14 days'
        Check 'and the old version is gone' (-not (Test-Path (Join-Path $dir 'previous')) -and $null -eq (Value 'Previous'))

        Write-Host '== a fixed version installed by hand, with no feed to read'
        Fresh
        StopApps
        Start-Process (Setup '0.1.10' -oldest '0.1.10') -ArgumentList '/S' -Wait
        # Setup says that 0.1.9 has a hole, so it isn't even kept.
        Check "0.1.10 is installed, and knows the oldest version allowed" ((Installed) -eq '0.1.10' -and (Value 'OldestOk') -eq '0.1.10')
        Check "$old is not kept" ($null -eq (Value 'Previous') -and -not (Test-Path (Join-Path $dir 'previous')))
        Remove-Item (Join-Path $feedDir '*.sig.json') -ErrorAction SilentlyContinue
        AskTask "back $old"
        Refused 'the version with the hole'
    }
    'cut-off' {
        # The app is stopped first: what's tested is the updater, ended with nothing cleaned up.
        function CutOff([string]$what, [scriptblock]$start, [string]$then, [int[]]$steps = 0..39) {
            foreach ($step in $steps) {
                Fresh *> $null
                & $before
                Set-Content (Join-Path $feedDir 'stop-after') $step
                HoldFinish
                & $start
                $stopped = -not (Test-Path (Join-Path $feedDir 'stop-after'))
                Remove-Item (Join-Path $feedDir 'stop-after') -ErrorAction SilentlyContinue
                if ($stopped) {
                    Check "$what cut off at step ${step}: the task that finishes it is there" (HasTask 'Nectarlink Finish Update')
                    StopApps
                    NextStart
                    WaitFor 'it is finished' 60 { $null -eq (Value 'Updating') }
                }
                Check "$then is recorded" ((Installed) -eq $then)
                CheckWhole $then
                if ($stopped) { & $registered } else { CheckRegistered }
                if (-not $stopped) { Write-Host "$what has $step steps"; return }
            }
            if ($steps.Count -eq 40) { throw 'it never came to the end' }
        }
        $new = Setup '0.1.10'
        $before = {}
        $registered = { CheckRegistered }
        CutOff 'the swap' { StopApps; Start-Process $new -ArgumentList '/S' -Wait } '0.1.10'
        $before = {
            StopApps
            Start-Process $new -ArgumentList '/S' -Wait
            Check '0.1.10 is installed' ((Installed) -eq '0.1.10')
        }
        CutOff 'the way back' { AskTask "back $old" } $old

        Write-Host '== from a PC that has no updater yet, as 0.1.7 and Nightly 9 leave it'
        $before = {
            StopApps
            Remove-ItemProperty $key UpdaterLevel, PutInPlace, TasksFor
            WaitForTask
            'Nectarlink Finish Update', 'Nectarlink Watch Update' | ForEach-Object { $scheduler.GetFolder('\').DeleteTask($_, 0) }
            $xml = (Task 'Nectarlink Update').Xml -replace '<Command>.*</Command>', "<Command>`"$exe`"</Command>" `
                -replace '<Arguments>.*</Arguments>', '<Arguments>--update-service</Arguments>'
            $theirs = Join-Path $work 'theirs.xml'
            [IO.File]::WriteAllText($theirs, $xml, [Text.Encoding]::Unicode)
            schtasks.exe /Create /TN 'Nectarlink Update' /XML $theirs /F | Out-Host
            Remove-Item -Recurse -Force (Join-Path $dir 'updater'), (Join-Path $dir 'files.txt')
            # With no list of its files, this one would stay.
            Remove-Item (Join-Path $dir "only-in-$old.dll")
            Set-ItemProperty $uninstallKey DisplayVersion '0.1.7'
        }
        # Setup never got to its tasks. The one from before runs the app, which starts the updater, and
        # the next setup registers them.
        $registered = {
            Remove-Item (Join-Path $dir 'update-result.json') -ErrorAction SilentlyContinue
            RunTask
            WaitFor 'the PC still updates by itself' 30 { $null -ne (Result) -and (Result).outcome -ne 'unpacking' }
            WaitUntil 'the updater is done' 30 { -not (Get-Process nectarlink-updater* -ErrorAction SilentlyContinue) }
            Start-Process $new -ArgumentList '/S' -Wait
            CheckRegistered
        }
        CutOff 'the first swap' { StopApps; Start-Process $new -ArgumentList '/S' -Wait } '0.1.10' (0, 4, 9)
        Check '0.1.7 is not kept' ($null -eq (Value 'Previous'))

        Write-Host '== only setup is ended, and the PC goes on'
        Fresh
        StopApps
        Set-Content (Join-Path $feedDir 'stop-after') 4
        Start-Process $new -ArgumentList '/S' -Wait
        WaitFor 'the task finishes it without a restart' 60 { $null -eq (Value 'Updating') -and (Installed) -eq '0.1.10' }
        CheckWhole '0.1.10'
        # Setup didn't get to the others, which the version before has registered already.
        CheckRegistered

        Write-Host '== cut off, and a virus scanner takes a file of the new version before the next start'
        foreach ($taken in 'nectarlink-desktop.exe', 'Qt6Core.dll') {
            Fresh
            StopApps
            Set-Content (Join-Path $feedDir 'stop-after') 4
            HoldFinish
            Start-Process $new -ArgumentList '/S' -Wait
            Check 'it is cut off' ((Value 'Updating') -eq 1)
            # Wherever it is by then.
            Remove-Item ((Join-Path $dir "new\$taken"), (Join-Path $dir $taken) | Where-Object { Test-Path $_ } | Select-Object -First 1)
            NextStart
            WaitFor "without $taken the old version comes back" 60 { $null -eq (Value 'Updating') }
            Check "$old is the one recorded" ((Installed) -eq $old)
            CheckWhole $old
            Start-Process $new -ArgumentList '/S' -Wait
            Check 'and the next update goes in' ((Installed) -eq '0.1.10')
            CheckWhole '0.1.10'
        }

        Write-Host '== cut off, and then a file is held'
        Fresh
        StopApps
        Set-Content (Join-Path $feedDir 'stop-after') 4
        HoldFinish
        Start-Process $new -ArgumentList '/S' -Wait
        Check 'it is cut off, and no file was in use' ((Value 'Updating') -eq 1 -and (Result).outcome -eq 'other')
        $held = [IO.File]::Open((Join-Path $dir 'version.txt'), 'Open', 'Read', 'Read')
        try {
            NextStart
            # Longer than it waits for the file the first time.
            Start-Sleep 30
            Check 'it is still to be finished' ((Value 'Updating') -eq 1 -and (IsBusy 'Nectarlink Finish Update') -and
                (Test-Path (Join-Path $dir 'new\nectarlink-desktop.exe')) -and (Installed) -eq $old)
        } finally { $held.Dispose() }
        WaitFor 'it is finished once the file is free' 90 { $null -eq (Value 'Updating') }
        WaitFor '0.1.10 is recorded' 15 { (Installed) -eq '0.1.10' -and (Result).outcome -eq 'worked' }
        CheckWhole '0.1.10'
        CheckRegistered

        Write-Host '== setup ends after the swap, before its own last steps'
        Fresh
        StopApps
        $hold = Join-Path $feedDir 'hold-register'
        Set-Content $hold ''
        $run = Start-Process $new -ArgumentList '/S' -PassThru
        WaitFor 'the files are in place' 60 { (Value 'Updating') -eq 4 }
        Check "Windows' list names 0.1.10 already" ((Installed) -eq '0.1.10')
        EndSetup $run
        Remove-Item $hold
        WaitFor 'it is finished' 60 { $null -eq (Value 'Updating') }
        CheckWhole '0.1.10'
        CheckRegistered
        Check "$old is kept, for as long as the new version is watched" ((Value 'Previous') -eq $old -and $null -eq (Value 'RanWell'))
        # What that task runs at the next sign-in.
        Start-Process $exe
        Start-Process (InUse) -ArgumentList '--watch'
        WaitFor 'it runs well' 60 { (Value 'RanWell') -eq 1 }
        # Long enough for it to be ended and gone back from.
        Start-Sleep 20
        Check 'and 0.1.10 stays' ((Installed) -eq '0.1.10' -and (Running).Count -eq 1)
    }
    'held' {
        Write-Host '== a file another program has open'
        Fresh
        Offer (Setup '0.1.10')
        $held = [IO.File]::Open((Join-Path $dir 'Qt6Core.dll'), 'Open', 'Read', 'Read')
        try { Update } finally { $held.Dispose() }
        Check 'the result says so' ((Result).outcome -eq 'in_use')
        WaitFor "$old is opened again" 60 { (Running).Count -ge 1 }
        CheckOldStays 'a held file'
        Update
        Check 'the next try works' ((Installed) -eq '0.1.10' -and (Result).outcome -eq 'worked')
        CheckWhole '0.1.10'

        Write-Host '== held on the way back'
        $held = [IO.File]::Open((Join-Path $dir 'Qt6Core.dll'), 'Open', 'Read', 'Read')
        try { AskTask "back $old" } finally { $held.Dispose() }
        Check '0.1.10 stays' ((Installed) -eq '0.1.10')
        CheckWhole '0.1.10'
        Check "$old is still kept" ((Get-Content (Join-Path $dir 'previous\version.txt')) -eq $old)

        Write-Host '== a full drive'
        Fresh
        # A build that says it needs more than any runner has.
        Offer (Setup '0.1.10' -megabytes 900000)
        Update
        Check 'the result says so' ((Result).outcome -eq 'no_space')
        CheckOldStays 'a full drive'

        Write-Host "== in a folder of the user's own, with room only without the version before"
        Uninstall
        $dir = 'C:\Nectarlink'
        foreach ($setup in (Setup $old), (Setup '0.1.10')) {
            Start-Process $setup -ArgumentList '/S', "/D=$dir" -Wait
        }
        Check "0.1.10 is installed there, without the task, and $old is kept" ((Installed) -eq '0.1.10' -and
            (Value 'Previous') -eq $old -and (Test-Path "$dir\previous\nectarlink-desktop.exe") -and -not (HasTask 'Nectarlink Update'))
        fsutil.exe file createnew "$dir\previous\filler.bin" 4294967296 | Out-Host
        # It needs 2 GB more than there is, for the files and setup's own copy of them.
        $free = [IO.DriveInfo]::new('C').AvailableFreeSpace / 1MB
        Start-Process (Setup '0.1.11' -megabytes ([int](($free + 2048) / 2))) -ArgumentList '/S' -Wait
        Check 'the update takes its room' ((Installed) -eq '0.1.11' -and (Get-Content "$dir\version.txt") -eq '0.1.11' -and
            -not (Test-Path "$dir\previous\filler.bin"))
        Write-Host '== and the version before goes after its time, when somebody updates'
        Check '0.1.10 is kept' ((Value 'Previous') -eq '0.1.10' -and (Test-Path "$dir\previous"))
        Set-ItemProperty $key PreviousUntil ([string]([DateTimeOffset]::UtcNow.ToUnixTimeSeconds() - 1))
        Start-Process (InUse) -ArgumentList '--elevated', 'stable' -Wait
        Check 'it is gone' ($null -eq (Value 'Previous') -and -not (Test-Path "$dir\previous"))

        Write-Host "== and what was unpacked belongs to an account, as on some PCs"
        $password = ConvertTo-SecureString "Nl-$([Guid]::NewGuid())" -AsPlainText -Force
        $owner = (New-LocalUser 'nlowner' -Password $password).SID.Value
        function GiveAway([string]$path) {
            icacls.exe $path /setowner "*$owner" | Out-Host
            Check "$path belongs to it" ((Get-Acl $path).GetOwner([Security.Principal.SecurityIdentifier]).Value -eq $owner)
        }
        $run = Start-Process (Setup '0.1.12') -ArgumentList '/S', '/UNPACK' -Wait -PassThru
        Check '0.1.12 is unpacked' ($run.ExitCode -eq 0 -and (Test-Path "$dir\new.version"))
        GiveAway "$dir\new\platforms"
        GiveAway "$dir\new"
        # Something nobody should run.
        Set-Content "$dir\new\planted.dll" 'planted'
        $run = Start-Process (Setup '0.1.12') -ArgumentList '/S' -Wait -PassThru
        Check 'it still installs, with files of its own' ($run.ExitCode -eq 0 -and (Installed) -eq '0.1.12' -and -not (Test-Path "$dir\planted.dll"))
        CheckWhole '0.1.12'
        $run = Start-Process (Setup '0.1.13') -ArgumentList '/S', '/UNPACK' -Wait -PassThru
        GiveAway "$dir\new\platforms"
        # The trial failed. What's unpacked is the next setup's then, and the installed version stays.
        Start-Process (Setup '0.1.13') -ArgumentList '/S', '/DISCARD' -Wait
        Check '0.1.12 is still there' ((Installed) -eq '0.1.12' -and (Get-Content "$dir\version.txt") -eq '0.1.12' -and
            (Test-Path "$dir\nectarlink-desktop.exe"))
        Start-Process (Setup '0.1.13') -ArgumentList '/S' -Wait
        CheckWhole '0.1.13'
        GiveAway "$dir\platforms"
        Uninstall
        Check 'and it can be uninstalled' (-not (Test-Path $dir) -and -not (Test-Path $key))
        Remove-LocalUser 'nlowner'
    }
    'updaters' {
        Write-Host '== an old updater hands over to a new one'
        Fresh
        Check "$old has its own" (UsesUpdater 'a')
        CheckRegistered
        # Setup registers them once. A mark in one shows whether anything did again.
        $marked = Join-Path $work 'marked.xml'
        $xml = (Task 'Nectarlink Update').Xml -replace '<Description>.*</Description>', '<Description>marked</Description>'
        [IO.File]::WriteAllText($marked, $xml, [Text.Encoding]::Unicode)
        schtasks.exe /Create /TN 'Nectarlink Update' /XML $marked /F | Out-Host
        function IsMarked { (Task 'Nectarlink Update').Xml -match '<Description>marked</Description>' }
        Check 'one is marked' (IsMarked)
        Offer (Setup '0.1.10')
        Update
        WaitFor '0.1.10 runs well, and its updater is in use' 60 { (Value 'RanWell') -eq 1 -and (UsesUpdater 'b') }
        Check 'and nothing registered the tasks again' ((IsMarked) -and (HasTasks))
        Write-Host '== and the new one goes back'
        AskTask "back $old"
        Check "$old is back" ((Result).outcome -eq 'taken_back' -and (Installed) -eq $old)
        CheckWhole $old
        CheckRegistered
        WaitFor 'and nothing runs any more' 60 { -not (Get-Process nectarlink-updater* -ErrorAction SilentlyContinue) }
        Start-Process $exe
        WaitFor "$old runs" 20 { (Running).Count -ge 1 }
        Write-Host '== and updates'
        Offer (Setup '0.1.11')
        Update
        WaitFor '0.1.11 runs well' 60 { (Installed) -eq '0.1.11' -and (Value 'RanWell') -eq 1 -and (UsesUpdater 'b') }
        # The one that handed over did it itself, so it's still there, set aside.
        $left = @(Get-ChildItem (Join-Path $dir 'updater') | ForEach-Object Name)
        Check "at most the last one is left beside it ($($left -join ', '))" ($left.Count -le 2 -and
            @($left | Where-Object { $_ -like '*.exe' }).Count -eq 1)
        WaitUntil 'the updaters end' 60 { -not (Get-Process nectarlink-updater* -ErrorAction SilentlyContinue) }
        # As at the next start or sign-in.
        RunTask 'Nectarlink Finish Update'
        WaitFor 'no other is left after the next start' 30 { @(Get-ChildItem (Join-Path $dir 'updater')).Count -eq 1 }
        CheckWhole '0.1.11'

        # The app is there without its core, so it's neither good nor bad and the old updater stays.
        foreach ($how in 'gone', 'broken') {
            Write-Host "== a new updater that's $how when it should take over"
            Fresh
            Offer (Setup '0.1.10' -run 'without-core')
            Update
            Check '0.1.10 is installed' ((Installed) -eq '0.1.10' -and (Result).outcome -eq 'worked')
            WaitFor 'nobody watches it any more' 60 { -not (Get-Process nectarlink-updater* -ErrorAction SilentlyContinue) }
            $starts = Starts '0.1.10 *'
            Check 'an app without its core was neither ended nor taken for a good one' ((Running).Count -eq 1 -and
                $starts.Count -eq 1 -and $null -eq (Value 'RanWell') -and (Value 'Previous') -eq $old)
            Check 'the old updater stays in use' (UsesUpdater 'a')
            if ($how -eq 'gone') { Remove-Item (UpdaterPath 'b') } else { Truncate (UpdaterPath 'b') }
            AskTask 'ran-well 0.1.10'
            Check 'also after 0.1.10 ran well' ((Value 'RanWell') -eq 1 -and (UsesUpdater 'a'))
            Offer (Setup '0.1.11')
            Update
            WaitFor 'the next update brings a whole one' 60 { (Installed) -eq '0.1.11' -and (Value 'RanWell') -eq 1 -and (UsesUpdater 'b') }
        }

        Write-Host '== setup ended while it wrote the updater'
        foreach ($name in 'nectarlink-updater-b.exe.part', 'nectarlink-updater-b.exe') {
            Fresh
            StopApps
            Truncate (Join-Path $dir "updater\$name")
            Start-Process (Setup '0.1.10') -ArgumentList '/S' -Wait
            Check "after half of $name the updater is whole" ((Installed) -eq '0.1.10' -and (IsWhole 'b') -and
                -not (Test-Path "$(UpdaterPath 'b').part"))
            CheckWhole '0.1.10'
            CheckRegistered
        }

        Write-Host '== the updater in use is gone'
        Fresh
        StopApps
        Remove-Item (InUse)
        Start-Process (Setup '0.1.10') -ArgumentList '/S' -Wait
        Check 'setup puts another in its place' ((Installed) -eq '0.1.10' -and (UsesUpdater 'b'))

        Write-Host '== cut off while a new one took its place'
        Fresh
        StopApps
        Rename-Item (InUse) 'nectarlink-updater.old'
        Copy-Item $updaters['b'] (UpdaterPath 'b')
        # What the administrator prompt runs then.
        Start-Process (UpdaterPath 'b') -ArgumentList '--elevated', 'stable' -Wait
        Check 'the tasks find one again' ((UsesUpdater 'b') -and (HasTasks))
    }
    'blocked' {
        $break = Join-Path $feedDir 'break-app'
        function IsBack([string]$what) {
            WaitFor "$old comes back by itself" 120 { (Result).outcome -eq 'went_back' }
            WaitFor 'and is opened' 60 { (Running).Count -ge 1 }
            CheckOldStays $what
            CheckRegistered
            Check '0.1.10 never started' ((Starts '0.1.10 *').Count -eq 0)
            WaitFor 'it can be tried again by hand' 15 { -not (Test-Path (Join-Path $data 'update-watch.json')) }
        }
        foreach ($how in 'gone', 'broken') {
            Write-Host "== after the swap the app is $how"
            Fresh
            Offer (Setup '0.1.10')
            Set-Content $break $how
            Update
            IsBack 'an app Windows cannot start'

            Write-Host "== found $how at the next sign-in"
            Fresh
            StopApps
            Set-Content $break $how
            Start-Process (Setup '0.1.10') -ArgumentList '/S' -Wait
            Check '0.1.10 is installed' ((Installed) -eq '0.1.10')
            # What the task runs then.
            Start-Process (InUse) -ArgumentList '--watch'
            IsBack 'an app Windows cannot start'
        }

        Write-Host '== setup ended after the swap, and the new version does not run'
        Fresh
        StopApps
        $hold = Join-Path $feedDir 'hold-register'
        Set-Content $hold ''
        $run = Start-Process (Setup '0.1.10' -run 'crash') -ArgumentList '/S' -PassThru
        WaitFor 'the files are in place' 60 { (Value 'Updating') -eq 4 }
        EndSetup $run
        Remove-Item $hold
        AskTask "failed $old"
        Check "$old is back" ((Result).outcome -eq 'went_back' -and (Installed) -eq $old)
        CheckWhole $old
        CheckRegistered
    }
    'without' {
        if (-not $OldInstaller) { throw 'needs -OldInstaller' }
        # As the app does when setup asks it to make way, winget's too.
        function LeaveOpener {
            $app = (Running)[0]
            $opener = Start-Process (InUse) -ArgumentList '--open', $app.Id -WorkingDirectory $env:TEMP -PassThru
            # It notes the last result and the log first. After that it uses no time to speak of.
            WaitUntil 'the opener waits' 30 { $opener.Refresh(); (Get-Date) - $opener.StartTime -gt [TimeSpan]::FromSeconds(3) }
            Check 'the opener waits' (-not $opener.HasExited)
        }
        # The version without the updater is there, on its own task, and left alone.
        function CheckWithout([string]$version) {
            Check "$version is installed" ((Installed) -eq $version -and (Get-Content (Join-Path $dir 'version.txt')) -eq $version -and
                (Get-Content (Join-Path $dir 'Qt6Core.dll')) -eq "core of $version" -and
                (Get-Content (Join-Path $dir 'platforms\qwindows.dll')) -eq "platform of $version")
            WaitFor 'it is opened again' 60 { (Running).Count -ge 1 }
            $action = (Task 'Nectarlink Update').Definition.Actions.Item(1)
            Check 'the update task is its own' ($action.Path.Trim('"') -eq $exe -and $action.Arguments -eq '--update-service')
            Check 'no update is under way' ($null -eq (Value 'Updating') -and -not (HasTask 'Nectarlink Finish Update') -and
                -not (Test-Path (Join-Path $dir 'new')))
            # It never says that it ran well: watched, it would be ended after 10 s.
            Start-Sleep 40
            $starts = Starts "$version *"
            Check "it is left alone ($($starts.Count) starts)" ($starts.Count -eq 1 -and (Running).Count -eq 1 -and (Installed) -eq $version)
        }
        Write-Host '== by itself'
        Fresh
        Offer (Setup '0.1.10' -run 'hang' -Without)
        LeaveOpener
        AskTask ''
        Check 'the result says so' ((Result).outcome -eq 'worked' -and (Result).to -eq '0.1.10')
        CheckWithout '0.1.10'
        $left = @('previous', 'previous.added', 'files.txt', 'new.version' | Where-Object { Test-Path (Join-Path $dir $_) })
        Check "nothing of the updater is in the way ($($left -join ', '))" ($left.Count -eq 0 -and $null -eq (Value 'TasksFor') -and
            $null -eq (Value 'Previous') -and $null -eq (Value 'PutInPlace') -and -not (HasTask 'Nectarlink Watch Update'))

        Write-Host '== by itself, and something that setup waits for hangs'
        Fresh
        Offer (Setup '0.1.10' -run 'stuck-in-setup' -Without)
        LeaveOpener
        AskTask ''
        Check 'the updater gave up on it and says so' ((Result).outcome -eq 'other' -and
            (Log) -match "setup didn't end within")
        WaitFor 'the app is opened, and is the new one' 60 { (Starts '0.1.10 --minimized*').Count -gt 0 }
        Start-Process (Setup '0.1.11' -run 'hang' -Without) -ArgumentList '/S' -Wait
        Start-Process $exe
        CheckWithout '0.1.11'

        Write-Host '== by hand or with winget, while a new version is still watched'
        Fresh
        StopApps
        Start-Process (Setup '0.1.10' -run 'without-core') -ArgumentList '/S' -Wait
        Check "0.1.10 is installed, $old is kept and it's watched" ((Installed) -eq '0.1.10' -and (Value 'Previous') -eq $old -and
            $null -eq (Value 'RanWell'))
        Start-Process $exe
        WaitFor 'it runs' 20 { (Running).Count -eq 1 }
        LeaveOpener
        $updater = InUse
        Start-Process (Setup '0.1.11' -run 'hang' -Without) -ArgumentList '/S' -Wait
        # What is left of the watching, at the next sign-in.
        $watch = Start-Process $updater -ArgumentList '--watch' -PassThru
        CheckWithout '0.1.11'
        Check 'the watching found nothing to do' $watch.WaitForExit(1000)

        Write-Host '== after an update that was cut off'
        Fresh
        StopApps
        Set-Content (Join-Path $feedDir 'stop-after') 4
        HoldFinish
        Start-Process (Setup '0.1.10') -ArgumentList '/S' -Wait
        Check 'it is cut off' ((Value 'Updating') -eq 1)
        Start-Process (Setup '0.1.11' -run 'hang' -Without) -ArgumentList '/S' -Wait
        Start-Process $exe
        CheckWithout '0.1.11'

        Write-Host '== and then one that has the updater again'
        StopApps
        Start-Process (Setup '0.1.12') -ArgumentList '/S' -Wait
        Check '0.1.12 is installed' ((Installed) -eq '0.1.12' -and (Get-Content (Join-Path $dir 'version.txt')) -eq '0.1.12')
        CheckRegistered
        Check "0.1.11 isn't kept, as it can't be gone back to" ($null -eq (Value 'Previous') -and -not (Test-Path (Join-Path $dir 'previous')))
        Check 'nothing is under way' ($null -eq (Value 'Updating') -and -not (Test-Path (Join-Path $dir 'new')))
        Start-Process $exe
        WaitFor 'it runs' 20 { (Running).Count -eq 1 }
        Offer (Setup '0.1.13')
        Update
        WaitFor 'and updates as ever' 60 { (Installed) -eq '0.1.13' -and (Value 'RanWell') -eq 1 -and (Value 'Previous') -eq '0.1.12' }
    }
    'only-me' {
        $setupOld = Setup $old
        Fresh
        $everyones = @{ dir = $dir; exe = $exe; shared = $shared; key = $key; uninstallKey = $uninstallKey }
        $mine = @{
            dir = Join-Path $env:LOCALAPPDATA 'Programs\Nectarlink'
            shared = Join-Path $data 'update'
            key = 'HKCU:\Software\Nectarlink\Installed'
            uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink'
        }
        $mine.exe = Join-Path $mine.dir 'nectarlink-desktop.exe'
        $runOnce = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce'
        # Every file of the copy for everyone, what's noted about it, and the process that runs.
        function Theirs {
            $files = Get-ChildItem $everyones.dir -Recurse -File | Sort-Object FullName |
                ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash) $((Get-Acl $_.FullName).Sddl)" }
            $noted = reg.exe query 'HKLM\Software\Nectarlink' /s /reg:64
            $listed = reg.exe query 'HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink' /s /reg:64
            $tasks = 'Nectarlink Update', 'Nectarlink Finish Update', 'Nectarlink Watch Update' | ForEach-Object { (Task $_).Xml }
            $shares = Get-ChildItem $everyones.shared -Recurse | ForEach-Object FullName
            $runs = Get-Process nectarlink-desktop | Where-Object Path -eq $everyones.exe | ForEach-Object Id
            ($files + $noted + $listed + $tasks + $shares + $runs) -join "`n"
        }
        function CheckTheirs([string]$when) { Check "${when}: the copy for everyone is as it was, and still runs" ((Theirs) -ceq $theirs) }
        $theirs = Theirs

        # From here on, everything above looks at the account's own copy.
        foreach ($name in $mine.Keys) { Set-Variable $name $mine[$name] }
        function MyUpdater { @(Get-CimInstance Win32_Process -Filter "Name='nectarlink-updater.exe'" | Where-Object { $_.ExecutablePath -eq (InUse) -and $_.CommandLine -like '*--service*' }) }
        function WaitForTask([string]$name) { WaitUntil 'the updater is done' 200 { (MyUpdater).Count -eq 0 } }
        function RunTask([string]$name) { WaitForTask; Start-Process (InUse) -ArgumentList '--service' -Wait }

        Write-Host '== installed beside it'
        $run = Start-Process $setupOld -ArgumentList '/S', '/ONLYME' -Wait -PassThru
        Check "$old is installed for this account" ($run.ExitCode -eq 0 -and (Installed) -eq $old)
        CheckWhole $old
        Check 'with an uninstaller and its updater' ((Test-Path (Join-Path $dir 'uninstall.exe')) -and (UsesUpdater 'a'))
        Check 'in its own Start menu' (Test-Path (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\NectarLink.lnk'))
        Check 'the next sign-in goes on with an update that is cut off' ((Value 'NectarLink Update' $runOnce) -eq "`"$(InUse)`" --sign-in")
        CheckTheirs 'installed'

        Write-Host '== updates without a task'
        New-Item -ItemType Directory -Force (Join-Path $shared 'updates') | Out-Null
        Set-Content (Join-Path $shared 'update-channel') 'stable'
        Start-Process $exe
        WaitFor 'it runs' 20 { (Running).Count -eq 1 }
        Offer (Setup '0.1.10')
        Update
        WaitFor '0.1.10 runs well' 60 { (Installed) -eq '0.1.10' -and (Result).outcome -eq 'worked' -and (Value 'RanWell') -eq 1 }
        CheckWhole '0.1.10'
        WaitFor "its updater took over" 30 { UsesUpdater 'b' }
        Check "$old is kept" ((Value 'Previous') -eq $old)
        Check 'its download is gone' (-not (Get-ChildItem $shared -Directory -Filter 'nectarlink-update-*'))
        CheckTheirs 'updated'

        Write-Host '== Go back'
        AskTask "back $old"
        Check "$old is back" ((Result).outcome -eq 'taken_back' -and (Installed) -eq $old)
        CheckWhole $old
        CheckTheirs 'taken back'

        Write-Host '== cut off on the way back, long after the update'
        StopMine
        Start-Process (Setup '0.1.10') -ArgumentList '/S', '/ONLYME' -Wait
        Check "0.1.10 is installed, and $old is kept" ((Installed) -eq '0.1.10' -and (Value 'Previous') -eq $old)
        # Windows takes it out when it runs it.
        Remove-ItemProperty $runOnce 'NectarLink Update'
        Start-Process $exe
        WaitFor 'while it is watched, each next sign-in goes on with that' 20 {
            (Value 'NectarLink Update' $runOnce) -eq "`"$(InUse)`" --sign-in" }
        StopMine
        Remove-ItemProperty $runOnce 'NectarLink Update'
        Start-Process $exe -ArgumentList '--go-back', $old -Wait
        Set-Content (Join-Path $feedDir 'stop-after') 3
        RunTask
        Check 'it was cut off' ((Value 'Updating') -eq 3)
        Check 'the next sign-in goes on with it' ((Value 'NectarLink Update' $runOnce) -eq "`"$(InUse)`" --sign-in")
        Start-Process (InUse) -ArgumentList '--sign-in'
        WaitFor 'it is finished' 60 { $null -eq (Value 'Updating') -and (Installed) -eq $old }
        CheckWhole $old
        CheckTheirs 'cut off on the way back'

        Write-Host "== a version that doesn't run"
        StopMine
        Start-Process $exe
        WaitFor 'it runs' 20 { (Running).Count -eq 1 }
        Offer (Setup '0.1.11' -run 'crash')
        Update
        WaitFor "$old comes back by itself" 180 { (Result).outcome -eq 'went_back' -and (Installed) -eq $old }
        CheckWhole $old
        CheckTheirs 'gone back'

        Write-Host '== cut off in the middle'
        StopMine
        foreach ($step in 0, 3, 8) {
            Set-Content (Join-Path $feedDir 'stop-after') $step
            Start-Process (Setup '0.1.12') -ArgumentList '/S', '/ONLYME' -Wait
            Check "it was cut off at step $step" ((Value 'Updating') -eq 1)
            # What Windows runs at the next sign-in. It then watches the new version, if that's started.
            Start-Process (InUse) -ArgumentList '--sign-in'
            WaitFor 'it is finished' 60 { $null -eq (Value 'Updating') -and (Installed) -eq '0.1.12' }
            CheckWhole '0.1.12'
            Get-Process nectarlink-updater | Where-Object Path -eq (InUse) | Stop-Process -Force
            $run = Start-Process $setupOld -ArgumentList '/S', '/ONLYME' -Wait -PassThru
            Check "$old again" ($run.ExitCode -eq 0 -and (Installed) -eq $old)
        }
        CheckTheirs 'cut off'

        Write-Host '== the one for everyone updates'
        Start-Process $exe
        WaitFor 'my own runs' 20 { (Running).Count -eq 1 }
        $own = (Running)[0].Id
        $run = Start-Process (Setup '0.1.10') -ArgumentList '/S' -Wait -PassThru
        Check 'it is updated' ($run.ExitCode -eq 0 -and (Value 'DisplayVersion' $everyones.uninstallKey) -eq '0.1.10')
        Check 'its own copy made way' (-not (Get-Process nectarlink-desktop | Where-Object Path -eq $everyones.exe))
        Check 'and mine was left alone' ((Running)[0].Id -eq $own -and (Installed) -eq $old)
        CheckWhole $old
        Start-Process $everyones.exe
        WaitFor 'both run' 20 { (Get-Process nectarlink-desktop).Count -eq 2 }
        $theirs = Theirs

        Write-Host '== uninstalled'
        Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -Wait
        WaitFor 'nothing of it is left' 90 { -not (Test-Path $dir) -and -not (Test-Path $key) -and -not (Test-Path $uninstallKey) -and
            -not (Test-Path $shared) -and $null -eq (Value 'NectarLink Update' $runOnce) }
        Check 'the data stays' ((Get-Content (Join-Path $data 'data.txt')) -eq 'mine')
        CheckTheirs 'uninstalled'

        Write-Host '== an account without administrator rights'
        $password = "Nl-$([Guid]::NewGuid())"
        New-LocalUser 'nlonly' -Password (ConvertTo-SecureString $password -AsPlainText -Force) | Out-Null
        Add-LocalGroupMember -SID 'S-1-5-32-545' -Member 'nlonly' -ErrorAction SilentlyContinue
        $other = [pscredential]::new('nlonly', (ConvertTo-SecureString $password -AsPlainText -Force))
        # Somewhere that account may read.
        $forThem = 'C:\nectarlink-test-setup'
        New-Item -ItemType Directory -Force $forThem | Out-Null
        Copy-Item $setupOld (Join-Path $forThem 'setup.exe')
        # A program started this way gets this account's variables, its temporary folder among them,
        # which the other one can't write to. Signed in for real, it has its own.
        Set-Content (Join-Path $forThem 'setup.cmd') @'
@echo off
set "USERNAME=nlonly"
set "USERPROFILE=C:\Users\nlonly"
set "APPDATA=%USERPROFILE%\AppData\Roaming"
set "LOCALAPPDATA=%USERPROFILE%\AppData\Local"
set "TEMP=%LOCALAPPDATA%\Temp"
set "TMP=%TEMP%"
if not exist "%TEMP%" mkdir "%TEMP%"
start "" /wait "%~dp0setup.exe" /S /ONLYME
>"%TEMP%\setup-said.txt" echo %ERRORLEVEL%
'@
        Start-Process "$env:SystemRoot\System32\cmd.exe" -ArgumentList '/d', '/c', (Join-Path $forThem 'setup.cmd') -Credential $other -LoadUserProfile -WorkingDirectory 'C:\' -Wait
        $said = Get-Content 'C:\Users\nlonly\AppData\Local\Temp\setup-said.txt' -ErrorAction SilentlyContinue
        Check "it installs too (setup said: $said)" ((Test-Path 'C:\Users\nlonly\AppData\Local\Programs\Nectarlink\nectarlink-desktop.exe') -and $said -eq '0')
        CheckTheirs 'installed by another account'

        Write-Host '== the one for everyone is uninstalled beside my own'
        $run = Start-Process $setupOld -ArgumentList '/S', '/ONLYME' -Wait -PassThru
        Check "$old is installed for this account" ($run.ExitCode -eq 0 -and (Installed) -eq $old)
        Start-Process $exe
        WaitFor 'my own runs' 20 { (Running).Count -eq 1 }
        $own = (Running)[0].Id
        Start-Process (Join-Path $everyones.dir 'uninstall.exe') -ArgumentList '/S' -Wait
        WaitFor 'it is gone' 90 { -not (Test-Path $everyones.dir) -and -not (Test-Path $everyones.key) -and -not (Test-Path $everyones.uninstallKey) }
        Check 'the app was told that mine stays, with its entries' ((Get-Content (Join-Path $data 'uninstalled.txt')) -eq $dir)
        Check 'and mine still runs' ((Running)[0].Id -eq $own -and (Installed) -eq $old)
        CheckWhole $old
    }
    'runtime' {
        # Before it goes: NSIS may need it. Windows' own (_clr0400) stays.
        Setup $old | Out-Null
        $new = Setup '0.1.10'
        Get-ChildItem "$env:SystemRoot\System32" -File | Where-Object Name -match '^(vcruntime|msvcp|concrt)140(_(?!clr)\w+)?\.dll$' | ForEach-Object {
            takeown.exe /f $_.FullName /a | Out-Null
            icacls.exe $_.FullName /grant '*S-1-5-32-544:F' | Out-Null
            Rename-Item $_.FullName "$($_.Name).away"
        }
        # Nor from another program that brings it.
        $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
        Check 'the runtime is gone' (-not (Test-Path "$env:SystemRoot\System32\vcruntime140.dll") -and
            -not (Test-Path "$env:SystemRoot\vcruntime140.dll"))
        Write-Host '== a first install'
        Fresh
        CheckWhole $old
        CheckRegistered
        Write-Host '== and an update'
        Offer $new
        Update
        WaitFor '0.1.10 runs well' 60 { (Installed) -eq '0.1.10' -and (Result).outcome -eq 'worked' -and (Value 'RanWell') -eq 1 }
        CheckWhole '0.1.10'
    }
}
Write-Host "Passed: $Part"
exit 0
