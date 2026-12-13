# SPDX-License-Identifier: GPL-3.0-or-later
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
    $process = Start-Process $program -ArgumentList "/S /PROGRESS=$log $options".TrimEnd() -Wait -PassThru
    # uninstall.exe hands off to a temporary copy. Its progress is authoritative.
    $deadline = (Get-Date).AddSeconds(60)
    do {
        $lines = @(Get-Content $log -ErrorAction SilentlyContinue)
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
    Invoke-Setup $Setup "/ADMINONLY=1 /D=$folder"
    Check-Install $folder 1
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
# 0.1.6 leaves the folder inheriting from its parent: setup replaces all of it.
$planted = Join-Path $folder 'extra.dll'
Set-Content $planted 'planted'
Upgrade $folder 0
if (Test-Path -LiteralPath $planted) { throw 'Planted file left in place' }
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
try {
    Invoke-Setup $Setup -refusal 'Setup '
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
