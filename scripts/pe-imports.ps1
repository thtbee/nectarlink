# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Reads the DLLs Windows programs and libraries import, and checks a staged
  app folder has every one it needs. Dot-sourced by scripts\package.ps1.

.DESCRIPTION
  Get-PeImport <file>: the DLL names a PE file imports, from its import and
  delay-import tables (lower case), or $null when the file isn't a PE file.

  Test-StagedImport <folder> [<folders it ships from>]: throws, naming each
  one, when a staged .exe or .dll imports a DLL that isn't in the folder
  (beside the app or beside the importer) but is one the package ships from
  those folders (Qt's, the app's own), or the Microsoft C++ runtime, which a
  build PC has in System32 and a user's PC may not. Without the folders, any
  DLL that isn't staged or in this PC's System32 counts as missing.

  Run on its own to check a staged folder:
    .\scripts\pe-imports.ps1 -CheckFolder target\package\Nectarlink
#>
param(
    [string]$CheckFolder
)

# Redistributable runtimes Windows doesn't come with, whatever System32 on
# this PC holds.
$script:RedistributablePattern = '^(vcruntime|msvcp|concrt|vccorlib|vcomp|vcamp|mfc|ucrtbased)'

function Get-PeImport([string]$Path) {
    $bytes = [IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt 0x40 -or [BitConverter]::ToUInt16($bytes, 0) -ne 0x5A4D) { return $null }
    $pe = [BitConverter]::ToInt32($bytes, 0x3C)
    if ($pe -lt 0 -or $pe + 24 -gt $bytes.Length -or [BitConverter]::ToUInt32($bytes, $pe) -ne 0x00004550) { return $null }
    $sectionCount = [BitConverter]::ToUInt16($bytes, $pe + 6)
    $optionalSize = [BitConverter]::ToUInt16($bytes, $pe + 20)
    $optional = $pe + 24
    $is64 = [BitConverter]::ToUInt16($bytes, $optional) -eq 0x20B
    $imageBase = if ($is64) { [BitConverter]::ToUInt64($bytes, $optional + 24) } else { [uint64][BitConverter]::ToUInt32($bytes, $optional + 28) }
    $directories = $optional + $(if ($is64) { 112 } else { 96 })
    $directoryCount = [BitConverter]::ToUInt32($bytes, $directories - 4)
    $sectionTable = $optional + $optionalSize

    # A relative virtual address as a position in the file.
    $sections = for ($i = 0; $i -lt $sectionCount; $i++) {
        $s = $sectionTable + 40 * $i
        [pscustomobject]@{
            Address = [BitConverter]::ToUInt32($bytes, $s + 12)
            Size    = [Math]::Max([BitConverter]::ToUInt32($bytes, $s + 8), [BitConverter]::ToUInt32($bytes, $s + 16))
            Raw     = [BitConverter]::ToUInt32($bytes, $s + 20)
        }
    }
    function Get-Offset([uint64]$Rva) {
        foreach ($s in $sections) {
            if ($Rva -ge $s.Address -and $Rva -lt $s.Address + $s.Size) { return [int64]($Rva - $s.Address + $s.Raw) }
        }
        return -1
    }
    function Get-Name([uint64]$Rva) {
        $at = Get-Offset $Rva
        if ($at -lt 0) { return $null }
        $end = $at
        while ($end -lt $bytes.Length -and $bytes[$end] -ne 0) { $end++ }
        return [Text.Encoding]::ASCII.GetString($bytes, $at, $end - $at).ToLowerInvariant()
    }

    $names = New-Object System.Collections.Generic.List[string]
    # Directory 1: imports, 20-byte descriptors, the DLL name's address at 12.
    if ($directoryCount -gt 1) {
        $at = Get-Offset ([BitConverter]::ToUInt32($bytes, $directories + 8))
        while ($at -ge 0 -and $at + 20 -le $bytes.Length) {
            $nameRva = [BitConverter]::ToUInt32($bytes, $at + 12)
            if ($nameRva -eq 0) { break }
            $name = Get-Name $nameRva
            if ($name) { $names.Add($name) }
            $at += 20
        }
    }
    # Directory 13: delay imports, 32-byte descriptors, the name's address at
    # 4 (a virtual address rather than a relative one in the oldest format).
    if ($directoryCount -gt 13) {
        $at = Get-Offset ([BitConverter]::ToUInt32($bytes, $directories + 13 * 8))
        while ($at -ge 0 -and $at + 32 -le $bytes.Length) {
            $attributes = [BitConverter]::ToUInt32($bytes, $at)
            $nameRva = [uint64][BitConverter]::ToUInt32($bytes, $at + 4)
            if ($nameRva -eq 0) { break }
            if (($attributes -band 1) -eq 0) { $nameRva -= $imageBase }
            $name = Get-Name $nameRva
            if ($name) { $names.Add($name) }
            $at += 32
        }
    }
    # The comma keeps an empty list a list, rather than nothing.
    return , [string[]]@($names | Select-Object -Unique)
}

# The staged PE files (.exe and .dll), each with what it imports.
function Get-StagedImport([string]$Folder) {
    Get-ChildItem $Folder -Recurse -File -Include *.exe, *.dll | ForEach-Object {
        $imports = Get-PeImport $_.FullName
        if ($null -ne $imports) { [pscustomobject]@{ File = $_.FullName; Imports = @($imports) } }
    }
}

function Test-StagedImport([string]$Folder, [string[]]$ShippedFrom = @()) {
    $root = (Resolve-Path $Folder).Path
    $system32 = Join-Path $env:SystemRoot 'System32'
    # The DLLs the package could ship: what's in the folders it copies from.
    $shippable = @{}
    foreach ($dir in $ShippedFrom) {
        if ($dir -and (Test-Path $dir)) {
            Get-ChildItem $dir -Filter '*.dll' -File | ForEach-Object { $shippable[$_.Name.ToLowerInvariant()] = $true }
        }
    }
    $missing = New-Object System.Collections.Generic.List[string]
    $checked = 0
    foreach ($pe in Get-StagedImport $root) {
        $checked++
        $here = Split-Path -Parent $pe.File
        $name = $pe.File.Substring($root.Length + 1)
        foreach ($dll in $pe.Imports) {
            if (Test-Path -LiteralPath (Join-Path $root $dll)) { continue }
            if (Test-Path -LiteralPath (Join-Path $here $dll)) { continue }
            # API sets: names Windows itself maps to its own libraries.
            if ($dll -match '^(api|ext)-ms-') { continue }
            if ($dll -match $script:RedistributablePattern -or $shippable.ContainsKey($dll)) {
                $missing.Add("$name imports $dll")
            } elseif (-not (Test-Path -LiteralPath (Join-Path $system32 $dll))) {
                # Part of Windows, but not of this one (a server's lacks Media
                # Foundation, which the app loads only when it's there).
                if ($ShippedFrom.Count -gt 0) {
                    Write-Host "$name imports $dll, which this Windows lacks; it isn't one the package ships"
                } else {
                    $missing.Add("$name imports $dll")
                }
            }
        }
    }
    if ($checked -eq 0) { throw "no programs or libraries in $root" }
    if ($missing.Count -gt 0) {
        throw "the staged app is missing DLLs it imports:`n  $($missing -join "`n  ")"
    }
    Write-Host "Every DLL the $checked staged programs and libraries import from the package is there"
}

if ($CheckFolder) {
    $ErrorActionPreference = 'Stop'
    Test-StagedImport $CheckFolder
}
