// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Removes our installers from the staging folder `dir`, except `keep`.
pub(super) fn clear_installers(dir: &Path, keep: &[&Path]) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !keep.contains(&path.as_path()) && is_old_installer(&entry.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Removes the installer this version came from, once it runs. The folder is
/// left alone when it's a link, as in [`stage`].
pub(super) fn clear_used_installer() {
    if let Some(dir) = existing_staging_dir()
        && !is_link(&dir)
        && !dir.parent().is_some_and(is_link)
    {
        clear_installers(&dir, &[]);
    }
}

/// Downloads the installer into the staging folder (continuing a download
/// cut short before), checks it, and returns its path. Reuses one already
/// downloaded and checked.
pub fn stage(update: &Update, progress: impl FnMut(u64, u64)) -> Result<PathBuf, StageError> {
    let expected = update.sha256.clone();
    #[cfg(not(windows))]
    let dir = prepare_unix_staging_dir()?;
    #[cfg(windows)]
    let dir = {
        let dir = staging_dir();
        std::fs::create_dir_all(&dir).map_err(|e| StageError::Folder(e.to_string()))?;
        dir
    };
    // On Windows the folder is shared by every user of the PC, who may each
    // change it: one replaced by a link to another user's folder isn't used,
    // and only our own installers are ever cleared from it.
    if is_link(&dir) || dir.parent().is_some_and(is_link) {
        return Err(StageError::Folder("unusable staging directory".into()));
    }
    let path = dir.join(&update.installer_name);
    let part = dir.join(format!("{}.part", update.installer_name));
    // Older versions' installers.
    clear_installers(&dir, &[&path, &part]);
    if sha256_file(&path).is_ok_and(|h| h == expected) {
        return Ok(path);
    }
    let _ = std::fs::remove_file(&path);
    can_write(&path, &part)?;
    http::download(&update.installer_url, &part, MAX_INSTALLER, progress).map_err(StageError::Network)?;
    match sha256_file(&part) {
        Ok(actual) if actual == expected => {}
        Ok(_) => {
            let _ = std::fs::remove_file(&part);
            return Err(StageError::Damaged);
        }
        Err(e) => return Err(StageError::Disk(e.to_string())),
    }
    std::fs::rename(&part, &path).map_err(|e| StageError::Disk(e.to_string()))?;
    Ok(path)
}

/// Whether the download can go to `part` and then be renamed to `path`: another
/// account may have left something in the shared folder that this one can't change.
pub(super) fn can_write(path: &Path, part: &Path) -> Result<(), StageError> {
    if path.symlink_metadata().is_ok() {
        return Err(StageError::Folder(format!("{} can't be replaced", path.display())));
    }
    let new = part.symlink_metadata().is_err();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .map_err(|e| StageError::Folder(format!("{}: {e}", part.display())))?;
    if new {
        let _ = std::fs::remove_file(part);
    }
    Ok(())
}
