// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
