# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# The rules are those of desktop/update/src/win/permissions.rs.
# -Links: only whether anything in the folder is a link.
param([ValidateSet('0', '1')][string]$AdminOnly = '1', [switch]$Existing, [switch]$Links)
# Only Windows' own modules.
$env:PSModulePath = "$PSHOME\Modules"
$ErrorActionPreference = 'Stop'
$trusted = @(
    'S-1-5-18', 'S-1-5-32-544',
    'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464'
)

$repair = [Collections.Generic.List[IO.FileInfo]]::new()
# The first entry that fails only because the folder was never locked: it
# inherits from outside.
$inherited = $null
# The first folder that still belongs to who installed it, also in a locked one:
# a setup that's cut off leaves what it had unpacked like that.
$foreign = $null

function Check-Link([IO.FileSystemInfo]$entry) {
    $attributes = [IO.File]::GetAttributes($entry.FullName)
    if ($attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Linked folder' }
}

function Check-Entry([IO.FileSystemInfo]$entry, [bool]$inside) {
    Check-Link $entry
    # Updates that ask for permission don't require admin-only parents.
    if (!$inside -and $AdminOnly -eq '0') { return }
    $acl = $entry.GetAccessControl()
    $sid = [Security.Principal.SecurityIdentifier]
    if ($acl.GetOwner($sid).Value -notin $trusted) {
        if ($entry -isnot [IO.DirectoryInfo]) { $repair.Add($entry) }
        elseif (!$inside) { throw 'Unexpected folder owner' }
        elseif ($null -eq $script:foreign) { $script:foreign = "Unexpected folder owner of $($entry.FullName)" }
    }
    $descriptor = [Security.AccessControl.RawSecurityDescriptor]::new($acl.GetSecurityDescriptorBinaryForm(), 0)
    if ($null -eq $descriptor.DiscretionaryAcl) { throw 'Missing folder permissions' }
    $mask = 0x100d0040
    if ($inside) { $mask = $mask -bor 0x40000116 }
    foreach ($ace in $descriptor.DiscretionaryAcl) {
        $type = [string]$ace.AceType
        if (([int]$ace.AceFlags -band 8) -or $type -in 'AccessDenied', 'AccessDeniedCallback') { continue }
        # Registering the Share package (Add-AppxPackage -ExternalLocation) adds
        # conditional read access for the package. A condition can only narrow
        # an allow entry, so it is judged by its rights like a plain one.
        if ($type -notin 'AccessAllowed', 'AccessAllowedCallback' -or
            ($ace.SecurityIdentifier.Value -notin $trusted -and ($ace.AccessMask -band $mask))) {
            $problem = 'Unexpected folder permissions on {0}: {1} {2} 0x{3:x8}' -f
                $entry.FullName, $type, $ace.SecurityIdentifier.Value, $ace.AccessMask
            # An inherited (0x10) allow entry goes when setup locks the folder.
            if ($inside -and ([int]$ace.AceFlags -band 0x10) -and $type -in 'AccessAllowed', 'AccessAllowedCallback') {
                if ($null -eq $script:inherited) { $script:inherited = $problem }
                continue
            }
            throw $problem
        }
    }
}

function Check-Tree([IO.DirectoryInfo]$folder) {
    Check-Entry $folder $true
    foreach ($entry in $folder.EnumerateFileSystemInfos()) {
        if ($entry -is [IO.DirectoryInfo]) { Check-Tree $entry }
        else { Check-Entry $entry $true }
    }
}

function Check-Links([IO.DirectoryInfo]$folder) {
    Check-Link $folder
    foreach ($entry in $folder.EnumerateFileSystemInfos()) {
        if ($entry -is [IO.DirectoryInfo]) { Check-Links $entry }
        else { Check-Link $entry }
    }
}

$target = [IO.DirectoryInfo]::new($env:NECTARLINK_INSTDIR)
if (!$target.Parent -or $target.FullName -notmatch '^[A-Za-z]:\\') { throw 'Expected a local folder' }
$above = [Collections.Generic.Stack[IO.DirectoryInfo]]::new()
for ($dir = $target.Parent; $dir; $dir = $dir.Parent) { $above.Push($dir) }
foreach ($dir in $above) {
    try { Check-Entry $dir $false }
    catch [IO.DirectoryNotFoundException], [IO.FileNotFoundException] {
        if ($Existing) { throw }
        exit 0
    }
}
if ($Links) {
    Check-Links $target
    exit 0
}
if ($Existing) {
    Check-Tree $target
    # Entries can only come in from outside through the folder's own
    # inheritance. Exit 3: setup locks the folder, then an install replaces
    # all it holds and an uninstall removes it.
    if ($null -ne $inherited) {
        if ($target.GetAccessControl().AreAccessRulesProtected) { throw $inherited }
        Write-Output $inherited
        exit 3
    }
    # Its owner could have changed what's in it, so nothing of it is kept either.
    if ($null -ne $foreign) {
        Write-Output $foreign
        exit 3
    }
    # Some PCs keep the creating account as file owner. Change only ownership,
    # and only after all directories and file permissions have passed.
    $admins = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-544')
    foreach ($file in $repair) {
        $owner = [Security.AccessControl.FileSecurity]::new()
        $owner.SetOwner($admins)
        $file.SetAccessControl($owner)
    }
} else {
    # Setup puts a new folder in place of an empty one the user made.
    try { Check-Link $target }
    catch [IO.DirectoryNotFoundException], [IO.FileNotFoundException] { exit 0 }
    # Setup removes only an empty folder, so it checks again by doing that.
    foreach ($entry in [IO.Directory]::EnumerateFileSystemEntries($target)) { exit 1 }
}
