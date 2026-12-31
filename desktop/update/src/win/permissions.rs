// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Who may change a folder: whether it's safe to run something in it as an
//! administrator.

#![allow(unsafe_code)]

use std::path::Path;

use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
            Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, GetAce, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        },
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

pub const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
pub const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const INHERIT_ONLY_ACE: u8 = 0x08;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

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
    TRUSTED.contains(&owner)
        && aces.iter().all(|ace| match ace.kind {
            ACCESS_DENIED_ACE_TYPE => true,
            _ if ace.flags & INHERIT_ONLY_ACE != 0 => true,
            ACCESS_ALLOWED_ACE_TYPE => TRUSTED.contains(&ace.sid.as_str()) || ace.mask & TAKES_OVER == 0,
            _ => false,
        })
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
            let ace = if matches!(header.AceType, ACCESS_ALLOWED_ACE_TYPE | ACCESS_DENIED_ACE_TYPE) {
                // Allowed and denied entries share this layout: the SID
                // starts at `SidStart`.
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
