# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Installs, starts, quits and uninstalls the packaged app silently, checking
  each step. For CI (needs admin; changes this PC), not for everyday use.
#>
param(
    [string]$Setup
)

$ErrorActionPreference = 'Stop'

if (-not $Setup) {
    $arch = if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64) { 'arm64' } else { 'x64' }
    $pkgDir = Join-Path $PSScriptRoot '..\target\package'
    $match = Get-ChildItem (Join-Path $pkgDir "*-$arch-setup.exe") -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $match) {
        $match = Get-ChildItem (Join-Path $pkgDir '*-setup.exe') -ErrorAction SilentlyContinue | Select-Object -First 1
    }
    if ($match) { $Setup = $match.FullName }
}
if (-not $Setup -or -not (Test-Path $Setup)) { throw "no setup installer found to test under target\package" }
$dir = Join-Path $env:ProgramFiles 'Nectarlink'
$exe = Join-Path $dir 'nectarlink-desktop.exe'
$uninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink'
$thumbClsidKey = 'HKLM:\SOFTWARE\Classes\CLSID\{256B36F7-F365-48E4-BF7D-070585F2E415}'
$eventLogKey = 'HKLM:\SYSTEM\CurrentControlSet\Services\EventLog\Application\NectarLink Unlock'
$shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Nectarlink.lnk'
$desktopShortcut = Join-Path $env:PUBLIC 'Desktop\NectarLink.lnk'
$data = if ($env:RUNNER_TEMP) { Join-Path $env:RUNNER_TEMP 'nectarlink-smoke' } else { Join-Path $env:TEMP 'nectarlink-smoke' }

function Check($what, [bool]$ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}
# Rules by their exact name: netsh may match names regardless of case.
function FirewallRules([string]$name) {
    @(Get-NetFirewallRule -Direction Inbound -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -ceq $name })
}
function FirewallRule { (FirewallRules 'NectarLink phone connections').Count -eq 1 }
# Whether an allow entry for `$sid` grants every bit of `$rights`.
function Test-TaskRights($sd, [string]$sid, [int]$rights) {
    [bool]($sd.DiscretionaryAcl | Where-Object {
        $_.AceQualifier -eq 'AccessAllowed' -and $_.SecurityIdentifier.Value -eq $sid -and
        ($_.AccessMask -band $rights) -eq $rights })
}
# Whether anyone but SYSTEM and administrators may write, delete or re-permission it.
function Test-OthersMayWrite($sd) {
    # FILE_WRITE_DATA, APPEND, WRITE_EA, WRITE_ATTRIBUTES, DELETE, WRITE_DAC,
    # WRITE_OWNER, GENERIC_ALL, GENERIC_WRITE.
    $write = 0x2 -bor 0x4 -bor 0x10 -bor 0x100 -bor 0x10000 -bor 0x40000 -bor 0x80000 -bor 0x10000000 -bor 0x40000000
    [bool]($sd.DiscretionaryAcl | Where-Object {
        $_.AceQualifier -eq 'AccessAllowed' -and
        $_.SecurityIdentifier.Value -notin @('S-1-5-18', 'S-1-5-32-544') -and
        ($_.AccessMask -band $write) -ne 0 })
}
# Whether anyone but SYSTEM and administrators may delete or re-permission the
# folder itself, or delete what's in it whatever its own rights (users may still
# add to it and change its files: what it hands on to children doesn't count).
function Test-OthersMayReplace($path) {
    $acl = Get-Acl $path
    $sd = New-Object System.Security.AccessControl.RawSecurityDescriptor $acl.Sddl
    # FILE_DELETE_CHILD, DELETE, WRITE_DAC, WRITE_OWNER, GENERIC_ALL.
    $replace = 0x40 -bor 0x10000 -bor 0x40000 -bor 0x80000 -bor 0x10000000
    $acl.Owner -ne 'BUILTIN\Administrators' -or [bool]($sd.DiscretionaryAcl | Where-Object {
        $_.AceQualifier -eq 'AccessAllowed' -and
        ([int]$_.AceFlags -band 0x08) -eq 0 -and
        $_.SecurityIdentifier.Value -notin @('S-1-5-18', 'S-1-5-32-544') -and
        ($_.AccessMask -band $replace) -ne 0 })
}
function UpdateTask {
    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    try { $scheduler.GetFolder('\').GetTask('Nectarlink Update') } catch { $null }
}

# The shared update folder as someone could have left it before setup.
$shared = Join-Path $env:ProgramData 'Nectarlink'
New-Item -ItemType Directory -Force (Join-Path $shared 'updates') | Out-Null
icacls.exe (Join-Path $shared 'updates') /grant '*S-1-1-0:(OI)(CI)F' | Out-Null
Check "the shared update folder starts out open" (Test-OthersMayReplace (Join-Path $shared 'updates'))

Write-Host "Installing $Setup"
$run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "the app is installed" (Test-Path $exe)
Check "an uninstaller is installed" (Test-Path (Join-Path $dir 'uninstall.exe'))
$thumbDll = Join-Path $dir 'nectarlink_thumbprov.dll'
Check "the thumbnail provider DLL is installed" (Test-Path $thumbDll)
Check "the thumbnail provider CLSID is registered" (
    (Test-Path $thumbClsidKey) -and
    (Get-ItemProperty $thumbClsidKey).DisableProcessIsolation -eq 1 -and
    (Get-ItemProperty (Join-Path $thumbClsidKey 'InprocServer32')).'(default)' -eq $thumbDll -and
    (Get-ItemProperty (Join-Path $thumbClsidKey 'InprocServer32')).ThreadingModel -eq 'Both')
$agent = Join-Path $dir 'nectarlink-agent.exe'
Check "the agent command is installed next to the app" (Test-Path $agent)
& $agent --help | Out-Null
Check "the agent command runs" ($LASTEXITCODE -eq 0)
Check "it's in Apps (uninstall entry)" (Test-Path $uninstallKey)
$eventLog = Get-ItemProperty $eventLogKey -ErrorAction SilentlyContinue
Check "the unlock event log source points to nectarlink_credprov.dll" (
    $null -ne $eventLog -and
    $eventLog.EventMessageFile -eq (Join-Path $dir 'nectarlink_credprov.dll') -and
    $eventLog.TypesSupported -eq 7)
Check "it's in the Start menu" (Test-Path $shortcut)
Check "a first install adds a desktop shortcut" (Test-Path $desktopShortcut)
Check "the firewall lets phones in" ([bool](FirewallRule))
Check "license notices are included" ((Get-Item (Join-Path $dir 'THIRD-PARTY-NOTICES.txt')).Length -gt 100KB)
$task = UpdateTask
Check "the update task is registered" ($null -ne $task)
$updater = Join-Path $dir 'updater\nectarlink-updater.exe'
Check "the updater is in a folder of its own" (Test-Path $updater)
Check "the update task runs the updater as SYSTEM" (
    $task.Definition.Principal.UserId -match '^(SYSTEM|S-1-5-18|NT AUTHORITY\\SYSTEM)$' -and
    $task.Definition.Actions.Item(1).Path.Trim('"') -eq $updater -and
    $task.Definition.Actions.Item(1).Arguments -eq '--service')
# 4: the DACL. Signed-in users may read and run it, not change it. Windows
# reports the rights it maps them to (GRGX comes back as 0x1200a9), so check
# the access masks rather than the text.
$sddl = $task.GetSecurityDescriptor(4)
Write-Host "update task permissions: $sddl"
$sd = New-Object System.Security.AccessControl.RawSecurityDescriptor $sddl
Check "SYSTEM and administrators may change the update task" (
    ((Test-TaskRights $sd 'S-1-5-18' 0x1F01FF) -or (Test-TaskRights $sd 'S-1-5-18' 0x10000000)) -and
    ((Test-TaskRights $sd 'S-1-5-32-544' 0x1F01FF) -or (Test-TaskRights $sd 'S-1-5-32-544' 0x10000000)))
# FILE_EXECUTE, or GENERIC_EXECUTE if it isn't mapped.
Check "signed-in users may start the update task" (
    (Test-TaskRights $sd 'S-1-5-11' 0x20) -or (Test-TaskRights $sd 'S-1-5-11' 0x20000000))
Check "nobody else may change or delete the update task" (-not (Test-OthersMayWrite $sd))
Check "users can't replace the shared update folder" (-not (Test-OthersMayReplace $shared))
Check "users can't replace the downloads folder in it" (-not (Test-OthersMayReplace (Join-Path $shared 'updates')))

# The file that keeps the downloads folder from ever being empty.
function KeptFiles { @(Get-ChildItem (Join-Path $shared 'updates') -Filter 'keep.*' -Force -ErrorAction SilentlyContinue) }
$kept = KeptFiles
Check "setup keeps one file in the downloads folder" ($kept.Count -eq 1)
Check "users can't change or delete it" (-not (Test-OthersMayWrite (
    New-Object System.Security.AccessControl.RawSecurityDescriptor (Get-Acl -LiteralPath $kept[0].FullName).Sddl)))

# What Windows makes from its "allow access" prompt, named after the app (#782):
# an update leaves it, and uninstalling removes it with the app.
netsh advfirewall firewall add rule name=NectarLink dir=in action=allow program="$exe" enable=yes profile=private protocol=UDP | Out-Null
$run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
$keptNow = KeptFiles
Check "an update leaves one such file, a new one" ($keptNow.Count -eq 1 -and $keptNow[0].Name -ne $kept[0].Name)
Check "an update keeps the rules Windows made from its prompt" ((FirewallRules 'NectarLink').Count -eq 1)
Check "an update keeps a single firewall rule of its own" ([bool](FirewallRule))

# The desktop shortcut: an update (no /DESKTOP, as the updater runs it) leaves
# a deleted one deleted; the setup window's choice adds or removes it.
Remove-Item $desktopShortcut
$run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "an update doesn't bring back a deleted desktop shortcut" (-not (Test-Path $desktopShortcut))
$run = Start-Process $Setup -ArgumentList '/S', '/DESKTOP=1' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "asking for a desktop shortcut adds it" (Test-Path $desktopShortcut)
$run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "an update keeps the desktop shortcut" (Test-Path $desktopShortcut)
$run = Start-Process $Setup -ArgumentList '/S', '/DESKTOP=0' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "declining a desktop shortcut removes it" (-not (Test-Path $desktopShortcut))
$run = Start-Process $Setup -ArgumentList '/S', '/DESKTOP=1' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)

# The installed copy starts on its own files and quits when asked.
$app = Start-Process $exe -ArgumentList '--minimized', '--data-dir', $data -PassThru
Start-Sleep 8
Check "the installed app keeps running" (-not $app.HasExited)
Start-Process $exe -ArgumentList '--quit', '--data-dir', $data -Wait
Check "the app quits when asked" ($app.WaitForExit(15000))
Check "it shut down cleanly" ($app.ExitCode -eq 0)

# As the app leaves it beside a download (updater/download.rs).
Set-Content (Join-Path $shared 'updates\update.sig.json') '{}'
Write-Host "Uninstalling"
Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -Wait
# The uninstaller runs from a copy in %TEMP%, so it returns before it's done.
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $dir) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
Check "the app folder is gone" (-not (Test-Path $dir))
Check "the uninstall entry is gone" (-not (Test-Path $uninstallKey))
Check "the downloads folder is gone" (-not (Test-Path (Join-Path $shared 'updates')))
Check "the thumbnail provider CLSID is gone" (-not (Test-Path $thumbClsidKey))
Check "the unlock event log source is gone" (-not (Test-Path $eventLogKey))
Check "the Start menu shortcut is gone" (-not (Test-Path $shortcut))
Check "the desktop shortcut is gone" (-not (Test-Path $desktopShortcut))
Check "the firewall rule is gone" ((FirewallRules 'NectarLink phone connections').Count -eq 0)
Check "the prompt's firewall rules are gone" ((FirewallRules 'NectarLink').Count -eq 0)
Check "the update task is gone" ($null -eq (UpdateTask))

# A folder the user picked (#102), with a space in it, as the setup window
# passes it: /D last and unquoted. Its parent doesn't exist, so setup
# creates both and locks them like Program Files.
$top = 'C:\nl smoke'
$custom = Join-Path $top 'Apps\Nectarlink'
$customExe = Join-Path $custom 'nectarlink-desktop.exe'
$reg = 'HKLM:\Software\Nectarlink'
function Test-Locked($path) {
    $acl = Get-Acl $path
    $sd = New-Object System.Security.AccessControl.RawSecurityDescriptor $acl.Sddl
    $acl.Owner -eq 'BUILTIN\Administrators' -and -not (Test-OthersMayWrite $sd)
}
Write-Host "Installing into $custom"
$run = Start-Process $Setup -ArgumentList "/S /ADMINONLY=1 /D=$custom" -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "the app is installed in the chosen folder" (Test-Path $customExe)
Check "nothing went into Program Files" (-not (Test-Path $dir))
Check "the chosen folder is locked like Program Files" (Test-Locked $custom)
Check "the folder setup created above it is locked too" (Test-Locked $top)
$task = UpdateTask
Check "an admin-only folder gets the update task" ($null -ne $task)
$path = $task.Definition.Actions.Item(1).Path.Trim('"')
Check "it runs the updater in the chosen folder ($path)" ((Test-Path $path) -and (Split-Path $path) -eq (Join-Path $custom 'updater'))
Check "the chosen folder is remembered" ((Get-ItemProperty $reg).InstallDir -eq $custom -and (Get-ItemProperty $reg).AdminOnlyFolder -eq 1)
$customEventLog = Get-ItemProperty $eventLogKey -ErrorAction SilentlyContinue
Check "the unlock event log source points to the chosen folder" (
    $null -ne $customEventLog -and
    $customEventLog.EventMessageFile -eq (Join-Path $custom 'nectarlink_credprov.dll') -and
    $customEventLog.TypesSupported -eq 7)
$updateLog = Join-Path ([IO.Path]::GetTempPath()) 'custom-update.progress'
# Setup only adds to a file that starts like this, as its window makes it.
Set-Content $updateLog 'nectarlink progress'
$run = Start-Process $Setup -ArgumentList "/S /PROGRESS=$updateLog" -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
if (Select-String -Path $updateLog -Pattern '^error ' -Quiet) {
    Write-Host "update progress:"; Get-Content $updateLog | Write-Host
    $env:NECTARLINK_INSTDIR = $custom
    $check = Join-Path $PSScriptRoot '..\desktop\installer\check-folder.ps1'
    # Setup runs it in Windows PowerShell 5.1, like this.
    $out = & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -Command "try { & '$check' -AdminOnly 1 -Existing; 'passed when run alone' } catch { 'folder check: ' + `$_.Exception.Message + ' at ' + `$_.InvocationInfo.PositionMessage }" 2>&1
    $out | Write-Host
}
Check "an update goes to the chosen folder" ((Test-Path $customExe) -and -not (Test-Path $dir) -and
    -not (Select-String -Path $updateLog -Pattern '^error ' -Quiet))
Check "setup told how it went" (Select-String -Path $updateLog -Pattern '^done' -Quiet)
Check "an update keeps the update task" ($null -ne (UpdateTask))
Start-Process (Join-Path $custom 'uninstall.exe') -ArgumentList '/S' -Wait
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $custom) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
Check "uninstalling removes the chosen folder" (-not (Test-Path $custom))
Check "uninstalling removes the update task" ($null -eq (UpdateTask))
Check "uninstalling removes the unlock event log source" (-not (Test-Path $eventLogKey))

# Where folders above it aren't admin-only: no task running it as SYSTEM.
$run = Start-Process $Setup -ArgumentList "/S /ADMINONLY=0 /D=$custom" -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "the app is installed there" (Test-Path $customExe)
Check "a folder others could swap gets no update task" ($null -eq (UpdateTask))
Check "a folder others could swap does not register the global thumbnail provider" (-not (Test-Path $thumbClsidKey))
Check "updates there will ask" ((Get-ItemProperty $reg).AdminOnlyFolder -eq 0)
$run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check "setup exited with $($run.ExitCode)" ($run.ExitCode -eq 0)
Check "an update there still adds no update task" ($null -eq (UpdateTask))
Start-Process (Join-Path $custom 'uninstall.exe') -ArgumentList '/S' -Wait
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $custom) -and (Get-Date) -lt $deadline) { Start-Sleep 1 }
Check "it uninstalls from there" (-not (Test-Path $custom))

# A folder that already has files in it is refused.
$busy = Join-Path $top 'Busy\Nectarlink'
New-Item -ItemType Directory -Force $busy | Out-Null
Set-Content (Join-Path $busy 'someone-elses.txt') 'x'
$run = Start-Process $Setup -ArgumentList "/S /ADMINONLY=1 /D=$busy" -Wait -PassThru
Check "a folder with files in it is refused" ($run.ExitCode -ne 0 -and -not (Test-Path (Join-Path $busy 'nectarlink-desktop.exe')))
Check "a refused folder leaves no update task" ($null -eq (UpdateTask))
Remove-Item -Recurse -Force $top
Write-Host "Installer smoke test passed."
# netsh reports "no rules match" with a failing exit code; that was the point.
exit 0
