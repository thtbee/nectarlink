// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
    second_place::download(&update.wanted(), &part, MAX_INSTALLER, http::HTTP, go_on, progress)?;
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
