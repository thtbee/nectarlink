# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  An update as it reaches a PC nobody touches: installs this build, opens it out of
  sight with automatic updates on, and waits. The app has to find the newest published
  version in the real signed feed, download it before the quiet moment, install it
  through the update task, and open again as that version.
  For CI (needs admin; changes this PC and uses the real data folder), never for a PC
  somebody uses.

.DESCRIPTION
  It needs no test feed and no test key: a build from main carries the last release's
  version, so on the Nightly channel there's something newer. Where there isn't, right
  after a release, it says so and ends.

  With -WithoutOurs, downloads.nectarlink.org, which the app asks first, leads nowhere on
  this PC, and everything has to come from GitHub.

  With -WithoutGitHub, github.com and its feeds lead nowhere on this PC, and
  downloads.nectarlink.org is a server here that has the same signed feeds and file. It
  has a certificate this PC is told to trust; the app and the task are the real ones.
#>
param(
    [string]$Setup,
    [switch]$WithoutOurs,
    [switch]$WithoutGitHub
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if (-not $env:CI) { throw 'this installs NectarLink and changes the hosts file: only for CI' }

$dir = Join-Path $env:ProgramFiles 'Nectarlink'
$exe = Join-Path $dir 'nectarlink-desktop.exe'
$updateLog = Join-Path $dir 'update.log'
$data = Join-Path $env:LOCALAPPDATA 'Nectarlink'
$appLog = Join-Path $data 'logs\nectarlink.log'
$staged = Join-Path $env:ProgramData 'Nectarlink\updates'
$uninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Nectarlink'
$hosts = Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
$ours = 'downloads.nectarlink.org'

function Check($what, [bool]$ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}
# Looks until it's so. A look that fails counts as no: files and processes come and go meanwhile.
function WaitFor($what, [int]$minutes, [scriptblock]$done) {
    $took = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $ok = try { [bool](& $done) } catch { $false }
        if ($ok) { break }
        if ($took.Elapsed.TotalMinutes -gt $minutes) { throw "FAILED: $what (not within $minutes minutes)" }
        Start-Sleep 2
    }
    Write-Host "ok: $what (after $([int]$took.Elapsed.TotalSeconds) s)"
}
function DisplayVersion { (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion }
function RunningApp { Get-Process -Name 'nectarlink-desktop' -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Select-Object -First 1 }
# The app writes it all the time, and starts a new one now and then.
function AppLog {
    foreach ($file in ($appLog -replace '\.log$', '.1.log'), $appLog) {
        if (-not (Test-Path $file)) { continue }
        $stream = [IO.File]::Open($file, 'Open', 'Read', 'ReadWrite, Delete')
        try { [IO.StreamReader]::new($stream).ReadToEnd() -split "`n" } finally { $stream.Dispose() }
    }
}
function LineOf([string]$text) {
    $lines = @(AppLog)
    for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i].Contains($text)) { return $i } }
    -1
}
# As the apps order them: a nightly comes before its release.
function SortKey([string]$version) {
    if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-nightly\.(\d+))?$') { throw "'$version' isn't a published version" }
    '{0:d6}{1:d6}{2:d6}{3:d6}' -f [int]$Matches[1], [int]$Matches[2], [int]$Matches[3], $(if ($Matches[4]) { [int]$Matches[4] } else { 999999 })
}

if (-not $Setup) {
    $Setup = (Get-ChildItem (Join-Path $PSScriptRoot '..\target\package\*-x64-setup.exe') | Select-Object -First 1).FullName
}
if (-not $Setup -or -not (Test-Path $Setup)) { throw 'no x64 setup installer to test under target\package' }
if ($Setup -notmatch 'Nectarlink-(.+)-x64-setup\.exe$') { throw "can't read the version from $Setup" }
$built = $Matches[1]
if (Test-Path $data) { throw "$data is there already: this check needs a clean PC" }

$work = Join-Path $env:RUNNER_TEMP 'nectarlink-update-arrives'
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
$served = Join-Path $work 'served'
New-Item -ItemType Directory -Force (Join-Path $served 'channels') | Out-Null

# What the app has to find: the newer of what the two channels' feeds name.
$feeds = foreach ($channel in 'stable', 'nightly') {
    $file = Join-Path $served "channels\$channel.sig.json"
    curl.exe -fsSL --retry 5 --retry-all-errors -o $file "https://raw.githubusercontent.com/offhive/nectarlink/channels/$channel.sig.json"
    if ($LASTEXITCODE) { throw "can't read the $channel feed" }
    (Get-Content $file -Raw | ConvertFrom-Json).feed | ConvertFrom-Json
}
$feed = $feeds | Sort-Object { SortKey $_.version } | Select-Object -Last 1
$to = $feed.version
if ((SortKey $to) -le (SortKey $built)) {
    Write-Host "::warning::nothing newer than $built is published ($to), so there's no update to wait for."
    exit 0
}
$name = "Nectarlink-$to-x64-setup.exe"
$file = $feed.files | Where-Object name -eq $name
Check "the feed has $name" ($null -ne $file)

$server = $null
$certificate = $null
$hostsBefore = [IO.File]::ReadAllText($hosts)
try {
    if ($WithoutGitHub) {
        $folder = New-Item -ItemType Directory (Join-Path $served "v$to")
        $copy = Join-Path $folder $name
        curl.exe -fsSL --retry 5 --retry-all-errors -o $copy $file.url
        if ($LASTEXITCODE) { throw "can't get $name" }
        Check 'the server here has the published file' ((Get-FileHash $copy -Algorithm SHA256).Hash -eq $file.sha256)

        $certificate = New-SelfSignedCertificate -DnsName $ours -CertStoreLocation Cert:\LocalMachine\My -KeyExportPolicy Exportable
        $key = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($certificate)
        $pem = Join-Path $work 'server.pem'
        Set-Content $pem ($certificate.ExportCertificatePem() + "`n" + $key.ExportPkcs8PrivateKeyPem())
        $root = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
        $root.Open('ReadWrite')
        $root.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($certificate.RawData))
        $root.Close()

        $script = Join-Path $work 'server.py'
        Set-Content $script @'
import functools, http.server, ssl, sys

handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=sys.argv[1])
server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(sys.argv[2])
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
'@
        $serverLog = Join-Path $work 'server.log'
        $server = Start-Process python -ArgumentList '-u', $script, $served, $pem -PassThru -NoNewWindow -RedirectStandardError $serverLog -RedirectStandardOutput "$serverLog.out"
        # Nothing listens on the other address: GitHub can't be reached.
        [IO.File]::WriteAllText($hosts, $hostsBefore + "`r`n127.0.0.1 $ours`r`n" +
            (('github.com', 'raw.githubusercontent.com', 'api.github.com' | ForEach-Object { "127.0.0.2 $_`r`n" }) -join ''))
        ipconfig.exe /flushdns | Out-Null
        # Windows' own stack, which the app uses, takes the certificate.
        WaitFor 'our own address answers here' 1 { (Invoke-WebRequest "https://$ours/channels/nightly.sig.json" -TimeoutSec 5).StatusCode -eq 200 }
        $reached = try { Invoke-WebRequest 'https://raw.githubusercontent.com/' -TimeoutSec 5 | Out-Null; $true } catch { $false }
        Check "GitHub can't be reached" (-not $reached)
    }
    if ($WithoutOurs) {
        [IO.File]::WriteAllText($hosts, $hostsBefore + "`r`n127.0.0.2 $ours`r`n")
        ipconfig.exe /flushdns | Out-Null
        $reached = try { Invoke-WebRequest "https://$ours/channels/nightly.sig.json" -TimeoutSec 5 | Out-Null; $true } catch { $false }
        Check "our own address can't be reached" (-not $reached)
    }

    Write-Host "Installing this build ($built), which has to become $to"
    $run = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
    Check "$built is installed" ($run.ExitCode -eq 0 -and (DisplayVersion) -eq $built)
    New-Item -ItemType Directory $data | Out-Null
    @{ updateChannel = 'nightly'; walkthroughCompleted = $true } | ConvertTo-Json |
        Set-Content (Join-Path $data 'desktop-settings.json') -Encoding utf8NoBOM
    $app = Start-Process $exe -ArgumentList '--minimized' -PassThru
    $identity = Join-Path $data 'identity.key'
    WaitFor 'it runs' 1 { Test-Path $identity }
    $identityHash = (Get-FileHash $identity -Algorithm SHA256).Hash

    # From here on nobody does anything.
    WaitFor "it downloads $to by itself" 12 {
        (Get-FileHash (Join-Path $staged $name) -Algorithm SHA256).Hash -eq $file.sha256
    }
    WaitFor "it installs $to by itself" 20 { (DisplayVersion) -eq $to }
    # The first is from this build's own setup. An updater may add a line after the second.
    WaitFor 'setup finished' 5 { @(Get-Content $updateLog | Where-Object { $_ -eq 'setup finished' }).Count -ge 2 }
    $downloaded, $installing = (LineOf 'the update is downloaded and waits'), (LineOf 'installing the update at a quiet moment')
    Check "it was downloaded before the quiet moment (lines $downloaded and $installing of the log)" ($downloaded -ge 0 -and $installing -gt $downloaded)
    WaitFor "$to is opened again" 5 { (Get-Item (RunningApp).Path).VersionInfo.ProductVersion -eq $to -and (RunningApp).Id -ne $app.Id }
    Start-Sleep 10
    Check 'and keeps running' ($null -ne (RunningApp))
    Check "it kept this PC's identity" ((Get-FileHash $identity -Algorithm SHA256).Hash -eq $identityHash)
    if ($WithoutGitHub) {
        $asked = Get-Content $serverLog -Raw
        Check 'the feed and the file came from our own address' ($asked.Contains('GET /channels/nightly.sig.json') -and $asked.Contains("GET /v$to/$name"))
    }
    if ($WithoutOurs) { Check 'the app says it asked GitHub for the file' ((LineOf "nectarlink.org didn't give the file; asking GitHub") -ge 0) }
    Write-Host "The update to $to arrived by itself$(if ($WithoutGitHub) { ', without GitHub' })."
} catch {
    Write-Host "FAIL: $_"
    Write-Host '--- the app''s log'
    try { AppLog | Select-Object -Last 150 | ForEach-Object { Write-Host "  $_" } } catch { Write-Host "  $_" }
    foreach ($log in $updateLog, $(if ($WithoutGitHub) { $serverLog })) {
        if ($log -and (Test-Path $log)) {
            Write-Host "--- $log"
            Get-Content $log -Tail 60 | ForEach-Object { Write-Host "  $_" }
        }
    }
    Get-ChildItem $staged -ErrorAction SilentlyContinue | Format-Table Length, LastWriteTime, Name | Out-Host
    Get-ScheduledTask -TaskName 'Nectarlink*' -ErrorAction SilentlyContinue | Get-ScheduledTaskInfo | Format-List TaskName, LastRunTime, LastTaskResult | Out-Host
    exit 1
} finally {
    [IO.File]::WriteAllText($hosts, $hostsBefore)
    ipconfig.exe /flushdns | Out-Null
    if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
    if ($certificate) {
        Remove-Item "Cert:\LocalMachine\Root\$($certificate.Thumbprint)", "Cert:\LocalMachine\My\$($certificate.Thumbprint)" -Force -ErrorAction SilentlyContinue
    }
}
exit 0
