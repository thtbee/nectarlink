# SPDX-License-Identifier: GPL-3.0-or-later
param([switch]$Existing)
$ErrorActionPreference = 'Stop'
$trusted = @(
    'S-1-5-18', 'S-1-5-32-544',
    'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464'
)

# Match install_dir.rs: check parents from the drive down, before opening
# anything beneath them. Parents may allow creation but not replacement.
function Check-Entry([IO.FileSystemInfo]$folder, [bool]$inside) {
    $attributes = [IO.File]::GetAttributes($folder.FullName)
    if ($attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked folder' }
    $acl = $folder.GetAccessControl()
    $sid = [Security.Principal.SecurityIdentifier]
    if ($acl.GetOwner($sid).Value -notin $trusted) { throw 'Unexpected folder owner' }
    $descriptor = [Security.AccessControl.RawSecurityDescriptor]::new($acl.GetSecurityDescriptorBinaryForm(), 0)
    if ($null -eq $descriptor.DiscretionaryAcl) { throw 'Missing folder permissions' }
    $mask = 0x100d0040
    if ($inside) { $mask = $mask -bor 0x40000116 }
    foreach ($ace in $descriptor.DiscretionaryAcl) {
        if (($ace.AceFlags -band 8) -or $ace.AceType -eq 'AccessDenied') { continue }
        if ($ace.AceType -ne 'AccessAllowed' -or
            ($ace.SecurityIdentifier.Value -notin $trusted -and ($ace.AccessMask -band $mask))) {
            throw 'Unexpected folder permissions'
        }
    }
}

function Check-Tree([IO.DirectoryInfo]$folder) {
    Check-Entry $folder $true
    foreach ($entry in $folder.EnumerateFileSystemInfos()) {
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked entry' }
        if ($entry -is [IO.DirectoryInfo]) { Check-Tree $entry }
        else { Check-Entry $entry $true }
    }
}

$target = [IO.DirectoryInfo]::new($env:NECTARLINK_INSTDIR)
if (!$target.Parent -or $target.FullName -notmatch '^[A-Za-z]:\\') { throw 'Expected a local folder' }
$parents = [Collections.Generic.Stack[IO.DirectoryInfo]]::new()
for ($dir = $target.Parent; $dir; $dir = $dir.Parent) { $parents.Push($dir) }
foreach ($dir in $parents) {
    try { Check-Entry $dir $false }
    catch [IO.DirectoryNotFoundException], [IO.FileNotFoundException] {
        if ($Existing) { throw }
        exit 0
    }
}
if ($Existing) {
    Check-Tree $target
} else {
    try { Check-Entry $target $false }
    catch [IO.DirectoryNotFoundException], [IO.FileNotFoundException] { exit 0 }
}
