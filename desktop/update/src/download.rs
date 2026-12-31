// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The installer, from the app's download or our own, checked and held until it ran.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The most an installer may be, downloaded or copied. The biggest file a
/// release ships is under 100 MB (Windows' installers are about 45 MB).
pub const MAX_INSTALLER: u64 = 400 * 1024 * 1024;

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    sha256_read(std::fs::File::open(path)?)
}

pub fn sha256_read(mut reader: impl std::io::Read) -> std::io::Result<String> {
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

/// A checked installer in the service's folder, held open from the check
/// until it has started. On Windows nobody can change, rename or delete it
/// while it's held, so what was checked is what runs.
#[derive(Debug)]
pub struct Verified {
    pub path: PathBuf,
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
pub fn open_staged(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, SECURITY_IDENTIFICATION};
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(path)
}

#[cfg(not(windows))]
pub fn open_staged(path: &Path) -> std::io::Result<std::fs::File> {
    open_held(path)
}

/// Whether an open file is a plain file, not a link, a folder or a device.
pub fn is_plain_file(file: &std::fs::File) -> std::io::Result<bool> {
    let meta = file.metadata()?;
    Ok(meta.is_file() && !meta.file_type().is_symlink())
}

/// How many bytes the installer may have: the size the signed feed gives,
/// when it gives one, and never more than [`MAX_INSTALLER`].
pub fn installer_limit(feed_size: u64) -> u64 {
    if feed_size > 0 { feed_size.min(MAX_INSTALLER) } else { MAX_INSTALLER }
}

/// Whether a file of `len` bytes may be the installer: exactly the size the
/// signed feed gives, when it gives one, and never more than [`MAX_INSTALLER`].
pub fn installer_size_fits(len: u64, feed_size: u64) -> bool {
    len <= MAX_INSTALLER && (feed_size == 0 || len == feed_size)
}

/// Copies the app's download at `from` into a new file at `to`, for the
/// update service: only when its size fits the installer's
/// ([`installer_size_fits`]), and never more bytes than that, in case it
/// grows meanwhile. On failure nothing is left at `to`.
pub fn copy_installer(from: &Path, to: &Path, feed_size: u64) -> std::io::Result<()> {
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
pub fn open_checked(path: &Path, expected: &str) -> Result<std::fs::File, String> {
    let file = open_held(path).map_err(|e| e.to_string())?;
    if !is_plain_file(&file).map_err(|e| e.to_string())? {
        return Err("not a regular file".into());
    }
    if sha256_read(&file).map_err(|e| e.to_string())? != expected {
        return Err("checksum mismatch".into());
    }
    Ok(file)
}

/// The signed feed the app leaves beside its download, for the updater when that reaches neither
/// place ([`crate::offer::left_update`]). `nectarlink.nsi` removes it with the folder.
pub const LEFT_FEED: &str = "update.sig.json";

pub fn leave_feed(dir: &Path, signed: &[u8]) -> std::io::Result<()> {
    let part = dir.join(format!("{LEFT_FEED}.part"));
    let _ = std::fs::remove_file(&part);
    // New, and then renamed: nothing somebody put there is written through.
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
    let written = std::io::Write::write_all(&mut file, signed);
    drop(file);
    let left = written.and_then(|()| std::fs::rename(&part, dir.join(LEFT_FEED)));
    if left.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    left
}

/// What [`leave_feed`] left in `dir`, or whatever else has its name there: at most as much as a
/// signed feed may be.
pub fn read_left_feed(dir: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = open_staged(&dir.join(LEFT_FEED))?;
    if !is_plain_file(&file)? {
        return Err(std::io::Error::other("not a regular file"));
    }
    let limit = nectarlink_feed_signature::MAX_ENVELOPE as u64;
    let mut signed = Vec::new();
    file.take(limit + 1).read_to_end(&mut signed)?;
    if signed.len() as u64 > limit {
        return Err(std::io::Error::other("too large"));
    }
    Ok(signed)
}

/// Whether the installer in `dir` is the one `update` names, by its size and SHA-256.
pub fn holds_installer(dir: &Path, update: &crate::offer::Update) -> std::io::Result<bool> {
    use std::io::Read;
    let file = open_staged(&dir.join(&update.installer_name))?;
    if !is_plain_file(&file)? || !installer_size_fits(file.metadata()?.len(), update.size) {
        return Ok(false);
    }
    // No further than it may be long, in case it grows meanwhile.
    Ok(sha256_read(file.take(installer_limit(update.size) + 1))? == update.sha256)
}

/// The installer in `dir` (only SYSTEM and administrators can write there),
/// checked against the release's sums: copied from the app's download when
/// that matches, downloaded otherwise. Errors are for the log.
#[cfg(windows)]
pub fn download_verified(update: &crate::offer::Update, dir: &Path) -> Result<Verified, String> {
    use crate::{second_place, shared, win::http};
    let path = dir.join(&update.installer_name);
    // Copied first and checked after, so what's checked is what runs.
    let staged = shared::staging_dir().join(&update.installer_name);
    if shared::is_regular_file(&staged) {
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
    let limit = installer_limit(update.size);
    if let Err(e) = second_place::download(&update.wanted(), &path, limit, http::HTTP, &|| true, |_, _| {}) {
        let _ = std::fs::remove_file(&path);
        return Err(e.to_string());
    }
    match open_checked(&path, &update.sha256) {
        Ok(held) => Ok(Verified { path, _held: held }),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}
