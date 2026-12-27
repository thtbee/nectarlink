# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  The update every user takes: installs the last published release from
  GitHub (checked against its SHA-256 sums), runs it once on a data folder,
  then installs this build over it silently, as the update task does, and
  checks the new version runs on the same data and quits cleanly. For CI
  (needs admin; changes this PC), not for everyday use.
#>
param(
    [string]$Setup,
    # The release to update from; the latest published one when left out.
    [string]$From,
    [switch]$FolderMatrix
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$case = 'Program Files upgrade'
trap {
    Write-Host "FAIL: $case - $_"
    exit 1
}

function Check($what, [bool]$ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}

if (-not $Setup) {
    $Setup = (Get-ChildItem (Join-Path $PSScriptRoot '..\target\package\*-x64-setup.exe') | Select-Object -First 1).FullName
}
if (-not $Setup -or -not (Test-Path $Setup)) { throw "no x64 setup installer to test under target\package" }
if ($Setup -notmatch 'Nectarlink-(.+)-x64-setup\.exe$') { throw "can't read the version from $Setup" }
$newVersion = $Matches[1]

$api = 'https://api.github.com/repos/thtbee/nectarlink/releases'
$headers = @{ 'User-Agent' = 'nectarlink-ci' }
if ($env:GH_TOKEN) { $headers['Authorization'] = "Bearer $env:GH_TOKEN" }
$release = if ($From) { Invoke-RestMethod "$api/tags/$From" -Headers $headers } else { Invoke-RestMethod "$api/latest" -Headers $headers }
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

Write-Host "Installing $oldVersion"
Start-Process $oldSetup -ArgumentList '/S' -Wait
Check "$oldVersion is installed" ((DisplayVersion) -eq $oldVersion)
$settings = Join-Path $data 'desktop-settings.json'
$received = Join-Path $work 'Received'
New-Item -ItemType Directory -Path $data, $received -Force | Out-Null
@{ receivedFolder = $received } | ConvertTo-Json | Set-Content $settings -Encoding utf8NoBOM
RunOnce $oldVersion
Check 'the old app kept the chosen folder' ((Get-Content $settings -Raw | ConvertFrom-Json).receivedFolder -eq $received)
$identity = Join-Path $data 'identity.key'
Check "$oldVersion made its data" (Test-Path $identity)
$identityHash = (Get-FileHash $identity -Algorithm SHA256).Hash

Write-Host "Updating to $newVersion while a file is in use"
$heldLog = Join-Path $work 'held.progress'
# Setup only adds to a file that starts like this, as its window makes it.
Set-Content $heldLog 'nectarlink progress'
$oldAppVersion = (Get-Item $exe).VersionInfo.ProductVersion
$oldAppHash = (Get-FileHash $exe).Hash
# Every file but the log setup writes to, with its hash.
function InstalledFiles {
    @(Get-ChildItem -LiteralPath $dir -Recurse -File -Force | Where-Object Name -notin 'update.log', 'sparse-package.log' |
        ForEach-Object { "$($_.FullName.Substring($dir.Length + 1)) $((Get-FileHash -LiteralPath $_.FullName).Hash)" } | Sort-Object)
}
function UpdateLeftovers {
    @(Get-ChildItem -LiteralPath $dir -Force | Where-Object { $_.Name -in 'new', 'update.busy', 'finish-update.cmd' -or $_.Name -like '*.old' } |
        ForEach-Object Name) + @(Get-ScheduledTask -TaskName 'Nectarlink Finish Update' -ErrorAction SilentlyContinue | ForEach-Object TaskName) +
        @(if ((Get-ItemProperty 'HKLM:\Software\Nectarlink').PSObject.Properties['Updating']) { 'Updating' })
}
$before = InstalledFiles
$held = [IO.File]::Open((Join-Path $dir 'Qt6Core.dll'), 'Open', 'Read', 'Read')
try { $update = Start-Process $Setup -ArgumentList "/S /PROGRESS=$heldLog" -Wait -PassThru } finally { $held.Dispose() }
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
Check 'the log says why' ((Get-Content (Join-Path $dir 'update.log') -Tail 1) -eq 'setup stopped: some files were in use')

Write-Host "Updating to $newVersion"
$update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check 'setup finished' ($update.ExitCode -eq 0)
Check "$newVersion replaced it" ((DisplayVersion) -eq $newVersion -and (Get-FileHash $exe).Hash -ne $oldAppHash)
$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
$task = try { $scheduler.GetFolder('\').GetTask('Nectarlink Update') } catch { $null }
Check "the update task is there after the update" ($null -ne $task -and $task.Definition.Actions.Item(1).Path.Trim('"') -eq $exe)
Check 'the log says it finished' ((Get-Content (Join-Path $dir 'update.log') -Tail 1) -eq 'setup finished')
# The camera service may keep a DLL set aside until the next restart.
$left = @(UpdateLeftovers | Where-Object { $_ -notlike '*.dll.*.old' })
Check "nothing of the update is left$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)

# Cut off by a shutdown while the files were swapped: some are in place, one
# has gone and its new one isn't there yet, one hasn't been touched.
function CutOff {
    $new = Join-Path $dir 'new'
    New-Item -ItemType Directory $new | Out-Null
    foreach ($name in 'platforms', 'nectarlink-desktop.exe') {
        Copy-Item -Recurse (Join-Path $dir $name) $new
        Rename-Item (Join-Path $dir $name) "$name.7.old"
    }
    Copy-Item (Join-Path $dir 'Qt6Core.dll') $new
    Set-Content (Join-Path $dir 'Qt6Core.dll') 'old'
    Set-ItemProperty 'HKLM:\Software\Nectarlink' -Name Updating -Value 1 -Type DWord
}
function CheckWhole($what) {
    $after = @(InstalledFiles | Where-Object { $_ -notlike '*.dll.*.old *' })
    $changed = @(Compare-Object $whole $after | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
    Check "$what$(if ($changed) { ": $($changed -join ', ')" })" ($changed.Count -eq 0)
    $left = @(UpdateLeftovers | Where-Object { $_ -notlike '*.dll.*.old' })
    Check "it leaves nothing behind$(if ($left) { " ($($left -join ', '))" })" ($left.Count -eq 0)
}
$whole = @(InstalledFiles | Where-Object { $_ -notlike '*.dll.*.old *' })
CutOff
# As the task runs it.
$finish = Join-Path $dir 'finish-update.cmd'
Copy-Item (Join-Path $PSScriptRoot '..\desktop\installer\finish-update.cmd') $finish
$busy = [IO.File]::Open((Join-Path $dir 'update.busy'), 'Create', 'Write', 'Read')
try { Start-Process cmd.exe -ArgumentList "/d /s /c `"`"$finish`" 7 $newVersion`"" -Wait -WindowStyle Hidden } finally { $busy.Dispose() }
Check 'it leaves an update that still runs alone' (Test-Path (Join-Path $dir 'new\platforms'))
Start-Process cmd.exe -ArgumentList "/d /s /c `"`"$finish`" 7 $newVersion`"" -Wait -WindowStyle Hidden
CheckWhole 'an update that was cut off is finished at the next start'
CutOff
$update = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
Check 'setup runs again after that' ($update.ExitCode -eq 0)
CheckWhole 'setup finishes it too'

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
Write-Host "PASS: $case"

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
Write-Host "PASS: $case"
if ($FolderMatrix) {
    $case = 'Custom folders'
    & "$PSScriptRoot\smoke-custom-folders.ps1" -Setup $Setup -OldSetup $oldSetup -Staged $staged -Work $work
}
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
Write-Host "Upgrade from $oldVersion passed."
exit 0
