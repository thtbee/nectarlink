# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  The update as it reaches a user's PC: installs a published version, lets it
  run on the channel that has it, starts its update task and waits until that has
  found the new version in the signed feed, downloaded, checked and installed
  it. Then compares the PC with one where the new version was installed fresh.
  For CI (update-check.yml; needs admin; changes this PC and uses the real data
  folder), never for a PC somebody uses.
#>
param(
    # The published version to start from: v0.1.8-nightly.8.
    [string]$From,
    # The version the update has to bring: 0.1.8-nightly.9.
    [string]$To,
    # Only copies the logs there are into this folder.
    [string]$CollectLogs
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$dir = Join-Path $env:ProgramFiles 'Nectarlink'
$exe = Join-Path $dir 'nectarlink-desktop.exe'
$log = Join-Path $dir 'update.log'
$shared = Join-Path $env:ProgramData 'Nectarlink'
$data = Join-Path $env:LOCALAPPDATA 'Nectarlink'
$taskName = 'Nectarlink Update'
$uninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink'

if ($CollectLogs) {
    # Whatever is there, wherever the check stopped.
    $ErrorActionPreference = 'Continue'
    New-Item -ItemType Directory -Force $CollectLogs | Out-Null
    foreach ($file in $log, (Join-Path $dir 'sparse-package.log')) {
        if (Test-Path $file) { Copy-Item $file $CollectLogs }
    }
    if (Test-Path (Join-Path $data 'logs')) { Copy-Item -Recurse (Join-Path $data 'logs') (Join-Path $CollectLogs 'app-logs') }
    & {
        '--- Installed version'
        (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion
        '--- Tasks'
        Get-ScheduledTask -TaskName 'Nectarlink*' -ErrorAction SilentlyContinue | ForEach-Object {
            $_ | Format-List TaskName, State
            $_ | Get-ScheduledTaskInfo | Format-List LastRunTime, LastTaskResult
        }
        '--- Processes'
        Get-Process | Where-Object Name -like 'nectarlink*' | Format-Table Id, Name, StartTime, Path
        '--- Registry'
        Get-ItemProperty 'HKLM:\Software\Nectarlink' -ErrorAction SilentlyContinue | Format-List
        '--- Files'
        foreach ($folder in $dir, $shared, "$env:SystemRoot\SystemTemp") {
            Get-ChildItem -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue | Format-Table Length, LastWriteTime, FullName -AutoSize
        }
    } | Out-File (Join-Path $CollectLogs 'state.txt') -Width 400
    # Crashes of the app or of setup.
    Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 1, 2; StartTime = (Get-Date).AddHours(-2) } -ErrorAction SilentlyContinue |
        Format-List TimeCreated, ProviderName, Message | Out-File (Join-Path $CollectLogs 'events.txt') -Width 400
    exit 0
}

function Check($what, [bool]$ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}
$version = '\d+\.\d+\.\d+(-nightly\.\d+)?'
if ($From -notmatch "^v$version$") { throw "-From takes a published tag like v0.1.8-nightly.8, not '$From'" }
if ($To -notmatch "^$version$") { throw "-To takes a version like 0.1.8-nightly.9, not '$To'" }
$old = $From.TrimStart('v')
if (Test-Path $data) { throw "$data is there already: this check needs a clean PC" }

$work = Join-Path ($(if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP })) 'nectarlink-real-update'
New-Item -ItemType Directory -Force $work | Out-Null
# The published setup of a version, checked against its release's sums.
function Get-Setup([string]$wanted) {
    $name = "Nectarlink-$wanted-x64-setup.exe"
    $to = Join-Path $work $wanted
    for ($round = 1; ; $round++) {
        gh release download "v$wanted" --repo offhive/nectarlink --dir $to --clobber --pattern $name --pattern SHA256SUMS.txt | Out-Host
        if ($LASTEXITCODE -eq 0) { break }
        if ($round -eq 4) { throw "can't download $name" }
        Start-Sleep (20 * $round)
    }
    $setup = Join-Path $to $name
    $listed = Get-Content (Join-Path $to 'SHA256SUMS.txt') |
        Where-Object { $_ -match "^([0-9a-f]{64})\s+\*?$([regex]::Escape($name))$" } | ForEach-Object { $Matches[1] } | Select-Object -First 1
    Check "$name is the published one (SHA-256)" ($listed -and (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower() -eq $listed) | Out-Host
    $setup
}
function DisplayVersion { (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion }
# Take it as @(LogLines): one line alone comes back as a string.
function LogLines { @(Get-Content $log -ErrorAction SilentlyContinue) }
function RunningApp { Get-Process -Name 'nectarlink-desktop' -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Select-Object -First 1 }
# Every file but the logs, with its hash. Windows' camera service or the sign-in
# screen may keep an old DLL, set aside, until the next restart.
function InstalledFiles {
    @(Get-ChildItem -LiteralPath $dir -Recurse -File -Force |
        Where-Object { $_.Name -notin 'update.log', 'update-result.json', 'sparse-package.log' -and $_.Name -notlike '*.dll.*.old' -and
            # The version before is kept, and the updater takes over once the new version ran well.
            $_.FullName -notlike "$dir\previous*" -and $_.FullName -notlike "$dir\updater\*" } |
        ForEach-Object { "$($_.FullName.Substring($dir.Length + 1)) $((Get-FileHash -LiteralPath $_.FullName).Hash)" } | Sort-Object)
}
function UpdateLeftovers {
    @(Get-ChildItem -LiteralPath $dir -Force |
        Where-Object { $_.Name -in 'new', 'new.version', 'undone', 'update.busy', 'finish-update.cmd' -or ($_.Name -like '*.old' -and $_.Name -notlike '*.dll.*.old') } |
        ForEach-Object Name) +
        # The updater has one that stays. Before it, the task was only there while files were swapped.
        @(Get-ScheduledTask -TaskName 'Nectarlink Finish Update' -ErrorAction SilentlyContinue |
            Where-Object { $_.Actions[0].Execute.Trim('"') -ne "$dir\updater\nectarlink-updater.exe" } | ForEach-Object TaskName) +
        @(if ((Get-ItemProperty 'HKLM:\Software\Nectarlink').PSObject.Properties['Updating']) { 'Updating' })
}
# Who may do what: the update task, the folder it reads the channel from, and
# the firewall rule. smoke-installer.ps1 checks what a fresh install sets up.
function Permissions {
    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    $task = $scheduler.GetFolder('\').GetTask($taskName)
    $action = $task.Definition.Actions.Item(1)
    "task: $($task.Definition.Principal.UserId) runs $($action.Path) $($action.Arguments), $($task.GetSecurityDescriptor(4))"
    foreach ($folder in $shared, (Join-Path $shared 'updates')) { "${folder}: $((Get-Acl $folder).Sddl)" }
    Get-NetFirewallRule -DisplayName 'NectarLink phone connections' | ForEach-Object {
        "firewall: $($_.DisplayName) $($_.Direction) $($_.Action) $($_.Profile) $($_.Enabled) $(($_ | Get-NetFirewallApplicationFilter).Program)"
    }
}
# Whether anyone but SYSTEM, administrators and Windows itself may change the
# app's folder. The update task runs what's in it as SYSTEM.
function OthersMayWrite {
    $trusted = 'S-1-5-18', 'S-1-5-32-544', 'S-1-3-0', 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464'
    # Write data, append, delete child, delete, change permissions and owner; generic write and all.
    $write = 0x2 -bor 0x4 -bor 0x40 -bor 0x10000 -bor 0x40000 -bor 0x80000 -bor 0x40000000 -bor 0x10000000
    @((Get-Acl $dir).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) | Where-Object {
        $_.AccessControlType -eq 'Allow' -and $_.IdentityReference.Value -notin $trusted -and ([int]$_.FileSystemRights -band $write) -ne 0
    } | ForEach-Object { "$($_.IdentityReference.Value) $($_.FileSystemRights)" })
}
# What the app does once the new version is unpacked (updater/trial.rs): tries it on a copy of
# the data, and answers. Updaters up to 0.1.8-nightly.9 unpack and install in one go.
function TryNewVersion {
    $new = Join-Path $dir 'new\nectarlink-desktop.exe'
    $trial = Join-Path $work 'trial'
    Remove-Item -Recurse -Force $trial -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $trial | Out-Null
    foreach ($file in 'desktop-settings.json') { Copy-Item (Join-Path $data $file) $trial }
    $said = Join-Path $work 'trial.txt'
    $run = Start-Process $new -ArgumentList '--trial', '--data-dir', $trial -PassThru -NoNewWindow -RedirectStandardOutput $said -WorkingDirectory $work
    $null = $run.Handle
    $ended = $run.WaitForExit(60000)
    Get-Content $said | ForEach-Object { Write-Host "  trial: $_" }
    Check 'the new version passes its trial' ($ended -and $run.ExitCode -eq 0 -and (Get-Content $said)[-1] -eq 'ready') | Out-Host
    Set-Content (Join-Path $shared 'update-trial') "ok $To" -NoNewline
}
# Starts the task as the app does and gives the first line it adds to the log, after the one that
# it's looking.
function RunTask {
    $before = @(LogLines).Count
    $new = { @(LogLines) | Select-Object -Skip $before | Where-Object { $_ -notmatch '\] looking for the update$' } | Select-Object -First 1 }
    schtasks.exe /Run /TN $taskName | Out-Host
    Check 'the update task starts' ($LASTEXITCODE -eq 0) | Out-Host
    $deadline = (Get-Date).AddMinutes(5)
    while (-not ($said = & $new)) {
        if ((Get-Date) -gt $deadline) { throw 'the update task logged nothing within 5 minutes' }
        Start-Sleep 2
    }
    $said
}

Write-Host "Installing $old, as published"
$run = Start-Process (Get-Setup $old) -ArgumentList '/S' -Wait -PassThru
Check "$old is installed" ($run.ExitCode -eq 0 -and (DisplayVersion) -eq $old)

# The channel is a choice in Settings; the app passes it on to the task. A release is taken from
# Stable, where most people are. On Nightly the task could still find the newest nightly instead,
# while GitHub's cache has the old stable feed.
$channel = if ($To -match 'nightly') { 'nightly' } else { 'stable' }
New-Item -ItemType Directory $data | Out-Null
$settings = Join-Path $data 'desktop-settings.json'
@{ updateChannel = $channel; walkthroughCompleted = $true } | ConvertTo-Json | Set-Content $settings -Encoding utf8NoBOM
$app = Start-Process $exe -ArgumentList '--minimized' -PassThru
Start-Sleep 15
Check "$old keeps running" (-not $app.HasExited)
Check 'the task was told the channel' ((Get-Content (Join-Path $shared 'update-channel') -Raw).Trim() -eq $channel)
$identity = Join-Path $data 'identity.key'
$identityHash = (Get-FileHash $identity -Algorithm SHA256).Hash
# Setup asks a running copy to quit and come back. Older ones don't
# listen for that, and are ended.
$comesBack = try { [Threading.EventWaitHandle]::OpenExisting('Global\NectarLink.Update.0').Dispose(); $true } catch [Threading.WaitHandleCannotBeOpenedException] { $false }

Write-Host "Updating to $To"
$took = [Diagnostics.Stopwatch]::StartNew()
# GitHub serves the feed from a cache for a few minutes after it changed.
for ($round = 1; ; $round++) {
    $said = RunTask
    Write-Host "the task: $said"
    if ($said -notmatch '\] (up to date|couldn''t check: .*)$') { break }
    if ($round -eq 8) { throw "the task found no update in 8 tries: $said" }
    Start-Sleep 75
}
if ($said -match '\] unpacked ') {
    TryNewVersion
    $deadline = (Get-Date).AddMinutes(1)
    while (@(LogLines)[-1] -match '\] unpacked ' -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
    $said = LogLines | Where-Object { $_ -match '\] installing ' } | Select-Object -Last 1
}
# A version without this updater (0.1.8): its setup did all of it when it was asked to unpack
# only, and the updater says so after setup's own line (desktop/update/src/service.rs).
$withoutUpdater = "\] $([regex]::Escape($To)) is installed, and does its updates without this program$"
if ($said -eq 'setup finished' -or $said -match $withoutUpdater) {
    $deadline = (Get-Date).AddMinutes(1)
    while (@(LogLines)[-1] -notmatch $withoutUpdater) {
        if ((Get-Date) -gt $deadline) { throw "the updater didn't say that $To is installed" }
        Start-Sleep 1
    }
    $finished = @(LogLines)[-2] -eq 'setup finished'
} else {
    Check "it installs $To" ($said -match "\] installing $([regex]::Escape($To))$")
    $deadline = (Get-Date).AddMinutes(10)
    while (@(LogLines)[-1] -notmatch '^setup (finished|stopped)') {
        if ((Get-Date) -gt $deadline) { throw "setup didn't finish within 10 minutes" }
        Start-Sleep 2
    }
    $finished = @(LogLines)[-1] -eq 'setup finished'
}
Write-Host "It took $([int]$took.Elapsed.TotalSeconds) s"
LogLines | ForEach-Object { Write-Host "  update.log: $_" }
Check 'the log says it finished' $finished
Check "$To is the version recorded" ((DisplayVersion) -eq $To)

if ($comesBack) {
    $deadline = (Get-Date).AddSeconds(90)
    while (-not (RunningApp) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
    $app = RunningApp
    Check 'the app came back by itself' ($null -ne $app)
} else {
    Write-Host "::notice::$old can't come back by itself after an update another program started; opening $To here"
    $app = Start-Process $exe -ArgumentList '--minimized' -PassThru
}
# Without the handle, ExitCode stays empty after the process exits.
$null = $app.Handle
Start-Sleep 10
Check "$To keeps running" (-not $app.HasExited)
Check 'the app that runs is the new one' ((Get-Item $app.Path).VersionInfo.ProductVersion -eq $To)
Check "it kept this PC's identity" ((Get-FileHash $identity -Algorithm SHA256).Hash -eq $identityHash)
Check 'it kept the channel' ((Get-Content $settings -Raw | ConvertFrom-Json).updateChannel -eq $channel)
$left = UpdateLeftovers
Check "nothing of the update is left$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)
$others = OthersMayWrite
Check "only administrators may change the app's folder$(if ($others) { " (also: $($others -join ', '))" })" ($others.Count -eq 0)

# The updater that was just installed has to find the next one.
$said = RunTask
Check "the new version's own update task reads the feed ($said)" ($said -match '\] up to date$')
Start-Process $exe -ArgumentList '--quit' -Wait
Check 'the app quits when asked' ($app.WaitForExit(15000) -and $app.ExitCode -eq 0)

Write-Host "Comparing with a fresh install of $To"
$updated = InstalledFiles
$updatedPermissions = Permissions
Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -Wait
# The uninstaller runs from a copy in %TEMP%, so it returns before it's done.
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $uninstallKey) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
Check 'it uninstalls after the update' (-not (Test-Path $uninstallKey))
while ((Test-Path $dir) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
$run = Start-Process (Get-Setup $To) -ArgumentList '/S' -Wait -PassThru
Check "$To installs on its own" ($run.ExitCode -eq 0 -and (DisplayVersion) -eq $To)
function Compare-WithFresh($what, $fresh, $updated) {
    $changed = @(Compare-Object $fresh $updated | ForEach-Object {
        "$(if ($_.SideIndicator -eq '<=') { 'only installed fresh' } else { 'only after the update' }): $($_.InputObject)" })
    $changed | ForEach-Object { Write-Host "  $_" }
    Check $what ($changed.Count -eq 0)
}
Compare-WithFresh "all $($updated.Count) files are the new version's" (InstalledFiles) $updated
Compare-WithFresh 'the update task, its folder and the firewall rule are as after a fresh install' (Permissions) $updatedPermissions
Write-Host "The update from $old to $To passed."
exit 0
