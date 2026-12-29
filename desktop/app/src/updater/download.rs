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

/// Removes our installers, and the feed left beside one, from the staging folder `dir`, except `keep`.
pub(super) fn clear_installers(dir: &Path, keep: &[&Path]) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let ours = is_old_installer(&name) || name.strip_suffix(".part").unwrap_or(&name) == LEFT_FEED;
        if ours && !keep.contains(&path.as_path()) {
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

/// One download into the staging folder at a time, the user's or [`stage_ahead`]'s.
static TURN: Mutex<()> = Mutex::new(());
/// The user clicked Update while [`stage_ahead`] is at it.
static USER_WAITS: AtomicBool = AtomicBool::new(false);
/// How far [`stage_ahead`] is: `(done, total)`.
static AHEAD: Mutex<(u64, u64)> = Mutex::new((0, 0));

fn ahead() -> MutexGuard<'static, (u64, u64)> {
    AHEAD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Waits for `turn`, showing meanwhile how far the download is that has it.
pub(super) fn wait_for_turn<'a>(
    turn: &'a Mutex<()>,
    every: Duration,
    mut progress: impl FnMut(u64, u64),
) -> MutexGuard<'a, ()> {
    let turn = loop {
        match turn.try_lock() {
            Ok(turn) => break turn,
            Err(TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(TryLockError::WouldBlock) => {
                USER_WAITS.store(true, Ordering::Release);
                let (done, total) = *ahead();
                progress(done, total);
                std::thread::sleep(every);
            }
        }
    };
    USER_WAITS.store(false, Ordering::Release);
    turn
}

/// Downloads the installer into the staging folder (continuing a download
/// cut short before), checks it, and returns its path. Reuses one already
/// downloaded and checked, and goes on with one that's being downloaded ahead.
pub fn stage(update: &Update, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf, StageError> {
    let _turn = wait_for_turn(&TURN, Duration::from_millis(200), &mut progress);
    stage_now(update, &|| true, progress)
}

/// [`stage`] before anyone asked for it. After an error it's only tried again while `go_on` says
/// so, and never while the user waits: their own try comes next, with what's there. `None` when a
/// download is under way already.
pub(super) fn stage_ahead(update: &Update, go_on: &dyn Fn() -> bool) -> Option<Result<PathBuf, StageError>> {
    let _turn = match TURN.try_lock() {
        Ok(turn) => turn,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    *ahead() = (0, 0);
    let go_on = || !USER_WAITS.load(Ordering::Acquire) && go_on();
    Some(stage_now(update, &go_on, |done, total| *ahead() = (done, total)))
}

/// Whether the installer is downloaded, by its name and size: [`stage`] checks the rest.
pub(super) fn is_staged(update: &Update) -> bool {
    staged_file(update).is_some()
}

/// How long the installer has been waiting there.
pub(super) fn staged_for(update: &Update) -> Option<Duration> {
    staged_file(update)?.modified().ok()?.elapsed().ok()
}

fn staged_file(update: &Update) -> Option<std::fs::Metadata> {
    let file = std::fs::symlink_metadata(existing_staging_dir()?.join(&update.installer_name)).ok()?;
    (file.is_file() && installer_size_fits(file.len(), update.size)).then_some(file)
}

/// Removes what's left of updates nobody needs any more: one that was withdrawn, or of the channel
/// before. Another account on this PC may just have found a newer one, so not what's recent.
pub(super) fn clear_leftovers() {
    let Ok(_turn) = TURN.try_lock() else { return };
    if let Some(dir) = existing_staging_dir()
        && !is_link(&dir)
        && !dir.parent().is_some_and(is_link)
    {
        clear_unused(&dir, Duration::from_secs(3600));
    }
}

/// Removes what's ours in `dir` ([`clear_installers`]) that nothing was written to for `unused`.
pub(super) fn clear_unused(dir: &Path, unused: Duration) {
    let recent = |file: &std::fs::DirEntry| {
        let changed = file.metadata().and_then(|file| file.modified()).ok();
        changed.and_then(|at| at.elapsed().ok()).is_none_or(|ago| ago < unused)
    };
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let recent: Vec<PathBuf> = files.filter(recent).map(|file| file.path()).collect();
    clear_installers(dir, &recent.iter().map(PathBuf::as_path).collect::<Vec<_>>());
}

/// Held while something is downloaded into `dir`, which every account on the PC shares: two copies
/// writing one file would spoil it. It goes with this process.
#[cfg(windows)]
pub(super) fn hold_folder(dir: &Path) -> Result<std::fs::File, StageError> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(dir.join("download.busy"))
        .map_err(|e| StageError::Folder(format!("another account may be downloading: {e}")))
}

/// The signed feed the app leaves beside its download, for the update task when that reaches
/// neither place ([`latest_or_left`]). `nectarlink.nsi` removes it with the folder.
pub(super) const LEFT_FEED: &str = "update.sig.json";

/// Leaves the signed feed that names this update beside its installer in `dir`. Only on Windows:
/// elsewhere what installs doesn't look into this folder. Without it an update still installs,
/// as long as the task reaches a place.
fn leave_feed_for(update: &Update, dir: &Path) {
    if cfg!(windows)
        && let Some(signed) = feed::signed_with(&update.installer_name, &update.sha256)
        && let Err(e) = leave_feed(dir, &signed)
    {
        tracing::info!(error = %e, "couldn't leave the feed beside the installer");
    }
}

pub(super) fn leave_feed(dir: &Path, signed: &[u8]) -> std::io::Result<()> {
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
pub(super) fn read_left_feed(dir: &Path) -> std::io::Result<Vec<u8>> {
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
pub(super) fn holds_installer(dir: &Path, update: &Update) -> std::io::Result<bool> {
    use std::io::Read;
    let file = open_staged(&dir.join(&update.installer_name))?;
    if !is_plain_file(&file)? || !installer_size_fits(file.metadata()?.len(), update.size) {
        return Ok(false);
    }
    // No further than it may be long, in case it grows meanwhile.
    Ok(sha256_read(file.take(installer_limit(update.size) + 1))? == update.sha256)
}

fn stage_now(
    update: &Update,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<PathBuf, StageError> {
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
    if sha256_file(&path).is_ok_and(|h| h == update.sha256) {
        leave_feed_for(update, &dir);
        return Ok(path);
    }
    #[cfg(windows)]
    let _held = hold_folder(&dir)?;
    // Older versions' installers.
    clear_installers(&dir, &[&path, &part]);
    let _ = std::fs::remove_file(&path);
    can_write(&path, &part)?;
    second_place::download(&update.wanted(), &part, MAX_INSTALLER, go_on, progress)?;
    std::fs::rename(&part, &path).map_err(|e| StageError::Disk(e.to_string()))?;
    leave_feed_for(update, &dir);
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
    if let Err(e) =
        second_place::download(&update.wanted(), &path, installer_limit(update.size), &|| true, |_, _| {})
    {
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
