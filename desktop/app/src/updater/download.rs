// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn sha256_file(path: &Path) -> std::io::Result<String> {
    sha256_read(std::fs::File::open(path)?)
}

fn sha256_read(mut reader: impl std::io::Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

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

/// A checked installer in the service's folder, held open from the check
/// until it has started. On Windows nobody can change, rename or delete it
/// while it's held, so what was checked is what runs.
pub(super) struct Verified {
    pub(super) path: PathBuf,
    _held: std::fs::File,
}

/// `path` opened for reading the way [`Verified`] holds it: on Windows
/// others may only read it while it's open (Windows starts a program that
/// way too), and a link is opened as itself, not followed.
#[cfg(windows)]
fn open_held(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

#[cfg(not(windows))]
fn open_held(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
}

/// The app's download, opened as SYSTEM or an administrator from the shared
/// folder any user may write to: a link is opened as itself (and then
/// refused), and a pipe server put in its place can't act as this process.
#[cfg(windows)]
pub(super) fn open_staged(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, SECURITY_IDENTIFICATION};
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(path)
}

#[cfg(not(windows))]
pub(super) fn open_staged(path: &Path) -> std::io::Result<std::fs::File> {
    open_held(path)
}

/// Whether an open file is a plain file, not a link, a folder or a device.
pub(super) fn is_plain_file(file: &std::fs::File) -> std::io::Result<bool> {
    let meta = file.metadata()?;
    Ok(meta.is_file() && !meta.file_type().is_symlink())
}

/// How many bytes the installer may have: the size the signed feed gives,
/// when it gives one, and never more than [`MAX_INSTALLER`].
pub(super) fn installer_limit(feed_size: u64) -> u64 {
    if feed_size > 0 { feed_size.min(MAX_INSTALLER) } else { MAX_INSTALLER }
}

/// Whether a file of `len` bytes may be the installer: exactly the size the
/// signed feed gives, when it gives one, and never more than [`MAX_INSTALLER`].
pub(super) fn installer_size_fits(len: u64, feed_size: u64) -> bool {
    len <= MAX_INSTALLER && (feed_size == 0 || len == feed_size)
}

/// Copies the app's download at `from` into a new file at `to`, for the
/// update service: only when its size fits the installer's
/// ([`installer_size_fits`]), and never more bytes than that, in case it
/// grows meanwhile. On failure nothing is left at `to`.
pub(super) fn copy_installer(from: &Path, to: &Path, feed_size: u64) -> std::io::Result<()> {
    use std::io::Read;
    let source = open_staged(from)?;
    if !is_plain_file(&source)? {
        return Err(std::io::Error::other("not a regular file"));
    }
    let len = source.metadata()?.len();
    if !installer_size_fits(len, feed_size) {
        return Err(std::io::Error::other(format!("{len} bytes isn't the installer's size")));
    }
    let limit = installer_limit(feed_size);
    let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let copied = std::io::copy(&mut source.take(limit + 1), &mut out).and_then(|copied| {
        if copied > limit {
            return Err(std::io::Error::other("it grew while being copied"));
        }
        out.sync_all()
    });
    drop(out);
    if copied.is_err() {
        let _ = std::fs::remove_file(to);
    }
    copied
}

/// `path`, held open ([`open_held`]), if it's a plain file whose SHA-256 is
/// `expected`; the check reads it through the handle that's then held.
pub(super) fn open_checked(path: &Path, expected: &str) -> Result<std::fs::File, String> {
    let file = open_held(path).map_err(|e| e.to_string())?;
    if !is_plain_file(&file).map_err(|e| e.to_string())? {
        return Err("not a regular file".into());
    }
    if sha256_read(&file).map_err(|e| e.to_string())? != expected {
        return Err("checksum mismatch".into());
    }
    Ok(file)
}

/// The installer in `dir` (only SYSTEM and administrators can write there),
/// checked against the release's sums: copied from the app's download when
/// that matches, downloaded otherwise. Errors are for the log.
pub(super) fn download_verified(update: &Update, dir: &Path) -> Result<Verified, String> {
    let path = dir.join(&update.installer_name);
    // Copied first and checked after, so what's checked is what runs.
    let staged = existing_staging_dir().map(|d| d.join(&update.installer_name));
    if let Some(staged) = staged
        && is_regular_file(&staged)
    {
        match copy_installer(&staged, &path, update.size) {
            Ok(()) => match open_checked(&path, &update.sha256) {
                Ok(held) => return Ok(Verified { path, _held: held }),
                Err(_) => {
                    let _ = std::fs::remove_file(&path);
                }
            },
            Err(e) => tracing::info!(error = %e, "the app's download wasn't copied; downloading again"),
        }
    }
    if let Err(e) = http::download(&update.installer_url, &path, installer_limit(update.size), |_, _| {}) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    match open_checked(&path, &update.sha256) {
        Ok(held) => Ok(Verified { path, _held: held }),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}
