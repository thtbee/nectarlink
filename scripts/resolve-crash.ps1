# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
<#
.SYNOPSIS
  Turns the places in a Windows crash report (module+0xoffset) into
  function names and source lines, with the build's debug symbols.

.DESCRIPTION
  A native crash in a problem report reads like

    - fb12b5e6490e native at nectarlink-desktop.exe+0xa1b2c: exception c0000005 (read null+0x18) (...)
      - thread: main
      - frames: nectarlink-desktop.exe+0xa1b2c, nectarlink-desktop.exe+0x44f0, Qt6Core.dll+0x2b1c0

  Paste any of that as -Frames. Every module+0xoffset in it whose module has
  a .pdb in the symbols is looked up: the function, how far into it, and the
  file and line. Qt's and Windows' own modules have no symbols here and are
  listed as they are. Past the first, each frame is where a call returns to,
  so its line can be the one just after the call.

  The symbols are the build's *-windows-x64-symbols.zip (or -arm64). Nightly
  and release runs keep them in their "windows" artifact for 90 days; -Run
  downloads that with gh. The report's version says which build: a Nightly's
  run is the one that published it (gh run list -w nightly.yml).

  It uses Windows' own dbghelp.dll, which reads a .pdb without the .exe.

.EXAMPLE
  ./scripts/resolve-crash.ps1 -Run 47468003369 -Frames "nectarlink-desktop.exe+0xa1b2c, nectarlink-desktop.exe+0x44f0"

.EXAMPLE
  ./scripts/resolve-crash.ps1 -Symbols Nectarlink-0.1.7-nightly.2-windows-x64-symbols.zip -Frames (Get-Clipboard -Raw)
#>
param(
    # Text with module+0xoffset places in it: a report's crash lines, or just the places.
    [Parameter(Mandatory = $true)][string]$Frames,
    # A folder of .pdb files, or a *-symbols.zip.
    [string]$Symbols,
    # A GitHub Actions run of offhive/nectarlink whose artifact has the symbols.
    [string]$Run,
    # The Windows on Arm build's symbols (the windows-arm64 artifact).
    [switch]$Arm64
)
$ErrorActionPreference = "Stop"

if (-not $Symbols -and -not $Run) { throw "Give -Symbols (a folder or a symbols zip) or -Run (a run's ID)." }

$cache = Join-Path ([System.IO.Path]::GetTempPath()) "nectarlink-symbols"
if ($Run) {
    $artifact = if ($Arm64) { "windows-arm64" } else { "windows" }
    $Symbols = Join-Path $cache "$Run-$artifact"
    if (-not (Get-ChildItem $Symbols -Filter *-symbols.zip -Recurse -ErrorAction SilentlyContinue)) {
        Write-Host "Downloading the $artifact artifact of run $Run..."
        gh run download $Run -R offhive/nectarlink -n $artifact -D $Symbols
        if ($LASTEXITCODE -ne 0) { throw "gh couldn't download it (the artifact may have expired after 90 days)." }
    }
    $zip = Get-ChildItem $Symbols -Filter *-symbols.zip -Recurse | Select-Object -First 1
    if (-not $zip) { throw "Run $Run's $artifact artifact has no symbols zip." }
    $Symbols = $zip.FullName
}
if ((Test-Path $Symbols -PathType Leaf) -and $Symbols -like "*.zip") {
    $folder = Join-Path $cache ([System.IO.Path]::GetFileNameWithoutExtension($Symbols))
    if (-not (Get-ChildItem $folder -Filter *.pdb -ErrorAction SilentlyContinue)) {
        Expand-Archive -Path $Symbols -DestinationPath $folder -Force
    }
    $Symbols = $folder
}
if (-not (Test-Path $Symbols -PathType Container)) { throw "No symbols at $Symbols." }

# The .pdb for each module: Cargo names it after the binary, with _ for -.
$pdbs = @{}
Get-ChildItem $Symbols -Filter *.pdb -Recurse | ForEach-Object {
    $pdbs[$_.BaseName.ToLowerInvariant().Replace("-", "_")] = $_.FullName
}

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class NectarlinkDbgHelp {
    [DllImport("dbghelp.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern bool SymInitializeW(IntPtr process, string searchPath, bool invadeProcess);
    [DllImport("dbghelp.dll", SetLastError = true)]
    public static extern uint SymSetOptions(uint options);
    [DllImport("dbghelp.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern ulong SymLoadModuleExW(IntPtr process, IntPtr file, string imageName, string moduleName,
        ulong baseOfDll, uint dllSize, IntPtr data, uint flags);
    [DllImport("dbghelp.dll", SetLastError = true)]
    public static extern bool SymFromAddrW(IntPtr process, ulong address, out ulong displacement, IntPtr symbol);
    [DllImport("dbghelp.dll", SetLastError = true)]
    public static extern bool SymGetLineFromAddrW64(IntPtr process, ulong address, out uint displacement, ref LineW64 line);
    [DllImport("dbghelp.dll")]
    public static extern bool SymCleanup(IntPtr process);

    [StructLayout(LayoutKind.Sequential)]
    public struct LineW64 {
        public uint SizeOfStruct;
        public IntPtr Key;
        public uint LineNumber;
        public IntPtr FileName;
        public ulong Address;
    }

    // SYMBOL_INFOW: the fixed part is 88 bytes, then the name.
    const int SymbolInfoSize = 88;
    const int MaxName = 1024;

    public static string Function(IntPtr process, ulong address) {
        IntPtr buffer = Marshal.AllocHGlobal(SymbolInfoSize + MaxName * 2);
        try {
            for (int i = 0; i < SymbolInfoSize; i += 4) Marshal.WriteInt32(buffer, i, 0);
            Marshal.WriteInt32(buffer, 0, SymbolInfoSize);
            Marshal.WriteInt32(buffer, 80, MaxName);
            ulong displacement;
            if (!SymFromAddrW(process, address, out displacement, buffer)) return null;
            int length = Math.Min(Marshal.ReadInt32(buffer, 76), MaxName - 1);
            return Marshal.PtrToStringUni(IntPtr.Add(buffer, 84), length) + "+0x" + displacement.ToString("x");
        } finally {
            Marshal.FreeHGlobal(buffer);
        }
    }

    public static string Line(IntPtr process, ulong address) {
        LineW64 line = new LineW64();
        line.SizeOfStruct = (uint)Marshal.SizeOf(typeof(LineW64));
        uint displacement;
        if (!SymGetLineFromAddrW64(process, address, out displacement, ref line)) return null;
        return Marshal.PtrToStringUni(line.FileName) + ":" + line.LineNumber;
    }
}
"@

# Any value names a session that isn't a real process.
$session = [IntPtr]0x4E4C
# Undecorated names, with lines.
[void][NectarlinkDbgHelp]::SymSetOptions(0x2 -bor 0x10 -bor 0x200)
if (-not [NectarlinkDbgHelp]::SymInitializeW($session, $Symbols, $false)) { throw "dbghelp didn't start." }
try {
    # Each module's .pdb, loaded at a base of its own; an offset is from there.
    $bases = @{}
    $next = [uint64]0x10000000
    $places = [regex]::Matches($Frames, '([A-Za-z0-9._-]+)\+0x([0-9a-fA-F]+)')
    if ($places.Count -eq 0) { throw "No module+0xoffset in -Frames." }
    foreach ($place in $places) {
        $module = $place.Groups[1].Value
        $offset = [Convert]::ToUInt64($place.Groups[2].Value, 16)
        $key = [System.IO.Path]::GetFileNameWithoutExtension($module).ToLowerInvariant().Replace("-", "_")
        if (-not $pdbs.ContainsKey($key)) {
            Write-Output ("{0,-40} (no symbols here)" -f $place.Value)
            continue
        }
        if (-not $bases.ContainsKey($key)) {
            $base = [NectarlinkDbgHelp]::SymLoadModuleExW($session, [IntPtr]::Zero, $pdbs[$key], $key, $next, 0x7FFFFFFF, [IntPtr]::Zero, 0)
            if ($base -eq 0) { throw "dbghelp couldn't load $($pdbs[$key])." }
            $bases[$key] = $base
            $next += 0x80000000
        }
        $address = $bases[$key] + $offset
        $function = [NectarlinkDbgHelp]::Function($session, $address)
        $line = [NectarlinkDbgHelp]::Line($session, $address)
        if (-not $function) { $function = "(no function there)" }
        if ($line) { $function = "$function  $line" }
        Write-Output ("{0,-40} {1}" -f $place.Value, $function)
    }
} finally {
    [void][NectarlinkDbgHelp]::SymCleanup($session)
}
