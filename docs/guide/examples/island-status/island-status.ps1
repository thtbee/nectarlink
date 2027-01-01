# SPDX-License-Identifier: GPL-3.0-or-later
# Shows a program's status in Nectar Island, or takes it away. See README.md.
#   .\island-status.ps1 -Program "My quota" -Text "62% left" -Value 62 -ResetsAt (Get-Date).AddHours(2)
#   .\island-status.ps1 -Program "My quota" -Remove
param(
    [Parameter(Mandatory)][string]$Program,
    [string]$Text,
    [Nullable[double]]$Value,
    [string]$Icon,
    [Nullable[datetime]]$ResetsAt,
    [Nullable[datetime]]$EndsAt,
    # Lines for the opened Island, each as "Label=Value".
    [string[]]$Line = @(),
    # How long it stays without a new one.
    [int]$Seconds = 600,
    [switch]$Remove
)
$ErrorActionPreference = 'Stop'

$folder = if ($env:NECTARLINK_APP_DIR) { $env:NECTARLINK_APP_DIR } else { Join-Path $env:LOCALAPPDATA 'Nectarlink' }
$file = Join-Path $folder 'api-token.json'
if (-not (Test-Path $file)) { throw 'Turn on Local automation API in NectarLink: Settings > Connection.' }
# Read each time: the port and the token can change.
$api = Get-Content $file -Raw | ConvertFrom-Json

$status = @{ program = $Program }
if ($Remove) {
    $status.remove = $true
} else {
    $status.text = $Text
    $status.seconds = $Seconds
    if ($null -ne $Value) { $status.value = $Value }
    if ($Icon) { $status.icon = $Icon }
    if ($ResetsAt) { $status.resetsAt = ([DateTimeOffset]$ResetsAt).ToUnixTimeSeconds() }
    if ($EndsAt) { $status.endsAt = ([DateTimeOffset]$EndsAt).ToUnixTimeSeconds() }
    $status.lines = @($Line | ForEach-Object {
        $label, $says = $_ -split '=', 2
        @{ label = $label; value = "$says" }
    })
}
$body = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $status -Depth 4))
# The first time it waits for your answer in NectarLink's window, up to 45 seconds.
Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:$($api.port)/v1/island" -TimeoutSec 75 `
    -Headers @{ Authorization = "Bearer $($api.token)" } -ContentType 'application/json' -Body $body
