// SPDX-License-Identifier: GPL-3.0-or-later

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

pub(super) fn begin(kind: JobKind, name: String) -> Option<(DeviceId, Node, u64, Arc<AtomicBool>)> {
    let node = core_host::node()?;
    let (device, token, stop) = state(|s| {
        let device = s.device.filter(|_| s.connected)?;
        let (token, stop) = s.begin_job(kind, name)?;
        Some((device, token, stop))
    })?;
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
            job.stop.store(true, Ordering::Relaxed);
        }
    });
}

/// Resolves once Stop is pressed.
pub(super) async fn stopped(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// Writes the phone's file `remote` to `dest` (which must stay inside `root`),
/// with its date and the mark a download gets. Nothing is left behind when it
/// doesn't finish.
pub(super) async fn read_to_file(
    node: &Node,
    device: DeviceId,
    remote: String,
    root: &Path,
    dest: &Path,
    token: u64,
    stop: &AtomicBool,
) -> Result<(), Failed> {
    let mut created = false;
    let result: Result<(), Failed> = async {
        use tokio::io::AsyncWriteExt;

        let (meta, mut recv) = node.storage_read_stream(device, remote, 0, None).await?;
        let mut file = open_exclusive_dest(root, dest, &mut created).await?;
        let mut written = 0u64;
        while let Some(chunk) =
            recv.read_chunk(STREAM_CHUNK).await.map_err(|e| Error::Network(e.to_string()))?
        {
            if stop.load(Ordering::Relaxed) {
                return Err(Failed::Stopped);
            }
            written += chunk.len() as u64;
            if written > meta.length {
                return Err(Error::Protocol("more bytes than announced".into()).into());
            }
            file.write_all(&chunk).await?;
            advance(token, 0, chunk.len() as u64);
        }
        if written != meta.length {
            return Err(Error::Network("the file came in part".into()).into());
        }
        file.flush().await?;
        let file = file.into_std().await;
        if let Ok(ms) = u64::try_from(meta.modified) {
            let _ = file.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(ms));
        }
        drop(file);
        nectarlink_core::mark_from_elsewhere(dest);
        Ok(())
    }
    .await;
    if result.is_err() && created {
        let _ = tokio::fs::remove_file(dest).await;
    }
    result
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

/// Where Open's copies wait for their app. Emptied when the app quits.
fn open_dir() -> PathBuf {
    core_host::host().data_dir.join("cache").join("phone-files")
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
                crate::transfers::open(&dest);
            }
            Err(failed) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
                if let Failed::Error(e) = failed {
                    tracing::debug!(error = %e, "can't bring a phone file over to open it");
                    show_message(why(&e));
                }
            }
        }
    });
}

/// Removes Open's copies and the files brought over to drag (when the app
/// quits; one still open in its app stays).
pub fn clean_up() {
    if let Some(host) = core_host::try_host() {
        let _ = std::fs::remove_dir_all(host.data_dir.join("cache").join("phone-files"));
        let _ = std::fs::remove_dir_all(drag_root_at(&host.data_dir));
    }
}
