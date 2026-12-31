# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Run by smoke-upgrade.ps1 on a disposable Windows runner, after the default
# install has been removed. Stop on failure: each case shares the machine.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$OldSetup,
    [Parameter(Mandatory)][string]$Staged,
    [Parameter(Mandatory)][string]$Work
)

$ErrorActionPreference = 'Stop'
$reg = 'HKLM:\Software\Nectarlink'
$expected = (Get-FileHash "$Staged\nectarlink-desktop.exe").Hash
$case = 'AdminOnly=1 with creator-owned files'
$folder = $null

# Setup's progress says only that a folder failed; show what it found there.
function Describe-Folder($path) {
    if (!$path) { return }
    try {
        if (!(Test-Path -LiteralPath $path)) { Write-Host "$path doesn't exist"; return }
        $item = Get-Item -LiteralPath $path -Force
        $volume = Get-Volume -DriveLetter $item.FullName[0] -ErrorAction SilentlyContinue
        Write-Host "$path ($($item.Attributes), $($volume.FileSystemType)), $(@(Get-ChildItem -LiteralPath $path -Force).Count) entries"
        icacls.exe $path | Write-Host
    } catch {
        Write-Host "Couldn't describe ${path}: $_"
    }
}

trap {
    Describe-Folder $folder
    if ($folder) { Describe-Folder (Split-Path $folder) }
    Describe-Activity
    throw "$case - $_"
}

# Anything else that could install into a folder meanwhile.
function Describe-Activity {
    try {
        if ($folder -and (Test-Path -LiteralPath $folder)) {
            $item = Get-Item -LiteralPath $folder -Force
            Write-Host "created $($item.CreationTimeUtc.ToString('o')), now $([DateTime]::UtcNow.ToString('o'))"
        }
        $task = Get-ScheduledTask -TaskName 'Nectarlink Update' -ErrorAction SilentlyContinue
        if ($task) {
            $info = $task | Get-ScheduledTaskInfo
            Write-Host "update task: $($task.State), last run $($info.LastRunTime), result $($info.LastTaskResult), runs $($task.Actions.Execute) $($task.Actions.Arguments)"
        } else { Write-Host 'no update task' }
        Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'nectarlink|setup|uninst|Au_' } |
            ForEach-Object { Write-Host "process $($_.ProcessId) $($_.Name) started $($_.CreationDate): $($_.CommandLine)" }
    } catch {
        Write-Host "Couldn't describe activity: $_"
    }
}

function Invoke-Setup($program, $options = '', $refusal = '') {
    $log = Join-Path $Work "$([guid]::NewGuid()).progress"
    # Setup only adds to a file that starts like this, as its window makes it.
    Set-Content $log 'nectarlink progress'
    $process = Start-Process $program -ArgumentList "/S /PROGRESS=$log $options".TrimEnd() -Wait -PassThru
    # uninstall.exe hands off to a temporary copy. Its progress is authoritative.
    $deadline = (Get-Date).AddSeconds(60)
    do {
        $lines = @(Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -ne 'nectarlink progress' })
        if ($lines -match '^(done$|error )') { break }
        Start-Sleep -Milliseconds 200
    } while ((Get-Date) -lt $deadline)
    if ($refusal) {
        if ($lines.Count -ne 1 -or $lines[0] -notmatch "^error $refusal") {
            throw "Expected refusal before changes from $program, got: $lines"
        }
    } elseif ($process.ExitCode -ne 0 -or $lines -match '^error ' -or $lines -notcontains 'done') {
        throw "$program exited $($process.ExitCode): $lines"
    }
}

function Check-Install($folder, $mode) {
    $installed = Get-ItemProperty $reg
    if ($installed.InstallDir -ne $folder -or $installed.AdminOnlyFolder -ne $mode -or
        !(Test-Path "$folder\nectarlink-desktop.exe")) { throw "Wrong installation at $folder" }
}

function Upgrade($folder, $mode) {
    # An unchanged display version and an existing exe don't prove setup ran.
    $stale = Join-Path $folder 'qml\old-module.txt'
    Set-Content $stale 'old'
    Invoke-Setup $Setup
    Check-Install $folder $mode
    if (Test-Path $stale) { throw 'Old QML contents left in place' }
    if ((Get-FileHash "$folder\nectarlink-desktop.exe").Hash -ne $expected) { throw 'App not replaced' }
    $task = Get-ScheduledTask -TaskName 'Nectarlink Update' -ErrorAction SilentlyContinue
    if ([bool]$task -ne [bool]$mode) { throw 'Wrong update task state' }
}

function Uninstall($folder) {
    Invoke-Setup "$folder\uninstall.exe"
    if ((Test-Path $folder) -or (Test-Path $reg)) { throw "Installation left at $folder" }
}

# After the Share package registration: the folder inherits nothing from
# its parent, and nothing in it lets Users or Authenticated Users write.
function Check-Closed($folder) {
    if (!(Get-Acl -LiteralPath $folder).AreAccessRulesProtected) { throw "$folder inherits from its parent" }
    foreach ($entry in @(Get-Item -LiteralPath $folder) + @(Get-ChildItem -LiteralPath $folder -Recurse -Force)) {
        $sd = [Security.AccessControl.RawSecurityDescriptor]::new((Get-Acl -LiteralPath $entry.FullName).GetSecurityDescriptorBinaryForm(), 0)
        foreach ($ace in $sd.DiscretionaryAcl) {
            if ([string]$ace.AceType -like 'AccessAllowed*' -and !([int]$ace.AceFlags -band 8) -and
                $ace.SecurityIdentifier.Value -in 'S-1-5-32-545', 'S-1-5-11' -and ($ace.AccessMask -band 0x500d0156)) {
                throw ('{0} lets {1} write: 0x{2:x8}' -f $entry.FullName, $ace.SecurityIdentifier.Value, $ace.AccessMask)
            }
        }
    }
}

# A program running in $path, which keeps the folder open.
function Hold-Folder($path) {
    $holder = Start-Process "$env:SystemRoot\System32\ping.exe" -ArgumentList '-n 600 127.0.0.1' -WorkingDirectory $path -WindowStyle Hidden -PassThru
    Start-Sleep 1
    if ($holder.HasExited) { throw "Nothing keeps $path open" }
    $holder
}

function Stop-Holder($holder) {
    $holder | Stop-Process -Force
    $holder.WaitForExit()
}

# Tells a folder from another one made later under its name.
function Folder-Id($path) {
    $id = fsutil.exe file queryFileID $path
    if ($LASTEXITCODE) { throw "No file ID for $path" }
    "$id"
}

function Set-TestOwner($path, $sid) {
    icacls.exe $path /setowner "*$sid" | Out-Null
    if ($LASTEXITCODE -or (Get-Acl $path).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $sid) {
        throw "Could not set owner on $path"
    }
}

$id = [guid]::NewGuid().ToString('N').Substring(0, 8)
$parent = "C:\nl-$id"
$folder = Join-Path $parent 'Nectarlink'
New-Item -ItemType Directory -Path $parent | Out-Null
Set-TestOwner $parent 'S-1-5-32-544'
icacls.exe $parent /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:(OI)(CI)RX' | Out-Null
if ($LASTEXITCODE) { throw 'Could not lock the parent folder' }
$user = New-LocalUser -Name "nl-$id" -Disabled -NoPassword
try {
    # Use a user-owned empty target, then change only files, never directories.
    New-Item -ItemType Directory -Path $folder | Out-Null
    Set-TestOwner $folder $user.SID.Value
    $keep = Join-Path $folder 'keep.txt'
    Set-Content $keep 'keep'
    $before = (Get-Acl $folder).Sddl
    Invoke-Setup $Setup "/ADMINONLY=1 /D=$folder" -refusal 'Setup '
    if ((Get-Acl $folder).Sddl -ne $before -or (Get-Content $keep) -ne 'keep') {
        throw 'Setup changed a populated folder'
    }
    Remove-Item -LiteralPath $keep
    # Something runs in the empty folder: setup can't make its own, so it stops.
    $holder = Hold-Folder $folder
    try { Invoke-Setup $Setup "/ADMINONLY=1 /D=$folder" -refusal 'Setup ' }
    finally { Stop-Holder $holder }
    if (!(Test-Path $folder) -or (Get-ChildItem -LiteralPath $folder -Force)) { throw 'Setup used a folder in use' }
    # An empty folder makes way for a new one.
    $was = Folder-Id $folder
    Invoke-Setup $Setup "/ADMINONLY=1 /D=$folder"
    Check-Install $folder 1
    if ((Folder-Id $folder) -eq $was) { throw 'Setup took over the folder that was there' }
    Check-Closed $folder
    $files = @("$folder\nectarlink-desktop.exe", "$folder\uninstall.exe", "$folder\platforms\qwindows.dll")
    foreach ($file in $files) { Set-TestOwner $file $user.SID.Value }
    $agent = Join-Path $folder 'nectarlink-agent.exe'
    Set-Content $agent 'old'
    Upgrade $folder 1
    if ((Get-FileHash $agent).Hash -ne (Get-FileHash "$Staged\nectarlink-agent.exe").Hash) {
        throw 'Agent not replaced'
    }
    foreach ($file in $files) {
        if ((Get-Acl $file).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne 'S-1-5-32-544') {
            throw "Owner not reset on $file"
        }
        Set-TestOwner $file $user.SID.Value
    }
    Uninstall $folder
    [IO.Directory]::Delete($parent)
} finally {
    Remove-LocalUser -SID $user.SID
}
Write-Host "PASS: $case"

$case = 'AdminOnly=0 upgrade under a writable parent'
# On the system drive, where people pick folders; the runner's work drive is a temporary disk.
$parent = "C:\nl-$id\Shared Apps"
New-Item -ItemType Directory -Path $parent | Out-Null
icacls.exe $parent /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
if ($LASTEXITCODE) { throw 'Could not grant Users modify access' }
$folder = Join-Path $parent 'Nectarlink'
if (Test-Path -LiteralPath $folder) { throw "$folder is there before setup runs" }
Write-Host "starting 0.1.6 setup $([DateTime]::UtcNow.ToString('o'))"
Invoke-Setup $OldSetup "/ADMINONLY=0 /D=$folder"
Check-Install $folder 0
# A new folder with something in it is refused, which is no update that failed.
Invoke-Setup $Setup "/ADMINONLY=0 /D=$parent" -refusal 'Setup '
if ($null -ne (Get-ItemProperty $reg).FailedUpdates) { throw 'Counted as a failed update' }
# 0.1.6 leaves the folder inheriting from its parent: setup replaces all of it.
$planted = Join-Path $folder 'extra.dll'
Set-Content $planted 'planted'
Upgrade $folder 0
if (Test-Path -LiteralPath $planted) { throw 'Planted file left in place' }
Check-Closed $folder
Uninstall $folder
Write-Host "PASS: $case"

$case = 'AdminOnly=1 folder that inherits again'
# As on a drive's root: others may change what's made in it, not the folder itself.
$parent2 = "C:\nl2-$id"
New-Item -ItemType Directory -Path $parent2 | Out-Null
Set-TestOwner $parent2 'S-1-5-32-544'
icacls.exe $parent2 /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:RX' '*S-1-5-11:(OI)(CI)(IO)M' | Out-Null
if ($LASTEXITCODE) { throw 'Could not set up the parent folder' }
$adminFolder = Join-Path $parent2 'Nectarlink'
Invoke-Setup $Setup "/ADMINONLY=1 /D=$adminFolder"
Check-Install $adminFolder 1
icacls.exe $adminFolder /inheritance:e | Out-Null
if ($LASTEXITCODE) { throw 'Could not turn on inheritance' }
$was = Folder-Id $adminFolder
$holder = Hold-Folder $adminFolder
try {
    # Still in use: the update goes on in the same folder, and the next one tries again.
    Upgrade $adminFolder 1
    if ((Folder-Id $adminFolder) -ne $was -or (Get-ItemProperty $reg).RenewFolder -ne 1) { throw 'Folder in use not noted' }
    Check-Closed $adminFolder
    # Twice: no task for a folder someone keeps open.
    Invoke-Setup $Setup
    Check-Install $adminFolder 2
    if (Get-ScheduledTask -TaskName 'Nectarlink Update' -ErrorAction SilentlyContinue) { throw 'Update task kept' }
} finally { Stop-Holder $holder }
Upgrade $adminFolder 1
if ((Folder-Id $adminFolder) -eq $was -or $null -ne (Get-ItemProperty $reg).RenewFolder) { throw 'Folder not made anew' }
Check-Closed $adminFolder
Uninstall $adminFolder
Remove-Item -LiteralPath $parent2 -Recurse -Force
Write-Host "PASS: $case"

$case = 'a second setup while another one is at it'
Invoke-Setup $Setup "/ADMINONLY=0 /D=$folder"
Check-Install $folder 0
# As another setup holds it from its start. The second one may change nothing, not even in a folder
# it would otherwise empty: one that's left open, and noted to be made anew.
icacls.exe $folder /inheritance:e | Out-Null
if ($LASTEXITCODE) { throw 'Could not turn on inheritance' }
Set-ItemProperty $reg -Name RenewFolder -Value 1 -Type DWord
$ours = Join-Path $folder 'new'
New-Item -ItemType Directory $ours | Out-Null
Set-Content (Join-Path $ours 'half.dll') 'the first setup is still unpacking'
$before = @(Get-ChildItem -LiteralPath $folder -Recurse -File | ForEach-Object { "$($_.FullName) $($_.Length)" })
$first = [IO.File]::Open("$env:ProgramFiles\nectarlink-setup.busy", 'Create', 'Write', 'None')
try {
    Invoke-Setup $Setup -refusal 'Setup is already running'
} finally {
    $first.Dispose()
    Remove-Item "$env:ProgramFiles\nectarlink-setup.busy" -Force
}
$after = @(Get-ChildItem -LiteralPath $folder -Recurse -File | ForEach-Object { "$($_.FullName) $($_.Length)" })
if (Compare-Object $before $after) { throw 'The second setup changed the folder' }
# With the first one gone it installs, and leaves nothing of the lock.
Upgrade $folder 0
if (Test-Path "$env:ProgramFiles\nectarlink-setup.busy") { throw 'The lock stayed' }
Check-Closed $folder
Uninstall $folder
Write-Host "PASS: $case"

$case = 'AdminOnly=0 install under a writable parent'
Invoke-Setup $Setup "/ADMINONLY=0 /D=$folder"
Check-Install $folder 0
Check-Closed $folder
Uninstall $folder
Write-Host "PASS: $case"

$case = 'Share package registered again by the app'
# The app's own helper (--register-package) registers the package again after
# an update; the folder must come out of it as locked as setup left it.
Invoke-Setup $Setup "/ADMINONLY=0 /D=$folder"
Check-Install $folder 0
Check-Closed $folder
$unlock = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
$devMode = (Get-ItemProperty $unlock -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense
if (!(Test-Path $unlock)) { New-Item $unlock -Force | Out-Null }
Set-ItemProperty $unlock -Name AllowDevelopmentWithoutDevLicense -Value 1 -Type DWord
try {
    $helperLog = Join-Path $Work 'register-package.txt'
    $helper = Start-Process "$folder\nectarlink-desktop.exe" -ArgumentList '--register-package' -Wait -PassThru -RedirectStandardError $helperLog
    if ($helper.ExitCode -ne 0) { throw "--register-package exited $($helper.ExitCode): $(Get-Content $helperLog -Raw)" }
    if (!(Get-AppxPackage -Name 'Nectarlink.Desktop')) { throw 'Package not registered' }
    Check-Closed $folder
} finally {
    if ($null -eq $devMode) { Remove-ItemProperty $unlock -Name AllowDevelopmentWithoutDevLicense -ErrorAction SilentlyContinue }
    else { Set-ItemProperty $unlock -Name AllowDevelopmentWithoutDevLicense -Value $devMode -Type DWord }
}
Uninstall $folder
if (Get-AppxPackage -Name 'Nectarlink.Desktop') { throw 'Package left registered' }
Write-Host "PASS: $case"

function Open-Folder($path) {
    icacls.exe $path /inheritance:e | Out-Null
    if ($LASTEXITCODE -or (Get-Acl -LiteralPath $path).AreAccessRulesProtected) { throw "Could not turn on inheritance for $path" }
}

$case = 'Uninstall from a folder that inherits again'
Invoke-Setup $Setup "/ADMINONLY=0 /D=$folder"
Check-Install $folder 0
Open-Folder $folder
$planted = Join-Path $folder 'extra.dll'
Set-Content $planted 'planted'
# Something still has a file open, as an AI client can with the agent.
$held = Join-Path $folder 'nectarlink-agent.exe'
if (!(Test-Path -LiteralPath $held)) { throw "$held isn't installed" }
$handle = [IO.File]::Open($held, 'Open', 'Read', 'Read')
try {
    Invoke-Setup "$folder\uninstall.exe"
} finally {
    $handle.Dispose()
}
if (Test-Path $reg) { throw 'Installation still registered' }
if (Test-Path 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink') { throw 'Still listed in installed apps' }
if (Test-Path "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\NectarLink.lnk") { throw 'Start menu shortcut left' }
if (Get-NetFirewallRule -DisplayName 'NectarLink phone connections' -ErrorAction SilentlyContinue) { throw 'Firewall rule left' }
# Only what was in use waits for the next restart.
$left = @(Get-ChildItem -LiteralPath $folder -Recurse -File -Force -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
if ($left | Where-Object { $_ -ne $held }) { throw "Left in ${folder}: $($left -join ', ')" }
if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
Write-Host "PASS: $case"

$case = 'Folder not named Nectarlink that inherits again'
$other = Join-Path $parent 'MyTools'
Invoke-Setup $Setup "/ADMINONLY=0 /D=$other"
Check-Install $other 0
Open-Folder $other
$keep = Join-Path $other 'keep.txt'
Set-Content $keep 'keep'
try {
    Invoke-Setup $Setup -refusal 'Setup '
    Invoke-Setup "$other\uninstall.exe" -refusal "Couldn't uninstall NectarLink"
    Check-Install $other 0
    if ((Get-Content $keep) -ne 'keep' -or !(Test-Path "$other\uninstall.exe")) { throw 'Files in the folder changed' }
} finally {
    # Locked again, it uninstalls the usual way, leaving what isn't ours.
    icacls.exe $other /inheritance:r | Out-Null
}
Invoke-Setup "$other\uninstall.exe"
if ((Test-Path $reg) -or (Get-Content $keep) -ne 'keep') { throw "Wrong uninstall from $other" }
Remove-Item -LiteralPath $other -Recurse -Force
Write-Host "PASS: $case"

$case = 'Custom folder with a junction'
Invoke-Setup $Setup "/ADMINONLY=0 /D=$folder"
Check-Install $folder 0
$outside = Join-Path $Work 'Outside'
New-Item -ItemType Directory -Path $outside | Out-Null
Set-Content "$outside\keep.txt" 'keep'
$link = Join-Path $folder 'qml\linked'
New-Item -ItemType Junction -Path $link -Target $outside | Out-Null
# What waits to open the app again reads this log, also when it was a link.
$log = Join-Path $folder 'update.log'
Remove-Item -LiteralPath $log
New-Item -ItemType SymbolicLink -Path $log -Target "$outside\keep.txt" | Out-Null
try {
    Invoke-Setup $Setup -refusal 'Setup '
    if ((Get-Item -LiteralPath $log -Force).LinkType -or
        (Get-Content -LiteralPath $log -Tail 1) -notlike "setup stopped: the folder didn't pass its check (*)") { throw 'The log does not say that setup stopped' }
    # The app looks for text that wasn't there before.
    $said = Get-Content -LiteralPath $log -Raw
    Invoke-Setup $Setup -refusal 'Setup '
    if ((Get-Content -LiteralPath $log -Raw) -eq $said) { throw 'The log says the same when setup stops again' }
    Invoke-Setup "$folder\uninstall.exe" -refusal "Couldn't uninstall NectarLink"
    Check-Install $folder 0
    if ((Get-Content "$outside\keep.txt") -ne 'keep' -or !(Test-Path $link)) { throw 'Junction contents changed' }
} finally {
    [IO.Directory]::Delete($link)
}
Remove-ItemProperty $reg -Name InstallDir
try {
    Invoke-Setup "$folder\uninstall.exe" -refusal "Couldn't uninstall NectarLink"
} finally {
    Set-ItemProperty $reg -Name InstallDir -Value $folder
}
Uninstall $folder
Write-Host "PASS: $case"

$case = 'Custom folder given through Program Files with ..'
# Setup works out the full path first: this is the custom folder, not Program Files.
$dotted = "$env:ProgramFiles\..\$($folder.Substring(3))"
Invoke-Setup $Setup "/ADMINONLY=0 /D=\\?\$dotted" -refusal 'Setup '
if (Test-Path -LiteralPath $folder) { throw "$folder made for a path still holding .." }
Invoke-Setup $Setup "/ADMINONLY=0 /D=$dotted"
Check-Install $folder 0
if (Get-ScheduledTask -TaskName 'Nectarlink Update' -ErrorAction SilentlyContinue) { throw 'Update task added' }
Check-Closed $folder
Invoke-Setup "$folder\uninstall.exe" "_?=\\?\$dotted" -refusal "Couldn't uninstall NectarLink"
Check-Install $folder 0
Uninstall $folder
Write-Host "PASS: $case"

$case = 'Update on a drive without room for it'
$disk = Join-Path $Work 'small.vhdx'
$letter = 'Q', 'R', 'S', 'T' | Where-Object { !(Test-Path "${_}:\") } | Select-Object -First 1
function Invoke-DiskPart([string[]]$commands) {
    $script = Join-Path $Work 'diskpart.txt'
    Set-Content $script $commands
    $said = diskpart.exe /s $script
    if ($LASTEXITCODE) { throw "diskpart: $said" }
}
Invoke-DiskPart "create vdisk file=`"$disk`" maximum=900 type=expandable", "select vdisk file=`"$disk`"", 'attach vdisk',
    'create partition primary', 'format fs=ntfs quick', "assign letter=$letter"
try {
    $folder = "${letter}:\Nectarlink"
    Invoke-Setup $Setup "/ADMINONLY=1 /D=$folder"
    Check-Install $folder 1
    $list = { @(Get-ChildItem -LiteralPath $folder -Recurse -File -Force | Where-Object Name -notin 'update.log', 'update-result.json', 'sparse-package.log' |
        ForEach-Object { "$($_.FullName) $((Get-FileHash -LiteralPath $_.FullName).Hash)" }) }
    $before = & $list
    $fill = "${letter}:\fill"
    fsutil.exe file createnew $fill ([IO.DriveInfo]::new($letter).AvailableFreeSpace - 100MB) | Out-Null
    if ($LASTEXITCODE) { throw 'Could not fill the drive' }
    Invoke-Setup $Setup -refusal 'NectarLink needs '
    if (Compare-Object $before (& $list)) { throw 'The old version changed' }
    if (Test-Path "$folder\new") { throw 'New files left' }
    Remove-Item -LiteralPath $fill
    Upgrade $folder 1
    Uninstall $folder
} finally {
    Invoke-DiskPart "select vdisk file=`"$disk`"", 'detach vdisk'
}
Write-Host "PASS: $case"

function New-ProgramFilesParent($name) {
    $path = Join-Path $env:ProgramFiles "nl-$id $name"
    New-Item -ItemType Directory -Path $path | Out-Null
    Set-TestOwner $path 'S-1-5-32-544'
    $path
}

$case = 'Closed folder below Program Files'
# 0.1.6 leaves the folder inheriting from the one above, which only administrators can change.
$parent = New-ProgramFilesParent 'closed'
$folder = Join-Path $parent 'Nectarlink'
Invoke-Setup $OldSetup "/ADMINONLY=1 /D=$folder"
Check-Install $folder 1
Upgrade $folder 1
Check-Closed $folder
Upgrade $folder 1
Uninstall $folder
# Without the setup window's check, setup looks itself.
Invoke-Setup $Setup "/D=$folder"
Check-Install $folder 1
Check-Closed $folder
Uninstall $folder
[IO.Directory]::Delete($parent)
Write-Host "PASS: $case"

$case = 'Open folder below Program Files'
# As a program can leave its own: everyone may change what's in it.
$parent = New-ProgramFilesParent 'open'
icacls.exe $parent /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
if ($LASTEXITCODE) { throw 'Could not grant Users modify access' }
$folder = Join-Path $parent 'Nectarlink'
Invoke-Setup $OldSetup "/ADMINONLY=0 /D=$folder"
# 0.1.6 took it for admin-only, whatever the setup window found.
Check-Install $folder 1
if (!(Get-ScheduledTask -TaskName 'Nectarlink Update' -ErrorAction SilentlyContinue)) { throw 'Nothing for the update to put right' }
$planted = Join-Path $folder 'extra.dll'
Set-Content $planted 'planted'
$camera = 'HKLM:\SOFTWARE\Classes\CLSID\{8E6C3B74-5D4A-4B9E-9A12-7C8F1E2D3A40}'
New-Item "$camera\InprocServer32" -Force -Value "$folder\nectarlink_vcam.dll" | Out-Null
Upgrade $folder 0
if (Test-Path -LiteralPath $planted) { throw 'Planted file left in place' }
if (Test-Path $camera) { throw 'Camera still loaded from there' }
Check-Closed $folder
Uninstall $folder
Invoke-Setup $Setup "/ADMINONLY=1 /D=$folder" -refusal 'Setup '
foreach ($options in "/ADMINONLY=0 /D=$folder", "/D=$folder") {
    Invoke-Setup $Setup $options
    Check-Install $folder 0
    if (Get-ScheduledTask -TaskName 'Nectarlink Update' -ErrorAction SilentlyContinue) { throw 'Update task added' }
    Check-Closed $folder
    Uninstall $folder
}
[IO.Directory]::Delete($parent)
Write-Host "PASS: $case"
