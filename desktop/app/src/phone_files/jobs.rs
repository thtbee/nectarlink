// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Jobs ----

/// How a job ended early.
#[derive(Debug)]
pub(super) enum Failed {
    /// Stop was pressed.
    Stopped,
    Error(Error),
}

impl From<Error> for Failed {
    fn from(e: Error) -> Self {
        Failed::Error(e)
    }
}

impl From<std::io::Error> for Failed {
    fn from(e: std::io::Error) -> Self {
        Failed::Error(Error::Io(e))
    }
}

/// Whether `error` means the phone went away, so going on is pointless.
pub(super) fn lost(error: &Error) -> bool {
    matches!(error, Error::Offline | Error::NotPaired | Error::Timeout)
}

pub(super) fn begin(kind: JobKind, name: String) -> Option<(DeviceId, Node, u64, CancellationToken)> {
    let node = core_host::node()?;
    let (device, token, stop) = state(|s| {
        let device = s.device.filter(|_| s.connected)?;
        let (token, stop) = s.begin_job(kind, name)?;
        Some((device, token, stop))
    })?;
    let relayed = crate::mirror_drag::relayed(device);
    state(|s| {
        if let Some(job) = s.job_mut(token) {
            job.relayed = relayed;
        }
    });
    changed();
    Some((device, node, token, stop))
}

pub(super) fn set_totals(token: u64, files: usize, bytes: u64) {
    state(|s| {
        if let Some(job) = s.job_mut(token) {
            job.files = files;
            job.bytes = bytes;
        }
    });
    changed();
}

pub(super) fn advance(token: u64, files: usize, bytes: u64) {
    // An automatic update waits for it.
    moving::FOLDER.moved();
    if state(|s| s.advance(token, files, bytes, Instant::now())) {
        changed();
    }
}

pub(super) fn finish(token: u64) {
    if state(|s| s.finish_job(token)) {
        changed();
    }
}

/// Stops the job running (what's done stays done).
pub fn stop() {
    state(|s| {
        if let Some(job) = &s.job {
            job.stop.cancel();
        }
    });
}

/// Job `token` waits for the phone to come back, or no longer does.
fn set_waiting(token: u64, waiting: bool) {
    if state(|s| s.job_mut(token).map(|job| job.waiting = waiting)).is_some() {
        changed();
    }
}

/// Whether job `token` may use the connection `device` has now: not one over the internet,
/// which can be the phone's mobile data, unless it began on one.
fn may_go_on(token: u64, device: DeviceId) -> bool {
    !crate::mirror_drag::relayed(device) || state(|s| s.job_mut(token).is_some_and(|job| job.relayed))
}

/// Writes the phone's file `remote` to `dest` (which must stay inside `root`),
/// with its date and the mark a download gets. Waits for a phone that went away, and
/// goes on from there. Nothing is left behind when it doesn't finish.
pub(super) async fn read_to_file(
    node: &Node,
    device: DeviceId,
    remote: String,
    root: &Path,
    dest: &Path,
    token: u64,
    stop: &CancellationToken,
) -> Result<(), Failed> {
    let mut created = false;
    let result: Result<(), Failed> = async {
        let file = open_exclusive_dest(root, dest, &mut created).await?;
        let (mut told, mut waiting) = (0, false);
        let options = StorageFetchOptions::new(PHONE_BACK_WITHIN)
            .wait_at_start()
            .cancel(stop.clone())
            .may_go_on(|| may_go_on(token, device))
            .progress(|at: StorageFetchProgress| {
                if at.waiting != waiting {
                    waiting = at.waiting;
                    set_waiting(token, waiting);
                }
                if at.done > told {
                    advance(token, 0, at.done - told);
                    told = at.done;
                }
            });
        let fetched = node.storage_fetch(device, remote, file, dest.to_path_buf(), options).await;
        let fetched = fetched.map_err(|e| match e {
            Error::Cancelled => Failed::Stopped,
            e => Failed::Error(e),
        })?;
        mark_and_date(dest, fetched.version.modified);
        Ok(())
    }
    .await;
    if result.is_err() && created {
        let _ = tokio::fs::remove_file(dest).await;
    }
    result
}

/// Marks a file from the phone as a download is, then gives it the phone's
/// date (Unix ms): the other way round, the mark would count as a change now.
pub(super) fn mark_and_date(path: &Path, modified: i64) {
    nectarlink_core::mark_from_elsewhere(path);
    let Ok(ms) = u64::try_from(modified) else { return };
    // Windows' dates end long before the phone's numbers do: one past that isn't kept.
    let Some(date) = std::time::UNIX_EPOCH.checked_add(Duration::from_millis(ms)) else { return };
    let set = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_modified(date));
    if let Err(e) = set {
        tracing::debug!(error = %e, "can't keep a phone file's date");
    }
}

/// Ensures `dir` (which must be `root` or inside `root`) exists one level at a
/// time without creating or traversing any symlink or junction below `root`.
pub(super) async fn ensure_dir_under(root: &Path, dir: &Path) -> std::io::Result<()> {
    let rel = dir.strip_prefix(root).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path escapes destination folder")
    })?;
    let mut cur = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid path component in destination",
            ));
        };
        cur.push(part);
        match tokio::fs::symlink_metadata(&cur).await {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "destination directory component is a symlink or not a directory",
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Err(create_err) = tokio::fs::create_dir(&cur).await
                    && create_err.kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(create_err);
                }
                let meta = tokio::fs::symlink_metadata(&cur).await?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "destination directory component is a symlink or not a directory",
                    ));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) async fn open_exclusive_dest(
    root: &Path,
    dest: &Path,
    created: &mut bool,
) -> std::io::Result<tokio::fs::File> {
    let Some(parent) = dest.parent() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "destination path has no parent directory",
        ));
    };
    ensure_dir_under(root, parent).await?;
    if let Ok(meta) = tokio::fs::symlink_metadata(dest).await
        && meta.file_type().is_symlink()
    {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination path is a symlink"));
    }
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(windows)]
    {
        // FILE_FLAG_OPEN_REPARSE_POINT: don't follow a dangling file symlink to
        // create its target outside the destination folder.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(dest).await?;
    *created = true;
    Ok(file)
}

// ---- Open ----

/// Where Open's copies wait for their app. Emptied when the app quits and
/// when it starts.
fn open_dir() -> PathBuf {
    open_dir_at(&core_host::host().data_dir)
}

fn open_dir_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("phone-files")
}

/// Makes Open's copy read only: a change to it would go nowhere, so the app
/// it opens in says so and offers to save elsewhere.
pub(super) fn make_read_only(path: &Path) {
    let set = std::fs::metadata(path).and_then(|meta| {
        let mut permissions = meta.permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(path, permissions)
    });
    if let Err(e) = set {
        tracing::debug!(error = %e, "can't make an opened phone file read only");
    }
}

/// Deletes a folder of copies, the read-only ones too. One still open in its
/// app stays.
pub(super) fn remove_copies(dir: &Path) {
    #[cfg(windows)]
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            remove_copies(&entry.path());
        } else if let Ok(meta) = entry.metadata()
            && meta.permissions().readonly()
        {
            // Windows won't delete a read-only file.
            let mut permissions = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(entry.path(), permissions);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Opens the file at `path` (in the folder shown) in this PC's app for it,
/// from a copy brought here first; a folder opens in the list.
pub fn open_file(path: String) {
    let Some(entry) = state(|s| s.find(&path).cloned()) else { return };
    if entry.is_dir {
        open_folder(path);
        return;
    }
    if runs_code(&entry.name) {
        show_message(tr!(
            "PhoneFiles",
            "%1 could run a program on this PC, so it doesn't open from here. Save it to the PC first if you trust it.",
            entry.name
        ));
        return;
    }
    if !opens_here(&entry.name) {
        show_message(tr!(
            "PhoneFiles",
            "%1 doesn't open from here. If you trust it, save it to the PC first.",
            entry.name
        ));
        return;
    }
    if entry.size > LARGEST_TO_OPEN {
        show_message(tr!(
            "PhoneFiles",
            "%1 is too large to open from here. Save it to the PC instead.",
            entry.name
        ));
        return;
    }
    // A copy brought over in this run opens again while the phone's file is the same.
    let copy = state(|s| {
        let (size, modified, copy) = s.opened.get(&(s.device?, path.clone()))?;
        (*size == entry.size && *modified == entry.modified && copy.exists()).then(|| copy.clone())
    });
    if let Some(copy) = copy {
        crate::transfers::open(&copy);
        return;
    }
    let Some((device, node, token, stop)) = begin(JobKind::Open, entry.name.clone()) else { return };
    set_totals(token, 1, entry.size);
    core_host::spawn(async move {
        // Fresh random folder per open so a copy left behind by an earlier run or
        // crash never collides with `create_new(true)`.
        let base = open_dir();
        let dir = base.join(drag_folder_name());
        let dest = dir.join(local_name(&entry.name));
        let result = match tokio::fs::create_dir_all(&base).await {
            Ok(()) => read_to_file(&node, device, path.clone(), &base, &dest, token, &stop).await,
            Err(e) => Err(e.into()),
        };
        finish(token);
        match result {
            Ok(()) => {
                state(|s| {
                    s.opened.insert((device, path), (entry.size, entry.modified, dest.clone()));
                });
                make_read_only(&dest);
                crate::transfers::open(&dest);
            }
            Err(failed) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
                if let Failed::Error(e) = failed {
                    tracing::debug!(error = %e, "can't bring a phone file over to open it");
                    show_message(why_not_here(&e));
                }
            }
        }
    });
}

/// Removes Open's copies and the files brought over to drag (when the app
/// quits; one still open in its app stays).
pub fn clean_up() {
    if let Some(host) = core_host::try_host() {
        clean_up_at(&host.data_dir);
    }
}

/// [`clean_up`] for the app's data folder `data_dir`: also as the app starts,
/// for what a crash or a power cut left there.
pub fn clean_up_at(data_dir: &Path) {
    remove_copies(&open_dir_at(data_dir));
    remove_copies(&drag_root_at(data_dir));
}
