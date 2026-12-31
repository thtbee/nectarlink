// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Bringing an item over ----

/// Whether `device` is only connected over the internet.
pub(crate) fn relayed(device: DeviceId) -> bool {
    core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| {
            s.device(&device)
                .is_some_and(|d| matches!(d.link, LinkState::Online { path: ConnectionPath::Relay, .. }))
        })
    })
}

/// Starts bringing tray item `key` over, so it can be dragged: when it's
/// pressed, or (`prefetch`) when the pointer rests on it, which brings only
/// small files, and none over Away mode.
pub fn prepare(key: &str, prefetch: bool) {
    let Some((device, item)) = state(|s| {
        let tray = s.tray.as_ref()?;
        let item = tray.photos.items.iter().chain(&tray.files.items).find(|i| i.key == key)?.clone();
        Some((tray.window.device, item))
    }) else {
        return;
    };
    if prefetch && (item.size == 0 || item.size > PREFETCH_MAX || relayed(device)) {
        return;
    }
    let Some((kind, id)) = parse_key(&item.key).map(|(k, id)| (k, id.to_owned())) else { return };
    let begun = state(|s| s.begin(device, &item, prefetch, Path::exists));
    changed();
    let Some((token, cancel)) = begun else { return };
    let Some(node) = core_host::node() else {
        finished(token, Err(why(&Error::Offline)));
        return;
    };
    match kind {
        Kind::Photo => fetch_photo(node, device, token, id, item.name),
        Kind::File => fetch_file(node, device, token, id, item.name, cancel),
        Kind::Shared => {}
    }
}

/// Stops bringing tray item `key` over.
pub fn cancel_item(key: &str) {
    let stopped = state(|s| {
        let device = s.tray.as_ref()?.window.device;
        let (token, _) = s.job_of(device, key)?;
        s.jobs.remove(&token)
    });
    if let Some(job) = stopped {
        cancel(vec![job]);
        changed();
    }
}

/// Cancels jobs taken off the list: a file's read stops, a photo's transfer
/// is cancelled (what arrives anyway is deleted, see [`photo_arrived`]).
pub(super) fn cancel(jobs: Vec<Job>) {
    let node = core_host::node();
    for job in jobs {
        job.cancel.notify_one();
        if let (Some(node), Some(transfer)) = (node.as_ref(), job.transfer.as_deref()) {
            node.cancel_transfer(transfer);
        }
    }
}

/// An item's own folder in the staging area: `<root>/<device>/<token>`.
pub(super) fn staging_dir(root: &Path, device: DeviceId, token: u64) -> PathBuf {
    root.join(device.to_string()).join(token.to_string())
}

pub(super) fn staging_root() -> PathBuf {
    staging_root_at(&core_host::host().data_dir)
}

pub(super) fn staging_root_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("mirror-drag")
}

/// Whether `path` is a file a mirror window offers to drag onto the PC: one
/// staged here for the drag, or one a phone just shared (its **Just shared**
/// tiles and chip), or one the phone's Files view brought over to drag
/// (#1389). The screen-edge drop (#754) leaves these alone, so a file
/// dragged out of a mirror window and let go over its pill isn't sent
/// straight back to the phone it came from.
#[cfg(windows)]
pub fn is_offered(path: &Path) -> bool {
    core_host::try_host().is_some_and(|host| {
        is_staged_under(&staging_root_at(&host.data_dir), path)
            || is_staged_under(&crate::phone_files::drag_root_at(&host.data_dir), path)
    }) || state(|s| s.is_shared(path))
}

/// `p` as paths are compared here. On Windows, without case and with either
/// slash, and a `\\?\` prefix is ignored, since a dropped path can come in any
/// of those spellings.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let s = if cfg!(windows) { s.replace('/', "\\").to_lowercase() } else { s.to_owned() };
    s.trim_end_matches(std::path::MAIN_SEPARATOR).to_owned()
}

/// Whether `path` is inside `root` (not `root` itself), compared as
/// [`path_key`] does.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn is_staged_under(root: &Path, path: &Path) -> bool {
    let (root, path) = (path_key(root), path_key(path));
    !root.is_empty()
        && path.len() > root.len() + 1
        && path.starts_with(&root)
        && path[root.len()..].starts_with(std::path::MAIN_SEPARATOR)
}

/// The name a staged file takes: the phone's, made safe for this PC, with
/// `ext` (the file's, as it came) when the phone's name has none.
pub(super) fn staged_name(name: &str, ext: Option<&str>) -> String {
    let safe = photos::safe_file_name(name);
    let safe = if safe.is_empty() { "file".to_owned() } else { safe };
    match ext.filter(|e| !e.is_empty()) {
        Some(ext) if Path::new(&safe).extension().is_none() => format!("{safe}.{ext}"),
        _ => safe,
    }
}

/// Puts `src` (a file the gallery or a transfer brought) in the item's
/// staging folder under its own name: moved when `take`, else linked or copied.
pub(super) fn stage(src: &Path, dir: &Path, name: &str, take: bool) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let dst = dir.join(staged_name(name, src.extension().and_then(|e| e.to_str())));
    let _ = std::fs::remove_file(&dst);
    if take {
        photos::move_or_copy(src, &dst)?;
    } else if std::fs::hard_link(src, &dst).is_err() {
        std::fs::copy(src, &dst)?;
    }
    Ok(dst)
}

/// Deletes a staged file and its folder, when it is one.
pub(super) fn remove_staged(root: &Path, path: &Path) {
    if let Some(dir) = path.parent().filter(|d| d.starts_with(root) && *d != root) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Job `token` ended; what came for a job no longer wanted is deleted.
fn finished(token: u64, result: Result<PathBuf, String>) {
    let staged = result.as_ref().ok().cloned();
    let wanted = state(|s| s.finish(token, result));
    if !wanted && let Some(path) = staged {
        remove_staged(&staging_root(), &path);
    }
    changed();
}

fn fetch_photo(node: Node, device: DeviceId, token: u64, id: String, name: String) {
    core_host::spawn(async move {
        // The gallery brought it over already: no need to ask again.
        let cached = {
            let id = id.clone();
            tokio::task::spawn_blocking(move || photos::cached_full(device, &id)).await.ok().flatten()
        };
        if let Some(src) = cached {
            let dir = staging_dir(&staging_root(), device, token);
            let staged = tokio::task::spawn_blocking(move || stage(&src, &dir, &name, false)).await;
            let result = match staged {
                Ok(Ok(path)) => Ok(path),
                _ => Err(not_kept()),
            };
            finished(token, result);
            return;
        }
        match node.fetch_photo(device, id).await {
            Ok(transfer) => {
                let (wanted, ended) = state(|s| {
                    let ended = s.ended.iter().any(|t| *t == transfer);
                    match s.jobs.get_mut(&token) {
                        Some(job) => {
                            job.transfer = Some(transfer.clone());
                            (true, ended)
                        }
                        None => (false, ended),
                    }
                });
                if ended {
                    finished(token, Err(why(&Error::Internal(String::new()))));
                    return;
                }
                // Cancelled while the phone answered.
                if !wanted {
                    node.cancel_transfer(&transfer);
                }
                // The transfer's end comes back as `photo_arrived` or `photo_failed`.
                photos::drag_requested(transfer, token);
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't fetch the photo to drag out");
                finished(token, Err(why(&e)));
            }
        }
    });
}

/// The photo job `token` asked for came (to `received`, in the folder for
/// received files): it moves to its staging folder, or goes when it's no
/// longer wanted.
pub(crate) fn photo_arrived(token: u64, received: PathBuf) {
    let job = state(|s| s.jobs.get(&token).map(|j| (j.device, j.name.clone())));
    core_host::spawn(async move {
        let Some((device, name)) = job else {
            let _ = tokio::fs::remove_file(&received).await;
            return;
        };
        let dir = staging_dir(&staging_root(), device, token);
        let staged = tokio::task::spawn_blocking(move || {
            let staged = stage(&received, &dir, &name, true);
            if staged.is_err() {
                let _ = std::fs::remove_file(&received);
            }
            staged
        })
        .await;
        match staged {
            Ok(Ok(path)) => finished(token, Ok(path)),
            _ => finished(token, Err(not_kept())),
        }
    });
}

/// The photo job `token` asked for didn't come.
pub(crate) fn photo_failed(token: u64) {
    finished(token, Err(why(&Error::Internal(String::new()))));
}

fn fetch_file(node: Node, device: DeviceId, token: u64, path: String, name: String, cancel: Arc<Notify>) {
    core_host::spawn(async move {
        let dir = staging_dir(&staging_root(), device, token);
        let dest = dir.join(staged_name(&name, None));
        match read_to_file(&node, device, path, &dir, &dest, token, &cancel).await {
            Ok(true) => finished(token, Ok(dest)),
            Ok(false) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't read the file to drag out");
                let _ = tokio::fs::remove_dir_all(&dir).await;
                finished(token, Err(why(&e)));
            }
        }
    });
}

/// Writes the phone's file `remote` to `dest` (through a partial file in
/// `dir`, so nothing reads it half-written): `false` when it was cancelled.
async fn read_to_file(
    node: &Node,
    device: DeviceId,
    remote: String,
    dir: &Path,
    dest: &Path,
    token: u64,
    cancel: &Notify,
) -> Result<bool, Error> {
    use tokio::io::AsyncWriteExt;

    let (meta, mut recv) = tokio::select! {
        opened = node.storage_read_stream(device, remote, 0, None) => opened?,
        _ = cancel.notified() => return Ok(false),
    };
    // Only resting the pointer on it brings just small files, whatever size
    // the phone listed.
    if meta.length > PREFETCH_MAX && state(|s| s.jobs.get(&token).is_some_and(|job| job.prefetch)) {
        return Err(Error::TooLarge);
    }
    tokio::fs::create_dir_all(dir).await?;
    let partial = dir.join(".partial");
    let mut file = tokio::fs::File::create(&partial).await?;
    let mut written = 0u64;
    progress(token, 0, meta.length);
    loop {
        let read = tokio::select! {
            read = tokio::time::timeout(STREAM_TIMEOUT, recv.read_chunk(STREAM_CHUNK)) => read,
            _ = cancel.notified() => return Ok(false),
        };
        let chunk = match read {
            Ok(chunk) => chunk.map_err(|e| Error::Network(e.to_string()))?,
            Err(_) => return Err(Error::Timeout),
        };
        let Some(chunk) = chunk else { break };
        written += chunk.len() as u64;
        if written > meta.length {
            return Err(Error::Protocol("more bytes than announced".into()));
        }
        file.write_all(&chunk).await?;
        progress(token, written, meta.length);
    }
    if written != meta.length {
        return Err(Error::Network("the file came in part".into()));
    }
    file.flush().await?;
    drop(file);
    // Before it's there to drag, as for any file the phone sends.
    nectarlink_core::mark_from_elsewhere(&partial);
    tokio::fs::rename(&partial, dest).await?;
    Ok(true)
}

pub(super) fn progress(token: u64, done: u64, total: u64) {
    if state(|s| s.progress(token, done, total, Instant::now())) {
        changed();
    }
}

// ---- Staging area upkeep ----

/// Deletes staged files older than `keep`, then the oldest beyond `budget`
/// bytes, except the item folders in `busy` (on their way).
pub(super) fn prune(root: &Path, now: SystemTime, keep: Duration, budget: u64, busy: &HashSet<PathBuf>) {
    let mut staged: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
    for device_dir in std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()) {
        for item_dir in std::fs::read_dir(&device_dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if busy.contains(&item_dir) {
                continue;
            }
            let files: Vec<std::fs::Metadata> = std::fs::read_dir(&item_dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .collect();
            let modified = files
                .iter()
                .filter_map(|m| m.modified().ok())
                .max()
                .or_else(|| std::fs::metadata(&item_dir).and_then(|m| m.modified()).ok())
                .unwrap_or(now);
            let size = files.iter().map(std::fs::Metadata::len).sum();
            staged.push((item_dir, modified, size));
        }
    }
    staged.sort_by_key(|&(_, modified, _)| std::cmp::Reverse(modified));
    let busy_size: u64 = busy.iter().map(|d| dir_size(d)).sum();
    let mut total = busy_size;
    for (dir, modified, size) in staged {
        let old = now.duration_since(modified).unwrap_or_default() > keep;
        if old || total + size > budget {
            let _ = std::fs::remove_dir_all(&dir);
        } else {
            total += size;
        }
    }
    for device_dir in std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()) {
        // Only an empty one goes.
        let _ = std::fs::remove_dir(device_dir);
    }
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Tidies the staging area off the Qt thread, sparing what's on its way.
pub(super) fn prune_soon() {
    let root = staging_root();
    let busy: HashSet<PathBuf> =
        state(|s| s.jobs.iter().map(|(t, j)| staging_dir(&root, j.device, *t)).collect());
    let _ = std::thread::Builder::new().name("mirror-drag-prune".into()).spawn(move || {
        prune(&root, SystemTime::now(), KEEP_STAGED, STAGED_BUDGET, &busy);
    });
}

/// Removes what drags left in `data_dir` (at start, before the core runs).
pub fn clean_up_at(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(staging_root_at(data_dir));
}

/// Removes what drags left (at quit).
pub fn clean_up() {
    clean_up_at(&core_host::host().data_dir);
}
