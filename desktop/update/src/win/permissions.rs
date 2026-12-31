// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Who may change a folder: whether it's safe to run something in it as an
//! administrator, or to have Windows load it. Everyone who asks that asks here:
//! [`folder_is_safe`] and [`file_is_safe`] for what's there, [`path_is_admin_only`]
//! for where setup is about to make a folder, and lock it itself. Setup looks through
//! a folder it already has in `check-folder.ps1`, by the same rules.

#![allow(unsafe_code)]

use std::path::{Component, Path, Prefix};

use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
            Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, GetAce, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        },
        Storage::FileSystem::GetDriveTypeW,
    },
    core::{HSTRING, PWSTR},
};

/// SYSTEM, Administrators and TrustedInstaller: the only owners, and the only
/// ones allowed to delete, rename or re-permission a folder above the app.
pub const TRUSTED: [&str; 3] =
    ["S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"];

/// DELETE, WRITE_DAC, WRITE_OWNER, FILE_DELETE_CHILD and GENERIC_ALL: what
/// lets someone remove or rename a folder, or its children, or give
/// themselves that right.
const TAKES_OVER: u32 = 0x0001_0000 | 0x0004_0000 | 0x0008_0000 | 0x0000_0040 | 0x1000_0000;

/// GENERIC_WRITE, FILE_WRITE_DATA, FILE_APPEND_DATA, FILE_WRITE_EA and
/// FILE_WRITE_ATTRIBUTES: what lets someone change a file, or put one in a folder.
const CHANGES: u32 = 0x4000_0000 | 0x0002 | 0x0004 | 0x0010 | 0x0100;

pub const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
pub const ACCESS_DENIED_ACE_TYPE: u8 = 1;
/// The same with a condition, which can only narrow them: registering the Share
/// package adds read access for it like that.
pub const ACCESS_ALLOWED_CALLBACK_ACE_TYPE: u8 = 9;
const ACCESS_DENIED_CALLBACK_ACE_TYPE: u8 = 10;
const INHERIT_ONLY_ACE: u8 = 0x08;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const DRIVE_FIXED: u32 = 3;

/// `--above-is-safe --dir <folder>`: [`path_is_admin_only`], for setup.
pub const ABOVE_ARG: &str = "--above-is-safe";

/// Whether only administrators can change what's in `dir`, or put another folder in its
/// place: it's a real folder on a drive inside this PC, locked as setup locks its own, and
/// so are the ones above it.
pub fn folder_is_safe(dir: &Path) -> bool {
    on_a_drive_inside(dir)
        && std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir())
        && only_admins_change(dir)
        && path_is_admin_only(dir)
}

/// [`folder_is_safe`] for the folder `file` is in, and the same for the file.
pub fn file_is_safe(file: &Path) -> bool {
    std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file())
        && only_admins_change(file)
        && file.parent().is_some_and(folder_is_safe)
}

fn only_admins_change(path: &Path) -> bool {
    security(path).is_some_and(|(owner, aces)| only_admins(&owner, &aces, TAKES_OVER | CHANGES))
}

/// A drive that can be taken out can be changed on another PC.
fn on_a_drive_inside(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else { return false };
    let root = format!("{}:\\", char::from(letter));
    // SAFETY: a null-terminated path to a drive's root.
    unsafe { GetDriveTypeW(&HSTRING::from(&root)) == DRIVE_FIXED }
}

/// Whether only administrators can delete, rename or re-permission each
/// folder above `dir` that already exists (setup creates and locks the
/// missing ones itself), up to the drive's root.
pub fn path_is_admin_only(dir: &Path) -> bool {
    dir.ancestors().skip(1).filter(|folder| folder.exists()).all(|folder| match security(folder) {
        Some((owner, aces)) => admin_only(&owner, &aces),
        None => false,
    })
}

/// One entry of a folder's permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ace {
    pub kind: u8,
    pub flags: u8,
    pub sid: String,
    pub mask: u32,
}

/// Whether a folder with this owner and these permissions can only be taken
/// over by administrators. Deny entries are ignored (an allow could still be
/// reached another way), and any entry this doesn't understand counts against.
pub fn admin_only(owner: &str, aces: &[Ace]) -> bool {
    only_admins(owner, aces, TAKES_OVER)
}

/// Whether only administrators own it and have any of `rights` to it.
fn only_admins(owner: &str, aces: &[Ace], rights: u32) -> bool {
    TRUSTED.contains(&owner)
        && aces.iter().all(|ace| match ace.kind {
            ACCESS_DENIED_ACE_TYPE | ACCESS_DENIED_CALLBACK_ACE_TYPE => true,
            _ if ace.flags & INHERIT_ONLY_ACE != 0 => true,
            ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => {
                TRUSTED.contains(&ace.sid.as_str()) || ace.mask & rights == 0
            }
            _ => false,
        })
}

/// [`file_is_safe`] for a program that's named in full.
pub fn exe_is_admin_only(exe: &Path) -> bool {
    exe.is_absolute() && file_is_safe(exe)
}

/// Whether `path` itself (without following it) is a junction or symbolic link.
pub fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

/// A folder's owner and permissions, as SID strings. `None` when they can't
/// be read, when the entry is a junction or symbolic link, or when there are
/// no permissions at all (a null DACL lets everyone do everything).
pub fn security(folder: &Path) -> Option<(String, Vec<Ace>)> {
    if is_reparse_point(folder) {
        return None;
    }
    let mut owner = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the out-pointers live across the call; `sd` owns what the
    // others point into and is freed below.
    let status = unsafe {
        GetNamedSecurityInfoW(
            &HSTRING::from(folder.as_os_str()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let result = (|| {
        if dacl.is_null() {
            return None;
        }
        let owner = sid_string(owner)?;
        // SAFETY: `dacl` points to a valid ACL inside `sd`.
        let count = unsafe { (*dacl).AceCount };
        let mut aces = Vec::with_capacity(usize::from(count));
        for index in 0..u32::from(count) {
            let mut raw = std::ptr::null_mut();
            // SAFETY: `index` is below the ACL's count; `raw` points into `sd`.
            unsafe { GetAce(dacl, index, &mut raw) }.ok()?;
            // SAFETY: every ACE starts with a header.
            let header = unsafe { *(raw as *const ACE_HEADER) };
            let known = matches!(
                header.AceType,
                ACCESS_ALLOWED_ACE_TYPE
                    | ACCESS_DENIED_ACE_TYPE
                    | ACCESS_ALLOWED_CALLBACK_ACE_TYPE
                    | ACCESS_DENIED_CALLBACK_ACE_TYPE
            );
            let ace = if known {
                // Allowed and denied entries share this layout: the SID
                // starts at `SidStart`, with a condition after it.
                let entry = raw as *const ACCESS_ALLOWED_ACE;
                // SAFETY: the type says it has this layout.
                let (mask, sid) =
                    unsafe { ((*entry).Mask, PSID(std::ptr::addr_of!((*entry).SidStart) as *mut _)) };
                Ace { kind: header.AceType, flags: header.AceFlags, sid: sid_string(sid)?, mask }
            } else {
                Ace { kind: header.AceType, flags: header.AceFlags, sid: String::new(), mask: 0 }
            };
            aces.push(ace);
        }
        Some((owner, aces))
    })();
    // SAFETY: `sd` came from GetNamedSecurityInfoW, which allocates with LocalAlloc.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sd.0)));
    }
    result
}

pub fn sid_string(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: `sid` is a valid SID; the string is freed below.
    unsafe { ConvertSidToStringSidW(sid, &mut text) }.ok()?;
    // SAFETY: the call returned a null-terminated string.
    let out = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERS: &str = "S-1-5-32-545";

    fn allow(sid: &str, mask: u32) -> Ace {
        Ace { kind: ACCESS_ALLOWED_ACE_TYPE, flags: 0, sid: sid.into(), mask }
    }

    #[test]
    fn a_program_for_system_can_be_changed_by_administrators_only() {
        let strict = |owner: &str, aces: &[Ace]| only_admins(owner, aces, TAKES_OVER | CHANGES);
        let locked = [allow(TRUSTED[0], 0x1F01FF), allow(TRUSTED[1], 0x1F01FF), allow(USERS, 0x1200A9)];
        assert!(admin_only(TRUSTED[1], &locked) && strict(TRUSTED[1], &locked));
        // Adding a file to a folder doesn't take it over, but a program loads DLLs beside it.
        for right in [0x0002, 0x0004, 0x0010, 0x0100, 0x4000_0000] {
            let more = [allow(TRUSTED[0], 0x1F01FF), allow(USERS, 0x1200A9 | right)];
            assert!(admin_only(TRUSTED[1], &more), "{right:#x}");
            assert!(!strict(TRUSTED[1], &more), "{right:#x}");
        }
        for right in [0x0001_0000, 0x0004_0000, 0x0008_0000, 0x0040, 0x1000_0000] {
            assert!(!strict(TRUSTED[1], &[allow(USERS, right)]), "{right:#x}");
        }
        assert!(!strict(USERS, &locked), "its owner can give themselves more");
        assert!(!strict(TRUSTED[0], &[Ace { kind: 5, flags: 0, sid: String::new(), mask: 0 }]));
    }

    #[test]
    fn windows_own_programs_pass_and_ones_of_the_user_dont() {
        let windows = crate::win::admin_folder::windows_dir().unwrap();
        assert!(exe_is_admin_only(&windows.join(r"System32\schtasks.exe")));
        assert!(!exe_is_admin_only(&windows.join("System32")), "a folder");
        assert!(!exe_is_admin_only(&windows.join(r"System32\not-there.exe")));
        assert!(!exe_is_admin_only(Path::new("schtasks.exe")));
        assert!(!exe_is_admin_only(Path::new(r"\\server\share\schtasks.exe")));
        let mine = tempfile::tempdir().unwrap();
        let exe = mine.path().join("schtasks.exe");
        std::fs::write(&exe, "").unwrap();
        assert!(!exe_is_admin_only(&exe));
    }

    #[test]
    fn a_locked_folder_lets_others_read_and_nothing_else() {
        let locked = [allow(TRUSTED[0], 0x1F01FF), allow(TRUSTED[1], 0x1F01FF), allow(USERS, 0x1200A9)];
        let safe = |aces: &[Ace]| only_admins(TRUSTED[1], aces, TAKES_OVER | CHANGES);
        assert!(safe(&locked));
        // The Share package's entry: read, on a condition.
        let share = Ace { kind: ACCESS_ALLOWED_CALLBACK_ACE_TYPE, ..allow("S-1-15-3-1", 0x1200A9) };
        assert!(safe(&[&locked[..], std::slice::from_ref(&share)].concat()));
        // Adding a file is enough to have one loaded, though it takes nothing over.
        for right in [0x2, 0x4, 0x10, 0x100, 0x40, 0x1_0000, 0x4000_0000, 0x1000_0000] {
            assert!(!safe(&[&locked[..], &[allow(USERS, right)]].concat()), "{right:#x}");
            let conditional = Ace { mask: right, ..share.clone() };
            assert!(!safe(&[&locked[..], &[conditional]].concat()), "{right:#x}");
        }
        assert!(admin_only(TRUSTED[1], &[allow(USERS, 0x4)]), "a folder above may take new ones");
        assert!(!only_admins("S-1-5-21-1-2-3-1001", &locked, TAKES_OVER));
    }

    #[test]
    fn windows_own_folder_is_safe_and_the_users_isnt() {
        let system = crate::win::admin_folder::windows_dir().unwrap().join("System32");
        assert!(folder_is_safe(&system));
        assert!(file_is_safe(&system.join("kernel32.dll")));
        assert!(!file_is_safe(&system.join("no-such.dll")) && !file_is_safe(&system));
        let mine = tempfile::tempdir().unwrap();
        let file = mine.path().join("a.dll");
        std::fs::write(&file, "").unwrap();
        assert!(!folder_is_safe(mine.path()) && !file_is_safe(&file));
        assert!(!folder_is_safe(Path::new(r"\\server\share\Nectarlink")));
        assert!(!folder_is_safe(&system.join("not-there")), "setup hasn't locked it");
    }

    /// Setup looks through its own folder in PowerShell: by the same accounts and rights.
    #[test]
    fn setups_own_check_goes_by_the_same_rules() {
        let script = include_str!("../../../installer/check-folder.ps1");
        for sid in TRUSTED {
            assert!(script.contains(&format!("'{sid}'")), "{sid}");
        }
        assert!(script.contains(&format!("$mask = {TAKES_OVER:#010x}")));
        assert!(script.contains(&format!("$mask -bor {CHANGES:#010x}")));
    }
}
