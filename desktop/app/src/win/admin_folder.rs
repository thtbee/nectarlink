// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Folders only SYSTEM and administrators can change, for what the update
//! task and the elevated update keep between checking a file and running it.
//!
//! The Windows folder comes from Windows itself, never from `%SystemRoot%`:
//! an elevated process started from the user's session gets that user's
//! environment, which they can set to anything.

#![allow(unsafe_code)]

use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::CreateDirectoryW,
        System::SystemInformation::GetSystemWindowsDirectoryW,
    },
    core::HSTRING,
};

use super::install_dir::{admin_only, security};

/// Owned by Administrators; SYSTEM and Administrators get full control of
/// the folder and everything made in it, and nothing is inherited from the
/// folder above. `OWNER RIGHTS` read-only: a file made inside keeps its
/// creator's default owner, which on some PCs is the user's own account, and
/// that entry stops the owner from changing a file's permissions.
const ADMIN_ONLY_SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FR;;;OW)";

/// The Windows folder (`C:\Windows`), from Windows. `None` if it won't say.
pub fn windows_dir() -> Option<PathBuf> {
    let mut buf = vec![0u16; 260];
    loop {
        // SAFETY: `buf` is a valid, writable buffer of the length passed.
        let len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
        if len == 0 {
            return None;
        }
        // Too small: `len` is the size needed, with the terminating null.
        if len >= buf.len() {
            buf.resize(len + 1, 0);
            continue;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..len]));
        return path.is_absolute().then_some(path);
    }
}

/// Whether `path` is a real folder (not a junction or link) that only
/// SYSTEM, administrators or TrustedInstaller own and can delete, rename or
/// re-permission. It doesn't look at who may add files to it.
pub fn is_admin_only(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
        && security(path).is_some_and(|(owner, aces)| admin_only(&owner, &aces))
}

/// Makes `parent\name`, a new folder only SYSTEM and administrators can
/// change ([`ADMIN_ONLY_SDDL`]). Fails if `parent` isn't itself admin-only
/// (anyone who can rename what's in it could swap the new folder), if
/// `parent\name` already exists, or if the result isn't admin-only after all.
/// Needs administrator rights.
pub fn create(parent: &Path, name: &str) -> std::io::Result<PathBuf> {
    if !is_admin_only(parent) {
        return Err(std::io::Error::other(format!(
            "{} isn't a folder only administrators can change",
            parent.display()
        )));
    }
    let dir = parent.join(name);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(ADMIN_ONLY_SDDL),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(|e| std::io::Error::other(e.message()))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // Fails when anything is already there, so nothing made in advance is used.
    // SAFETY: `attributes` and the path outlive the call.
    let created = unsafe { CreateDirectoryW(&HSTRING::from(dir.as_os_str()), Some(&attributes)) };
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    created.map_err(|e| std::io::Error::other(format!("{}: {}", dir.display(), e.message())))?;
    if !is_admin_only(&dir) {
        let _ = std::fs::remove_dir(&dir);
        return Err(std::io::Error::other(format!("{} didn't get its permissions", dir.display())));
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_folder_comes_from_windows() {
        let windows = windows_dir().expect("Windows names its folder");
        assert!(windows.is_absolute());
        assert!(windows.join("System32").is_dir(), "{}", windows.display());
    }

    #[test]
    fn the_windows_folder_is_admin_only_and_a_profile_folder_is_not() {
        assert!(is_admin_only(&windows_dir().unwrap()));
        let mine = tempfile::tempdir().unwrap();
        assert!(!is_admin_only(mine.path()));
        // A file isn't a folder, whoever owns it.
        assert!(!is_admin_only(&windows_dir().unwrap().join("System32").join("kernel32.dll")));
    }

    #[test]
    fn nothing_is_made_in_a_folder_the_user_can_change() {
        let mine = tempfile::tempdir().unwrap();
        let made = create(mine.path(), "nectarlink-update-test");
        assert!(made.is_err());
        assert!(!mine.path().join("nectarlink-update-test").exists());
    }
}
