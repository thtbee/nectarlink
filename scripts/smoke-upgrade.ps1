# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  The update every user takes: installs the last published release from
  GitHub (checked against its SHA-256 sums), runs it once on a data folder,
  then installs this build over it silently, as the update task does, and
  checks the new version runs on the same data and quits cleanly. With
  -OldCli the old app has a phone paired, a switch changed, a file sent and one
  waiting for the phone, and the new one has to go on from there. For CI
  (needs admin; changes this PC), not for everyday use.
#>
param(
    [string]$Setup,
    # The release to update from; the latest published one when left out.
    [string]$From,
    [switch]$FolderMatrix,
    # `nectarlink.exe` of the version updated from: it pairs, and plays the phone.
    [string]$OldCli
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$case = 'Program Files upgrade'
$phone = $null
trap {
    Write-Host "FAIL: $case - $_"
    if ($OldCli -and (Test-Path function:ShowBothSides)) { ShowBothSides }
    if ($phone) {
        Stop-Process -Id $phone.Id -Force -ErrorAction SilentlyContinue
        Get-Content $phoneLog, "$phoneLog.err" -Tail 120 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  phone: $_" }
    }
    exit 1
}

# It goes on after one that fails: a build takes most of an hour, so one run shows them all.
$failed = [Collections.Generic.List[string]]::new()
function Check($what, [bool]$ok) {
    if (-not $ok) { Write-Host "::error::FAILED: $what"; $failed.Add($what); return }
    Write-Host "ok: $what"
}

if (-not $Setup) {
    $Setup = (Get-ChildItem (Join-Path $PSScriptRoot '..\target\package\*-x64-setup.exe') | Select-Object -First 1).FullName
}
if (-not $Setup -or -not (Test-Path $Setup)) { throw "no x64 setup installer to test under target\package" }
if ($Setup -notmatch 'Nectarlink-(.+)-x64-setup\.exe$') { throw "can't read the version from $Setup" }
$newVersion = $Matches[1]

$api = 'https://api.github.com/repos/offhive/nectarlink/releases'
$headers = @{ 'User-Agent' = 'nectarlink-ci' }
if ($env:GH_TOKEN) { $headers['Authorization'] = "Bearer $env:GH_TOKEN" }
# When the repository has moved, GitHub sends this on to its number there. Without the token
# along, the few questions an address may ask without one would be all there is.
$release = Invoke-RestMethod $(if ($From) { "$api/tags/$From" } else { "$api/latest" }) -Headers $headers -PreserveAuthorizationOnRedirect
$oldVersion = $release.tag_name.TrimStart('v')
# CI builds can still carry the published version. Compare the actual files.
if (-not $From -and $oldVersion -eq $newVersion) {
    Write-Host "This build is $newVersion, the latest release itself: nothing to update from."
    exit 0
}
$oldName = "Nectarlink-$oldVersion-x64-setup.exe"
$work = Join-Path ($(if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP })) 'nectarlink-upgrade'
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $work | Out-Null
$oldSetup = Join-Path $work $oldName
$sums = Join-Path $work 'SHA256SUMS.txt'
# Through the API first: github.com's download links answered 504 for hours on
# 2026-11-08 while the API still served the same files. A few rounds of each.
function Get-ReleaseFile([string]$name, [string]$out) {
    $file = $release.assets | Where-Object name -eq $name
    if (-not $file) { throw "the release has no $name" }
    $ways = @(
        @{ Uri = $file.url; Headers = $headers + @{ Accept = 'application/octet-stream' } },
        @{ Uri = $file.browser_download_url; Headers = @{ 'User-Agent' = 'nectarlink-ci' } }
    )
    for ($round = 1; $round -le 3; $round++) {
        foreach ($way in $ways) {
            try {
                Invoke-WebRequest $way.Uri -OutFile $out -Headers $way.Headers
                return
            } catch {
                Write-Host "  $name from $($way.Uri): $($_.Exception.Message)"
            }
        }
        Start-Sleep (20 * $round)
    }
    throw "can't download $name"
}
Get-ReleaseFile $oldName $oldSetup
Get-ReleaseFile 'SHA256SUMS.txt' $sums
$listed = (Get-Content $sums | Where-Object { $_ -match "^([0-9a-f]{64})\s+\*?$([regex]::Escape($oldName))$" } | ForEach-Object { $Matches[1] }) | Select-Object -First 1
Check "$oldName is the published one (SHA-256)" ($listed -and (Get-FileHash $oldSetup -Algorithm SHA256).Hash.ToLower() -eq $listed)

$dir = Join-Path $env:ProgramFiles 'Nectarlink'
$exe = Join-Path $dir 'nectarlink-desktop.exe'
$uninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink'
$data = Join-Path $work 'data'
function DisplayVersion { (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion }
function RunOnce([string]$what) {
    $app = Start-Process $exe -ArgumentList '--minimized', '--data-dir', $data -PassThru
    Start-Sleep 8
    Check "$what keeps running" (-not $app.HasExited)
    Start-Process $exe -ArgumentList '--quit', '--data-dir', $data -Wait
    Check "$what quits when asked" ($app.WaitForExit(15000))
    Check "$what shut down cleanly" ($app.ExitCode -eq 0)
}

# A phone and what the old app keeps about it. The app pairs only in its window, and
# nothing else may (agents are refused on purpose). Its command line has the same core,
# which keeps the pairing in the same files, sealed for the same Windows account: so it
# pairs in the app's data folder, and the app itself does the rest.
$phoneFiles = Join-Path $work 'phone-files'
$phoneLog = Join-Path $work 'phone.log'
# The phone keeps its port, and doesn't look around the network: the app has to find it at the
# address it saved. The app itself takes any free port, so the phone can't find it.
$asPhone = '--data-dir', (Join-Path $work 'phone'), '--name', 'SmokePhone', '--as-phone', '--no-lan', '--port', '47719', '--downloads-dir', $phoneFiles
$asPc = '--data-dir', $data, '--name', 'SmokePC', '--no-lan', '--port', '47718'
if ($OldCli) {
    # For ShowBothSides: the app's log says why it can't reach the phone, with the addresses.
    $env:RUST_LOG = 'info,nectarlink_core=debug,iroh=warn,noq=warn,swarm_discovery=error'
    $env:NECTARLINK_LOG_FULL = '1'
}
function WaitFor($what, [int]$seconds, [scriptblock]$done) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while (-not (& $done)) {
        if ((Get-Date) -gt $deadline) { throw "FAILED: $what (not within $seconds s)" }
        Start-Sleep -Milliseconds 500
    }
    Write-Host "ok: $what"
}
function StartPhone {
    Remove-Item $phoneLog -ErrorAction SilentlyContinue
    $script:phone = Start-Process $OldCli -ArgumentList ($asPhone + '--log', 'warn,nectarlink_core=debug', 'run') -PassThru -NoNewWindow `
        -RedirectStandardOutput $phoneLog -RedirectStandardError "$phoneLog.err"
    WaitFor 'the phone is on' 30 { Select-String -Path $phoneLog -Pattern '^Online as ' -Quiet }
}
function StopPhone {
    Stop-Process -Id $phone.Id -Force
    $phone.WaitForExit()
    $script:phone = $null
}
function PhoneHas([string]$file) {
    $there = Get-ChildItem $phoneFiles -Recurse -File -Filter (Split-Path $file -Leaf) -ErrorAction SilentlyContinue | Select-Object -First 1
    $there -and (Get-FileHash $there.FullName).Hash -eq (Get-FileHash $file).Hash
}
# One value from the app's database, or from the one in another data folder.
function Stored([string]$query, [string]$folder = $data) {
    $value = python -c "import sqlite3, sys; print(sqlite3.connect(sys.argv[1], timeout=10).execute(sys.argv[2]).fetchone()[0])" (Join-Path $folder 'nectarlink.db') $query
    if ($LASTEXITCODE -ne 0) { throw "can't read the database: $query" }
    $value
}
# After a failure: where each side is, where it thinks the other one is, and the app's log.
function ShowBothSides {
    $steps = [ordered]@{
        'addresses of this PC' = { (Get-NetIPAddress -AddressFamily IPv4).IPAddress -join ', ' }
        'UDP ports' = {
            foreach ($process in Get-Process nectarlink, nectarlink-desktop -ErrorAction SilentlyContinue) {
                $ports = Get-NetUDPEndpoint -OwningProcess $process.Id -ErrorAction SilentlyContinue | ForEach-Object { "$($_.LocalAddress):$($_.LocalPort)" }
                "$($process.Name) $($process.Id): $($ports -join ', ')"
            }
        }
        'the PC knows' = { Stored $knownPeer }
        'the phone knows' = { Stored $knownPeer (Join-Path $work 'phone') }
        'app' = { Get-Content (Join-Path $data 'logs\nectarlink.log') -Tail 120 }
    }
    $knownPeer = "SELECT name || ', last seen ' || coalesce(last_seen, 'never') || ', at [' || last_addrs || ']' FROM peers"
    foreach ($step in $steps.GetEnumerator()) {
        # What can't be read mustn't hide the rest, or the failure itself.
        try { & $step.Value | ForEach-Object { Write-Host "  $($step.Key): $_" } } catch { Write-Host "  $($step.Key): $_" }
    }
}
function PairInOldFolder {
    $pairLog = Join-Path $work 'pair.log'
    $pairing = Start-Process $OldCli -ArgumentList ($asPc + 'pair') -PassThru -NoNewWindow -RedirectStandardOutput $pairLog
    # Without the handle, ExitCode stays empty after the process exits.
    $null = $pairing.Handle
    WaitFor 'a pairing code' 30 { Select-String -Path $pairLog -Pattern 'nectarlink://pair' -Quiet }
    $link = (Select-String -Path $pairLog -Pattern 'nectarlink://pair[^"\s]+').Matches[0].Value
    & $OldCli @asPhone join $link | Out-Host
    Check 'the phone pairs' ($LASTEXITCODE -eq 0)
    Check 'so does the PC' ($pairing.WaitForExit(30000) -and $pairing.ExitCode -eq 0)
    & $OldCli @asPc toggle SmokePhone photos off | Out-Host
    Check 'a switch of the phone is off' ($LASTEXITCODE -eq 0 -and (Stored "SELECT enabled FROM peer_toggles WHERE toggle = 'photos'") -eq '0')
    $about = & $OldCli @asPhone id
    $id = $about | Select-String -Pattern '^Device ID: (\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value }
    Check 'the phone has an ID' ([bool]$id)
    $script:phoneId = $id
    # Pairing saves no address: only a connection after it does, and `join` ends before there's
    # one. A real phone stays on. So it's on here too, and the PC connects to it once.
    $addresses = @($about | Select-String -Pattern '^Address:\s+(\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value })
    Check "the phone has an address ($($addresses -join ', '))" ($addresses.Count -gt 0)
    StartPhone
    & $OldCli @asPc connect SmokePhone @addresses | Out-Host
    Check 'the PC connects to the phone' ($LASTEXITCODE -eq 0)
    $saved = Stored 'SELECT last_addrs FROM peers'
    Check "and saves its address ($saved)" ($saved -match ':47719\b')
    # Its log starts again with the app, which has to connect by itself.
    StopPhone
}
# As Explorer's Send to does it: handed to the copy that runs.
function SendTo([string]$file) {
    Start-Process $exe -ArgumentList '--data-dir', $data, '--send-to', $phoneId, $file -Wait
}
function UseOldAppWithPhone {
    StartPhone
    $app = Start-Process $exe -ArgumentList '--minimized', '--data-dir', $data -PassThru
    $null = $app.Handle
    WaitFor "$oldVersion connects to its phone" 60 { Select-String -Path $phoneLog -Pattern ': online \(' -Quiet }
    SendTo $sentBefore
    WaitFor "$oldVersion sends a file" 60 { PhoneHas $sentBefore }
    WaitFor 'and notes it in its history' 15 { [int](Stored 'SELECT count(*) FROM timeline') -ge 1 }
    StopPhone
    SendTo $waiting
    WaitFor 'the next file waits for the phone' 30 { (Stored 'SELECT count(*) FROM send_queue') -eq '1' }
    Start-Process $exe -ArgumentList '--quit', '--data-dir', $data -Wait
    Check "$oldVersion quits with a file waiting" ($app.WaitForExit(15000) -and $app.ExitCode -eq 0)
    $script:historyBefore = [int](Stored 'SELECT count(*) FROM timeline')
}
function UseNewAppWithPhone {
    Check 'the file still waits after the update' ((Stored 'SELECT count(*) FROM send_queue') -eq '1' -and -not (PhoneHas $waiting))
    StartPhone
    $app = Start-Process $exe -ArgumentList '--minimized', '--data-dir', $data -PassThru
    $null = $app.Handle
    WaitFor "$newVersion connects to the phone paired before" 60 { Select-String -Path $phoneLog -Pattern ': online \(' -Quiet }
    WaitFor 'the phone gets the file that waited' 60 { PhoneHas $waiting }
    WaitFor 'nothing waits any more' 15 { (Stored 'SELECT count(*) FROM send_queue') -eq '0' }
    Check "the phone's switch is still off" ((Stored "SELECT enabled FROM peer_toggles WHERE toggle = 'photos'") -eq '0')
    Check 'one phone is listed, by its name' ((Stored "SELECT count(*) || ' ' || max(name) FROM peers") -eq '1 SmokePhone')
    Check 'the history is still there, with the new file' ([int](Stored 'SELECT count(*) FROM timeline') -gt $historyBefore)
    StopPhone
    Start-Process $exe -ArgumentList '--quit', '--data-dir', $data -Wait
    Check "$newVersion quits after that" ($app.WaitForExit(15000) -and $app.ExitCode -eq 0)
}

Write-Host "Installing $oldVersion"
Start-Process $oldSetup -ArgumentList '/S' -Wait
Check "$oldVersion is installed" ((DisplayVersion) -eq $oldVersion)
$settings = Join-Path $data 'desktop-settings.json'
$received = Join-Path $work 'Received'
New-Item -ItemType Directory -Path $data, $received -Force | Out-Null
@{ receivedFolder = $received } | ConvertTo-Json | Set-Content $settings -Encoding utf8NoBOM
$sentBefore = Join-Path $work 'sent-before.txt'
$waiting = Join-Path $work 'waiting.txt'
Set-Content $sentBefore 'sent before the update'
Set-Content $waiting 'waited through the update'
if ($OldCli) {
    PairInOldFolder
    UseOldAppWithPhone
} else {
    RunOnce $oldVersion
}
Check 'the old app kept the chosen folder' ((Get-Content $settings -Raw | ConvertFrom-Json).receivedFolder -eq $received)
$identity = Join-Path $data 'identity.key'
Check "$oldVersion made its data" (Test-Path $identity)
$identityHash = (Get-FileHash $identity -Algorithm SHA256).Hash

Write-Host "Updating to $newVersion without room for it"
# Setup unpacks itself in the folder for temporary files, and looks for room there first.
$disk = Join-Path $work 'small-temp.vhdx'
$letter = 'Q', 'R', 'S', 'T' | Where-Object { !(Test-Path "${_}:\") } | Select-Object -First 1
function Invoke-DiskPart([string[]]$commands) {
    Set-Content (Join-Path $work 'diskpart.txt') $commands
    $said = diskpart.exe /s (Join-Path $work 'diskpart.txt')
    if ($LASTEXITCODE) { throw "diskpart: $said" }
}
$autoFile = Join-Path $env:ProgramData 'Nectarlink\update-auto'
function AutoUpdates { if (Test-Path $autoFile) { [IO.File]::ReadAllText($autoFile) } else { '' } }
function AutoUpdatesHeld { $null -ne (Get-ItemProperty 'HKLM:\Software\Nectarlink').PSObject.Properties['AutoUpdatesHeld'] }
function FailedUpdates { [int](Get-ItemProperty 'HKLM:\Software\Nectarlink').PSObject.Properties['FailedUpdates'].Value }
# 0.1.7 and older would close and open again for an update that fails every minute.
$keepsNoNote = [version]($oldVersion -replace '-.*') -lt [version]'0.1.8'
function UpdateWithoutRoom {
    $log = Join-Path $work 'no-room.progress'
    Set-Content $log 'nectarlink progress'
    $update = Start-Process $Setup -ArgumentList "/S /PROGRESS=$log" -Wait -PassThru
    Check 'setup says that it needs more room' ($update.ExitCode -eq 2 -and (Select-String -Path $log -Pattern '^error NectarLink needs' -Quiet))
}
Invoke-DiskPart "create vdisk file=`"$disk`" maximum=100 type=expandable", "select vdisk file=`"$disk`"", 'attach vdisk',
    'create partition primary', 'format fs=ntfs quick', "assign letter=$letter"
$temp = $env:TEMP, $env:TMP
try {
    $env:TEMP = $env:TMP = "${letter}:\"
    # Automatic updates somebody turned off themselves are none of setup's business.
    [IO.File]::WriteAllText($autoFile, 'off')
    UpdateWithoutRoom
    Check 'an "off" from before stays the user''s own' ((AutoUpdates) -ceq 'off' -and -not (AutoUpdatesHeld))
    Remove-Item $autoFile
    UpdateWithoutRoom
} finally {
    $env:TEMP, $env:TMP = $temp
    Invoke-DiskPart "select vdisk file=`"$disk`"", 'detach vdisk'
}
if ($keepsNoNote) {
    Check "$oldVersion doesn't try again by itself" ((AutoUpdates) -ceq "off`r`n" -and (AutoUpdatesHeld))
} else {
    Check "$oldVersion goes on by itself" ((AutoUpdates) -eq '' -and -not (AutoUpdatesHeld))
}

Write-Host "Updating to $newVersion while a file is in use"
$heldLog = Join-Path $work 'held.progress'
# Setup only adds to a file that starts like this, as its window makes it.
Set-Content $heldLog 'nectarlink progress'
$oldAppVersion = (Get-Item $exe).VersionInfo.ProductVersion
$oldAppHash = (Get-FileHash $exe).Hash
# Every file but the log setup writes to, with its hash.
function InstalledFiles {
    @(Get-ChildItem -LiteralPath $dir -Recurse -File -Force | Where-Object Name -notin 'update.log', 'update-result.json', 'sparse-package.log' |
        ForEach-Object { "$($_.FullName.Substring($dir.Length + 1)) $((Get-FileHash -LiteralPath $_.FullName).Hash)" } | Sort-Object)
}
function UpdateLeftovers {
    @(Get-ChildItem -LiteralPath $dir -Force | Where-Object { $_.Name -in 'new', 'new.version', 'previous', 'update.busy', 'finish-update.cmd' -or $_.Name -like '*.old' } |
        ForEach-Object Name) + @(if ((Get-ItemProperty 'HKLM:\Software\Nectarlink').PSObject.Properties['Updating']) { 'Updating' })
}
$before = InstalledFiles
$held = [IO.File]::Open((Join-Path $dir 'Qt6Core.dll'), 'Open', 'Read', 'Read')
try {
    $update = Start-Process $Setup -ArgumentList "/S /PROGRESS=$heldLog" -PassThru
    $null = $update.Handle
    # It waits for that file for a while, in the middle of the swap.
    $finishTask = ''
    $waits = $false
    while (-not $update.HasExited -and -not ($finishTask -and $waits)) {
        if (-not $finishTask) { $finishTask = (schtasks.exe /Query /TN 'Nectarlink Finish Update' /XML 2>$null) -join ' ' }
        $waits = [bool](Get-Process nectarlink-updater -ErrorAction SilentlyContinue)
    }
    $awake = (powercfg.exe /requests) -join ' '
    $update.WaitForExit()
} finally { $held.Dispose() }
Check 'were setup ended there, a task would finish the update, after a restart too' (
    $finishTask -match '<BootTrigger' -and $finishTask -match '<LogonTrigger' -and $waits)
if ($awake -notmatch [regex]::Escape((Split-Path $Setup -Leaf))) { Write-Host "powercfg says: $awake" }
Check "the PC doesn't go to sleep while setup works" ($awake -match [regex]::Escape((Split-Path $Setup -Leaf)))
Check "setup says it couldn't" ($update.ExitCode -eq 2 -and (Select-String -Path $heldLog -Pattern '^error Some of' -Quiet) -and
    -not (Select-String -Path $heldLog -Pattern '^done' -Quiet))
Check "$oldVersion is still the version recorded" ((DisplayVersion) -eq $oldVersion)
# The app goes by the version it was built with: a new one wouldn't find the update again.
$appVersion = (Get-Item $exe).VersionInfo.ProductVersion
Check "the app is still the old one ($appVersion)" ($appVersion -eq $oldAppVersion -and (Get-FileHash $exe).Hash -eq $oldAppHash)

$changed = @(Compare-Object $before (InstalledFiles) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
Check "every file of the old version is as it was$(if ($changed) { ": $($changed -join ', ')" })" ($changed.Count -eq 0)
$left = UpdateLeftovers
Check "nothing of the update is left$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)
Check "nor an updater $oldVersion doesn't know" (-not (Test-Path (Join-Path $dir 'updater\nectarlink-updater.exe')) -and
    -not (Get-ScheduledTask -TaskName 'Nectarlink Finish Update' -ErrorAction SilentlyContinue))
Check 'the log says why' ((Get-Content (Join-Path $dir 'update.log') -Tail 1) -eq 'setup stopped: some files were in use')
function LastResult { Get-Content (Join-Path $dir 'update-result.json') -Raw | ConvertFrom-Json }
$result = LastResult
Check 'so does the result the app shows' ($result.from -eq $oldVersion -and $result.to -eq $newVersion -and $result.outcome -eq 'in_use')
Check 'with room again, and for another reason, updates may install by themselves' ((AutoUpdates) -eq '' -and -not (AutoUpdatesHeld))

# The third time in a row it isn't chance any more.
if ($keepsNoNote) {
    Check 'the failure is counted' ((FailedUpdates) -eq 1)
    foreach ($time in 2, 3) {
        $held = [IO.File]::Open((Join-Path $dir 'Qt6Core.dll'), 'Open', 'Read', 'Read')
        try { $update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru } finally { $held.Dispose() }
        Check "it fails again ($time)" ($update.ExitCode -eq 2 -and (DisplayVersion) -eq $oldVersion -and (FailedUpdates) -eq $time)
        if ($time -lt 3) {
            Check "$oldVersion may still try by itself" ((AutoUpdates) -eq '' -and -not (AutoUpdatesHeld))
        } else {
            Check "$oldVersion doesn't try by itself any more" ((AutoUpdates) -ceq "off`r`n" -and (AutoUpdatesHeld))
        }
    }
} else {
    Check "$oldVersion keeps its own note of it" ((FailedUpdates) -eq 0)
}

Write-Host 'Unpacking beside the version that runs, as the update task does before the trial'
$running = Start-Process $exe -ArgumentList '--minimized', '--data-dir', $data -PassThru
Start-Sleep 5
$update = Start-Process $Setup -ArgumentList '/S', '/UNPACK' -Wait -PassThru
Check 'setup unpacks' ($update.ExitCode -eq 0 -and (Test-Path (Join-Path $dir 'new\nectarlink-desktop.exe')))
Check 'the app goes on meanwhile' (-not $running.HasExited)
Check "$oldVersion is still installed" ((DisplayVersion) -eq $oldVersion -and (Get-FileHash $exe).Hash -eq $oldAppHash)
$trial = Join-Path $work 'trial'
New-Item -ItemType Directory -Force $trial | Out-Null
$said = Join-Path $work 'trial.txt'
$run = Start-Process (Join-Path $dir 'new\nectarlink-desktop.exe') -ArgumentList '--trial', '--data-dir', $trial -PassThru -NoNewWindow -RedirectStandardOutput $said -WorkingDirectory $work
$null = $run.Handle
$ended = $run.WaitForExit(60000)
Check "the new version runs there ($((Get-Content $said) -join ', '))" ($ended -and $run.ExitCode -eq 0 -and (Get-Content $said)[-1] -eq 'ready')
$update = Start-Process $Setup -ArgumentList '/S', '/DISCARD' -Wait -PassThru
Check 'and is gone again when the trial fails' ($update.ExitCode -eq 0 -and (UpdateLeftovers).Count -eq 0)
$update = Start-Process $Setup -ArgumentList '/S', '/UNPACK' -Wait -PassThru
Check 'setup unpacks again' ($update.ExitCode -eq 0)
Start-Process $exe -ArgumentList '--quit', '--data-dir', $data -Wait
Check 'the old version quits' ($running.WaitForExit(15000))

Write-Host "Updating to $newVersion with what's unpacked"
# As after the administrator prompt, which leaves it to setup to close the app. A version from
# before 0.1.8 is asked by the new one, as the user whose desktop this is.
$asked = $null
if ($keepsNoNote -and (Get-Process explorer -ErrorAction SilentlyContinue)) {
    $asked = Start-Process $exe -ArgumentList '--minimized' -PassThru
    $null = $asked.Handle
    Start-Sleep 8
    Check "$oldVersion runs in its usual folder" (-not $asked.HasExited)
}
$update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
if ($asked) { Check "$oldVersion was asked to quit, not ended" ($asked.HasExited -and $asked.ExitCode -eq 0) }
Check 'setup finished' ($update.ExitCode -eq 0)
Check "$newVersion replaced it" ((DisplayVersion) -eq $newVersion -and (Get-FileHash $exe).Hash -ne $oldAppHash)
$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
$task = try { $scheduler.GetFolder('\').GetTask('Nectarlink Update') } catch { $null }
$updater = Join-Path $dir 'updater\nectarlink-updater.exe'
Check "the update task is there after the update, and runs the updater" ((Test-Path $updater) -and $null -ne $task -and
    $task.Definition.Actions.Item(1).Path.Trim('"') -eq $updater -and $task.Definition.Actions.Item(1).Arguments -eq '--service')
foreach ($name in 'Nectarlink Finish Update', 'Nectarlink Watch Update') {
    $action = (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue).Actions
    Check "so does $name" ($action -and $action[0].Execute.Trim('"') -eq $updater)
}
Check 'updates install by themselves again, and no failure is counted' ((AutoUpdates) -eq '' -and -not (AutoUpdatesHeld) -and (FailedUpdates) -eq 0)
Check 'the log says it finished' ((Get-Content (Join-Path $dir 'update.log') -Tail 1) -eq 'setup finished')
Check 'so does the result' ((LastResult).outcome -eq 'worked')
# Until this build has 0.1.9's number, it's older than oldest-ok.txt itself, and setup can't go by that
# file: 0.1.8-nightly.10 stays as the version before. It goes here, as it would after its time.
$keys = 'HKLM:\Software\Nectarlink'
if ([version]($newVersion -replace '-.*') -lt [version]'0.1.9' -and (Get-ItemProperty $keys).PSObject.Properties['Previous']) {
    Check "$oldVersion is kept, as it put itself in place" ((Get-ItemProperty $keys).Previous -eq $oldVersion -and $oldVersion -eq '0.1.8-nightly.10')
    Remove-Item -Recurse -Force (Join-Path $dir 'previous'), (Join-Path $dir 'previous.added') -ErrorAction SilentlyContinue
    Remove-ItemProperty $keys -Name Previous, PreviousUntil
}
# The camera service may keep a DLL set aside until the next restart.
$left = @(UpdateLeftovers | Where-Object { $_ -notlike '*.dll.*.old' })
Check "nothing of the update is left$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)
# 0.1.8-nightly.10 had an updater too, under a name of its own.
$left = @(Get-ChildItem -LiteralPath (Join-Path $dir 'updater') | Where-Object Name -ne 'nectarlink-updater.exe' | ForEach-Object Name) +
    @((Get-ItemProperty 'HKLM:\Software\Nectarlink').PSObject.Properties.Name | Where-Object { $_ -in 'Updater', 'Previous', 'UpdatingTo' })
Check "nor another updater, and $oldVersion isn't kept$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)

# Cut off by a shutdown while the files were swapped: some are in place, one
# has gone and its new one isn't there yet, one hasn't been touched.
function CutOff {
    $new = Join-Path $dir 'new'
    New-Item -ItemType Directory $new | Out-Null
    $previous = Join-Path $dir 'previous'
    New-Item -ItemType Directory $previous | Out-Null
    foreach ($name in 'platforms', 'nectarlink-desktop.exe') {
        Copy-Item -Recurse (Join-Path $dir $name) $new
        Move-Item (Join-Path $dir $name) $previous
    }
    Copy-Item (Join-Path $dir 'Qt6Core.dll') $new
    Set-Content (Join-Path $dir 'Qt6Core.dll') 'old'
    # What it wrote before the first file moved: nothing is new in this version.
    Set-Content (Join-Path $dir 'previous.added') ''
    Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name Updating -Value 1 -Type DWord
    Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name UpdatingTo -Value $newVersion
    Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name UpdatingAdminOnly -Value 1 -Type DWord
}
# Right after setup the updater that made way is still there: the task that waits beside setup runs
# it, and no program can delete its own file. With a setup that was ended there can be two. They
# have to be gone after the next start.
function CheckWhole($what, [switch]$AfterSetup) {
    $after = @(InstalledFiles | Where-Object { $_ -notlike '*.dll.*.old *' -and
        -not ($AfterSetup -and $_ -match '^updater\\nectarlink-updater\.old(\.\d+)? ') })
    $changed = @(Compare-Object $whole $after | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
    Check "$what$(if ($changed) { ": $($changed -join ', ')" })" ($changed.Count -eq 0)
    $left = @(UpdateLeftovers | Where-Object { $_ -notlike '*.dll.*.old' })
    Check "it leaves nothing behind$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)
}
function WaitForUpdaters {
    WaitFor 'no updater runs any more' 60 { -not (Get-Process 'nectarlink-updater*' -ErrorAction SilentlyContinue) }
}
$whole = @(InstalledFiles | Where-Object { $_ -notlike '*.dll.*.old *' })
CutOff
# Setup held automatic updates of the old version, and then couldn't put everything back.
[IO.File]::WriteAllText($autoFile, "off`r`n")
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name AutoUpdatesHeld -Value 1 -Type DWord
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name FailedUpdates -Value 3 -Type DWord
# As the task runs it.
$finish = $updater
$busy = [IO.File]::Open((Join-Path $dir 'update.busy'), 'Create', 'Write', 'Read')
try {
    $run = Start-Process $finish -ArgumentList '--finish' -PassThru -WindowStyle Hidden
    $null = $run.Handle
    Start-Sleep 12
    Check 'it leaves an update that still runs alone' ((Test-Path (Join-Path $dir 'new\platforms')) -and (AutoUpdatesHeld) -and -not $run.HasExited)
} finally { $busy.Dispose(); Remove-Item (Join-Path $dir 'update.busy') }
Check 'and goes on once it is over' ($run.WaitForExit(90000) -and $run.ExitCode -eq 0)
CheckWhole 'an update that was cut off is finished at the next start'
Check 'the finished version updates by itself again' ((AutoUpdates) -eq '' -and -not (AutoUpdatesHeld) -and (FailedUpdates) -eq 0)
CutOff
# The user turned automatic updates off while setup held them: that choice stays.
[IO.File]::WriteAllText($autoFile, 'off')
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name AutoUpdatesHeld -Value 1 -Type DWord
$update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check 'setup runs again after that' ($update.ExitCode -eq 0)
Check 'automatic updates the user turned off stay off' ((AutoUpdates) -ceq 'off' -and -not (AutoUpdatesHeld))
Remove-Item $autoFile
CheckWhole 'setup finishes it too' -AfterSetup
WaitForUpdaters

# Cut off once every file is in its place: that version is the one recorded.
Set-ItemProperty $uninstallKey -Name DisplayVersion -Value '0.0.1'
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name Updating -Value 1 -Type DWord
[IO.File]::WriteAllText($autoFile, 'off')
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name AutoUpdatesHeld -Value 1 -Type DWord
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name UpdatingTo -Value $newVersion
Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name UpdatingAdminOnly -Value 1 -Type DWord
Start-Process $finish -ArgumentList '--finish' -Wait -WindowStyle Hidden
Check "the task records $newVersion" ((DisplayVersion) -eq $newVersion)
Check 'and leaves automatic updates off when the user turned them off' ((AutoUpdates) -ceq 'off' -and -not (AutoUpdatesHeld))
Remove-Item $autoFile
CheckWhole 'with nothing left to put in its place'
Set-ItemProperty $uninstallKey -Name DisplayVersion -Value '0.0.1'
$cutLog = Join-Path $work 'cut.progress'
Set-Content $cutLog 'nectarlink progress'
$update = Start-Process $Setup -ArgumentList "/S /PROGRESS=$cutLog" -PassThru
$null = $update.Handle
while (-not $update.HasExited -and -not (Select-String -Path $cutLog -Pattern '^step firewall' -Quiet)) { Start-Sleep -Milliseconds 50 }
Check 'setup is ended before its last steps' (-not $update.HasExited)
$update.Kill()
$update.WaitForExit()
Check "$newVersion is the version recorded all the same" ((DisplayVersion) -eq $newVersion)
$update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check 'setup runs again after that too' ($update.ExitCode -eq 0)
CheckWhole 'and leaves a whole version' -AfterSetup
WaitForUpdaters
# What the task does at the next start.
Start-Process $finish -ArgumentList '--finish' -Wait -WindowStyle Hidden
CheckWhole 'which has nothing set aside after the next start'

# A virus scanner takes the new app away once it's unpacked: the old one mustn't stay with the
# new version's other files.
$newApp = Join-Path $dir 'new\nectarlink-desktop.exe'
$swaps = Join-Path $dir 'update.busy'
$update = Start-Process $Setup -ArgumentList '/S' -PassThru
$null = $update.Handle
while (-not $update.HasExited -and -not [IO.File]::Exists($swaps)) { }
[IO.File]::Delete($newApp)
$update.WaitForExit()
Check 'setup stops when its new app is taken away' ($update.ExitCode -eq 2)
Check 'and says so' ((Get-Content (Join-Path $dir 'update.log') -Tail 1) -eq 'setup stopped: some files were in use')
CheckWhole 'the version that was there is whole'

# Windows' camera service can hold the webcam DLL open; the update must still
# put the new one in place rather than skip it.
$staged = Join-Path (Split-Path $Setup) 'Nectarlink'
if ($FolderMatrix) { Check 'the staged app is available' (Test-Path "$staged\nectarlink-desktop.exe") }
if (Test-Path $staged) {
    $stale = @(Get-ChildItem $staged -Recurse -File | Where-Object {
        $installed = Join-Path $dir $_.FullName.Substring($staged.Length + 1)
        -not (Test-Path $installed) -or (Get-FileHash $installed).Hash -ne (Get-FileHash $_.FullName).Hash
    } | ForEach-Object { $_.Name })
    Check "the update put every file in place$(if ($stale) { " (not: $($stale -join ', '))" })" ($stale.Count -eq 0)
    # Qt loads whatever is in its plugin folders: none of the old version's stay.
    $extra = @('imageformats', 'iconengines', 'platforms' | ForEach-Object {
        $plugins = $_
        Get-ChildItem (Join-Path $dir $plugins) -File -ErrorAction SilentlyContinue |
            Where-Object { -not (Test-Path (Join-Path $staged "$plugins\$($_.Name)")) } | ForEach-Object { $_.Name }
    })
    Check "the update left no old plugins$(if ($extra) { " (left: $($extra -join ', '))" })" ($extra.Count -eq 0)
}
if ($OldCli) { UseNewAppWithPhone }
RunOnce $newVersion

# Any other file is left alone, and none is made.
$other = Join-Path $work 'other.txt'
Set-Content $other 'mine' -NoNewline
$missing = Join-Path $work 'missing.progress'
foreach ($file in $other, $missing) {
    $update = Start-Process $Setup -ArgumentList "/S /PROGRESS=$file" -Wait -PassThru
    Check 'setup finished without a progress file' ($update.ExitCode -eq 0)
}
Check 'a file setup was pointed at is as it was' ((Get-Content $other -Raw) -eq 'mine' -and -not (Test-Path $missing))

# Setup asks a running copy to make way, as it does those of other accounts: it
# quits by itself, well before setup would end it.
$app = Start-Process $exe -ArgumentList '--minimized', '--data-dir', $data -PassThru
Start-Sleep 8
Check 'a copy runs' (-not $app.HasExited)
$update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check 'setup finished with a copy running' ($update.ExitCode -eq 0)
Check 'the copy quit' ($app.WaitForExit(1000))
Check "it wasn't ended ($($app.ExitCode))" ($app.ExitCode -eq 0)
Check "the update kept this PC's identity" ((Get-FileHash $identity -Algorithm SHA256).Hash -eq $identityHash)
Check 'the update kept the chosen folder' ((Get-Content $settings -Raw | ConvertFrom-Json).receivedFolder -eq $received)
if (-not $failed.Count) { Write-Host "PASS: $case" }

$case = 'Silent uninstall'
Write-Host "Uninstalling"
$reg = 'HKLM:\Software\Nectarlink'
$progressFile = Join-Path $work 'remove.progress'
if ($FolderMatrix) {
    $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    New-ItemProperty $run -Name Nectarlink -Value "`"$exe`" --minimized" -Force | Out-Null
    $sendTo = Join-Path ([Environment]::GetFolderPath('SendTo')) 'NectarLink smoke.lnk'
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($sendTo)
    $shortcut.TargetPath = $exe
    $shortcut.Arguments = '--send-to smoke'
    $shortcut.Save()
    Check 'user entries exist' ((Get-ItemProperty $run).Nectarlink -and (Test-Path $sendTo))
    Remove-ItemProperty $reg -Name InstallDir
}
Set-Content $progressFile 'nectarlink progress'
$removing = [Diagnostics.Stopwatch]::StartNew()
Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList "/S /PROGRESS=$progressFile" -Wait
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $dir) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
# What the camera service still has loaded is deleted at the next restart.
$pending = @((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -ErrorAction SilentlyContinue).PendingFileRenameOperations |
    Where-Object { $_ } | ForEach-Object { $_ -replace '^(\*\d+)?\\\?\?\\', '' })
$left = @(Get-ChildItem -LiteralPath $dir -Recurse -File -Force -ErrorAction SilentlyContinue | Where-Object { $pending -notcontains $_.FullName } | ForEach-Object { $_.Name })
Check "uninstalling takes seconds, not minutes ($([int]$removing.Elapsed.TotalSeconds) s)" ($removing.Elapsed.TotalSeconds -lt 90)
Check "it uninstalls after the update$(if ($left) { " (left: $($left -join ', '))" })" ($left.Count -eq 0)
Check 'removal finished without errors' ((Get-Content $progressFile) -contains 'done' -and
    -not (Select-String -Path $progressFile -Pattern '^error ' -Quiet) -and -not (Test-Path $uninstallKey))
if ($FolderMatrix) {
    Check 'startup and Send to entries are gone' (-not (Get-ItemProperty $run).Nectarlink -and -not (Test-Path $sendTo))
}
if ($failed.Count) { throw "$($failed.Count) failed: $($failed -join '; ')" }
Write-Host "PASS: $case"
if ($FolderMatrix) {
    $case = 'Custom folders'
    & "$PSScriptRoot\smoke-custom-folders.ps1" -Setup $Setup -OldSetup $oldSetup -Staged $staged -Work $work
}
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
Write-Host "Upgrade from $oldVersion passed."
exit 0
