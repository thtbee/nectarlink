// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Where the app leaves a downloaded installer for the task:
/// `%ProgramData%\Nectarlink\updates`. Anyone may write here; the task only
/// runs a copy that matches the release's own sums.
#[cfg(windows)]
pub(super) fn staging_dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join("Nectarlink")
        .join("updates")
}

#[cfg(not(windows))]
#[allow(unsafe_code)]
pub(super) fn current_euid() -> u32 {
    // SAFETY: geteuid takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(not(windows))]
pub(super) fn is_private_dir(path: &Path, euid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        !meta.file_type().is_symlink() && meta.is_dir() && meta.uid() == euid && (meta.mode() & 0o077) == 0
    })
}

#[cfg(not(windows))]
pub(super) fn ensure_private_temp_parent(base: &Path, euid: u32) -> Result<PathBuf, StageError> {
    use std::os::unix::fs::DirBuilderExt;
    let parent = base.join(format!("nectarlink-{euid}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&parent) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(StageError::Disk(e.to_string())),
    }
    if !is_private_dir(&parent, euid) {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    Ok(parent)
}

#[cfg(not(windows))]
pub(super) fn prepare_unix_staging_dir() -> Result<PathBuf, StageError> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let euid = current_euid();
    let (dir, from_temp) = if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        let parent = base.join("nectarlink");
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&parent)
            .map_err(|e| StageError::Disk(e.to_string()))?;
        (parent.join("updates"), false)
    } else {
        let parent = ensure_private_temp_parent(&std::env::temp_dir(), euid)?;
        (parent.join("updates"), true)
    };
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(StageError::Disk(e.to_string())),
    }
    let meta = std::fs::symlink_metadata(&dir).map_err(|e| StageError::Disk(e.to_string()))?;
    if meta.file_type().is_symlink()
        || !meta.is_dir()
        || meta.uid() != euid
        || (from_temp && (meta.mode() & 0o077) != 0)
    {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    if from_temp && dir.parent().is_none_or(|p| !is_private_dir(p, euid)) {
        return Err(StageError::Disk("unusable staging directory".into()));
    }
    Ok(dir)
}

#[cfg(windows)]
pub(super) fn existing_staging_dir() -> Option<PathBuf> {
    Some(staging_dir())
}

#[cfg(not(windows))]
pub(super) fn existing_staging_dir() -> Option<PathBuf> {
    if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        Some(base.join("nectarlink").join("updates"))
    } else {
        let euid = current_euid();
        let parent = std::env::temp_dir().join(format!("nectarlink-{euid}"));
        is_private_dir(&parent, euid).then(|| parent.join("updates"))
    }
}

#[cfg(not(windows))]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn staging_dir() -> PathBuf {
    if let Some(base) = dirs::cache_dir().filter(|p| p.is_absolute()) {
        base.join("nectarlink").join("updates")
    } else {
        let uid = current_euid();
        std::env::temp_dir().join(format!("nectarlink-{uid}")).join("updates")
    }
}

/// Removes the folders earlier runs downloaded into: only ours, never through
/// a link. On Windows only folders that only administrators can change, the
/// way [`service_dir`] makes them: users may add folders to Windows' `Temp`,
/// and theirs are left alone.
pub(super) fn remove_old_service_dirs(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink());
        if is_dir
            && entry.file_name().to_string_lossy().starts_with(SERVICE_DIR_PREFIX)
            && made_by_service(&entry.path())
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Made by [`service_dir`]: only administrators can change it.
#[cfg(windows)]
fn made_by_service(dir: &Path) -> bool {
    crate::platform::admin_folder::is_admin_only(dir)
}

/// Only root can make folders in `/var/cache`.
#[cfg(not(windows))]
fn made_by_service(_dir: &Path) -> bool {
    true
}

/// A name for a new download folder nobody can guess.
pub(super) fn new_service_dir_name() -> std::io::Result<String> {
    let mut random = [0u8; 8];
    if !crate::platform::secure_random(&mut random) {
        return Err(std::io::Error::other("no secure random source"));
    }
    Ok(format!("{SERVICE_DIR_PREFIX}{}", random.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

/// Where [`service_dir`] may make its folder, best first: Windows' own
/// `SystemTemp` (Windows 11, and Windows 10 updated since 2023), then
/// Windows' `Temp`, where users may add things but can't change or remove
/// what others made there. Both under the Windows folder as Windows reports
/// it. Never the user's temp folder, which they can change, nor anywhere the
/// environment points.
#[cfg(windows)]
pub(super) fn service_parents(windows: &Path) -> [PathBuf; 2] {
    [windows.join("SystemTemp"), windows.join("Temp")]
}

/// A new, empty folder for the download that only SYSTEM and administrators
/// can change, in the first of [`service_parents`] that only they can
/// change too. None at all: the update isn't installed. Earlier runs' folders
/// there are removed first.
#[cfg(windows)]
pub(super) fn service_dir() -> std::io::Result<PathBuf> {
    use crate::platform::admin_folder;
    let windows =
        admin_folder::windows_dir().ok_or_else(|| std::io::Error::other("Windows didn't say where it is"))?;
    let name = new_service_dir_name()?;
    let mut tried = Vec::new();
    for parent in service_parents(&windows) {
        if !admin_folder::is_admin_only(&parent) {
            tried.push(format!("{}: missing, or others can change it", parent.display()));
            continue;
        }
        remove_old_service_dirs(&parent);
        match admin_folder::create(&parent, &name) {
            Ok(dir) => return Ok(dir),
            Err(e) => tried.push(e.to_string()),
        }
    }
    Err(std::io::Error::other(tried.join("; ")))
}

#[cfg(not(windows))]
pub(super) fn service_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let parent = PathBuf::from("/var/cache");
    remove_old_service_dirs(&parent);
    let dir = parent.join(new_service_dir_name()?);
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}
