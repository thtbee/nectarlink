// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::i18n::tr;

static STAGE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// A file being written through the mount, kept on disk until it's uploaded:
/// a phone holds videos larger than this PC's memory.
#[derive(Debug)]
pub(super) struct Spool {
    file: fs::File,
    pub(super) path: PathBuf,
    pub(super) len: u64,
}

impl Spool {
    pub(super) fn create(dir: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(dir)?;
        let seq = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("upload-{}-{seq}.tmp", std::process::id()));
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        Ok(Self { file, path, len: 0 })
    }

    pub(super) fn write_at(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.file.write_all_at(bytes, offset)?;
        self.len = self.len.max(offset.saturating_add(bytes.len() as u64));
        Ok(())
    }

    /// Up to `want` bytes at `offset`; fewer at the end of the file.
    pub(super) fn read_at(&self, offset: u64, want: usize) -> std::io::Result<Vec<u8>> {
        let want = (want as u64).min(self.len.saturating_sub(offset)) as usize;
        let mut out = vec![0; want];
        self.file.read_exact_at(&mut out, offset)?;
        Ok(out)
    }

    pub(super) fn set_len(&mut self, len: u64) -> std::io::Result<()> {
        self.file.set_len(len)?;
        self.len = len;
        Ok(())
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(super) fn new_spool() -> Result<Spool, i32> {
    Spool::create(&core_host::host().data_dir.join("fuse-stage")).map_err(|e| io_errno(&e))
}

pub(super) fn upload_file(device: DeviceId, rel_path: &str, source: &Path) -> Result<(), i32> {
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let rel_owned = rel_path.to_owned();
    let source = source.to_owned();
    let res = core_host::host()
        .runtime
        .block_on(async move { node.storage_write(device, &rel_owned, &source).await });
    res.map(|_| ()).map_err(|e| storage_errno(&e))
}

/// How long files with unsaved writes get to reach the phone when the mount
/// goes away.
const SAVE_AT_END: Duration = Duration::from_secs(10);

/// Saves a file that couldn't reach the phone in the folder for received files
/// and says so: its spool would be deleted with the last copy of what's in it.
pub(super) fn keep_here(device: DeviceId, rel_path: &str, spool: &Path) {
    let Some(host) = core_host::try_host() else { return };
    let (_, name) = parent_and_name(rel_path);
    let kept = match nectarlink_core::save_received(&core_host::downloads_dir(), name, spool) {
        Ok(kept) => kept,
        Err(error) => {
            tracing::error!(%error, "a file that couldn't reach the phone couldn't be kept here either");
            return;
        }
    };
    let phone = host.hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    let folder = core_host::folder_label(kept.parent().unwrap_or(&kept));
    crate::platform::toast::show(crate::platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: kept.to_string_lossy().into_owned(),
        title: tr!("Storage", "%1 couldn't be saved on %2", name, phone),
        body: tr!("Storage", "What you wrote is in %1 on this PC.", folder),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// A request from the kernel, kept until its file is free.
struct Request {
    hdr: FuseInHeader,
    body: Vec<u8>,
}

/// One phone's mounted folder: the connection to the kernel, what's known of
/// the phone's files, and the files being copied.
///
/// Requests are answered one at a time, except that one which copies a whole
/// file from or to the phone runs on a thread of its own, or the whole folder
/// would hang for as long. Changes to that file wait their turn behind it, and
/// so does renaming or deleting it, or a folder it's in.
pub(super) struct FuseMount {
    fd: OwnedFd,
    pub(super) state: Arc<Mutex<FuseState>>,
    /// Each file being copied (by inode), and what waits for it.
    copying: Mutex<HashMap<u64, VecDeque<Request>>>,
    /// A file is done.
    done: Condvar,
}

impl FuseMount {
    pub(super) fn new(fd: OwnedFd, state: Arc<Mutex<FuseState>>) -> Arc<Self> {
        Arc::new(Self { fd, state, copying: Mutex::default(), done: Condvar::new() })
    }

    /// Answers a request now, or has it answered in its turn. False when the
    /// kernel ended the session.
    pub(super) fn dispatch(self: &Arc<Self>, hdr: FuseInHeader, body: &[u8]) -> bool {
        let file = self
            .waits_for(&hdr, body, None)
            .or_else(|| copies_a_file(&lock(&self.state), &hdr, body).then_some(hdr.nodeid));
        match file {
            Some(file) => {
                self.queue(file, Request { hdr, body: body.to_vec() });
                true
            }
            None => handle_fuse_request(self.fd.as_raw_fd(), &self.state, hdr, body),
        }
    }

    /// The file being copied that a request has to wait for, other than `mine`.
    fn waits_for(&self, hdr: &FuseInHeader, body: &[u8], mine: Option<u64>) -> Option<u64> {
        let copying: Vec<u64> =
            lock(&self.copying).keys().copied().filter(|file| Some(*file) != mine).collect();
        if copying.is_empty() {
            return None;
        }
        match hdr.opcode {
            FUSE_WRITE | FUSE_FLUSH | FUSE_FSYNC | FUSE_RELEASE | FUSE_SETATTR => {
                copying.into_iter().find(|file| *file == hdr.nodeid)
            }
            FUSE_UNLINK | FUSE_RMDIR | FUSE_RENAME | FUSE_RENAME2 => {
                let state = lock(&self.state);
                let changed = paths_changed(&state, hdr, body);
                copying.into_iter().find(|file| {
                    state.ino_to_path.get(file).is_some_and(|path| {
                        changed.iter().any(|dir| {
                            path.strip_prefix(dir.as_str())
                                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                        })
                    })
                })
            }
            _ => None,
        }
    }

    fn queue(self: &Arc<Self>, file: u64, request: Request) {
        {
            let mut copying = lock(&self.copying);
            if let Some(waiting) = copying.get_mut(&file) {
                waiting.push_back(request);
                return;
            }
            copying.insert(file, VecDeque::from([request]));
        }
        let mount = Arc::clone(self);
        let started =
            std::thread::Builder::new().name("storage-fuse-file".into()).spawn(move || mount.work_off(file));
        if started.is_err() {
            self.work_off(file);
        }
    }

    /// Answers what waits for `file`, in order, until nothing does.
    fn work_off(self: &Arc<Self>, file: u64) {
        loop {
            let next = {
                let mut copying = lock(&self.copying);
                let next = copying.get_mut(&file).and_then(VecDeque::pop_front);
                if next.is_none() {
                    copying.remove(&file);
                    self.done.notify_all();
                }
                next
            };
            let Some(request) = next else { return };
            // A folder's rename may have another file in it to wait for.
            if let Some(other) = self.waits_for(&request.hdr, &request.body, Some(file)) {
                self.queue(other, request);
                continue;
            }
            handle_fuse_request(self.fd.as_raw_fd(), &self.state, request.hdr, &request.body);
        }
    }

    /// The mount is gone: gives what isn't saved yet [`SAVE_AT_END`] to reach
    /// the phone, and keeps the rest on this PC.
    pub(super) fn finish(&self) {
        let deadline = Instant::now() + SAVE_AT_END;
        let left = || deadline.saturating_duration_since(Instant::now());
        let still_copying: HashSet<u64> = {
            let mut copying = lock(&self.copying);
            while !copying.is_empty() && !left().is_zero() {
                copying = self.done.wait_timeout(copying, left()).unwrap_or_else(|e| e.into_inner()).0;
            }
            copying.keys().copied().collect()
        };
        let (device, unsaved) = {
            let mut state = lock(&self.state);
            // One still on its way when the time is up counts as not saved.
            for handle in state.handles.values_mut() {
                handle.dirty |= handle.spool.is_some() && still_copying.contains(&handle.nodeid);
            }
            let unsaved: Vec<_> = state.handles.keys().filter_map(|fh| state.unsaved(*fh)).collect();
            (state.device, unsaved)
        };
        for (rel_path, spool) in unsaved {
            if left().is_zero() || upload_within(device, &rel_path, &spool, left()).is_err() {
                keep_here(device, &rel_path, &spool);
            }
        }
        lock(&self.state).handles.clear();
    }
}

fn upload_within(device: DeviceId, rel_path: &str, source: &Path, limit: Duration) -> Result<(), i32> {
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    core_host::host().runtime.block_on(async move {
        match tokio::time::timeout(limit, node.storage_write(device, rel_path, source)).await {
            Ok(result) => result.map(|_| ()).map_err(|e| storage_errno(&e)),
            Err(_) => Err(-libc::ETIMEDOUT),
        }
    })
}

/// The phone's copy of a file, on disk. A failed read is an error rather than an
/// empty file, which an upload would then save over the real one.
fn download_to_spool(device: DeviceId, rel_path: &str) -> Result<Spool, i32> {
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let mut spool = new_spool()?;
    let rel_owned = rel_path.to_owned();
    core_host::host().runtime.block_on(async {
        let (meta, mut recv) =
            node.storage_read_stream(device, &rel_owned, 0, None).await.map_err(|e| storage_errno(&e))?;
        loop {
            match recv.read_chunk(STREAM_READ_CHUNK_BYTES).await {
                Ok(Some(chunk)) if chunk.is_empty() => {}
                Ok(Some(chunk)) => spool.write_at(spool.len, &chunk).map_err(|e| io_errno(&e))?,
                Ok(None) => return all_arrived(spool.len, meta.length),
                Err(_) => return Err(-libc::EIO),
            }
        }
    })?;
    Ok(spool)
}

/// Gives an open file its spool, starting from the phone's copy, before the first
/// change that keeps what's already there.
pub(super) fn load_for_writing(state_arc: &Arc<Mutex<FuseState>>, fh: u64) -> Result<(), i32> {
    let (device, rel_path) = {
        let state = lock(state_arc);
        let Some(h) = state.handles.get(&fh) else {
            return Err(-libc::EBADF);
        };
        if h.spool.is_some() {
            return Ok(());
        }
        (state.device, h.rel_path.clone())
    };
    // Never trust the cached size here: the phone can fill an empty file after
    // the listing was taken. Starting empty then would save over those bytes.
    let spool = download_to_spool(device, &rel_path)?;
    let mut state = lock(state_arc);
    let Some(h) = state.handles.get_mut(&fh) else {
        return Err(-libc::EBADF);
    };
    h.spool = Some(spool);
    Ok(())
}

/// Resizes `ino`'s open handles or, with none open, the phone's file itself.
pub(super) fn truncate_file(
    state_arc: &Arc<Mutex<FuseState>>,
    ino: u64,
    rel_path: &str,
    size: u64,
) -> Result<(), i32> {
    let (device, handles) = {
        let state = lock(state_arc);
        let handles: Vec<u64> =
            state.handles.iter().filter(|(_, h)| h.nodeid == ino).map(|(fh, _)| *fh).collect();
        (state.device, handles)
    };
    if handles.is_empty() {
        let mut spool = if size == 0 { new_spool()? } else { download_to_spool(device, rel_path)? };
        spool.set_len(size).map_err(|e| io_errno(&e))?;
        upload_file(device, rel_path, &spool.path)?;
        let (parent_rel, _) = parent_and_name(rel_path);
        lock(state_arc).invalidate_dir(parent_rel);
        return Ok(());
    }
    for fh in handles {
        if size == 0 {
            let spool = new_spool()?;
            if let Some(h) = lock(state_arc).handles.get_mut(&fh) {
                h.spool = Some(spool);
            }
        } else {
            load_for_writing(state_arc, fh)?;
        }
        if let Some(h) = lock(state_arc).handles.get_mut(&fh)
            && let Some(spool) = h.spool.as_mut()
        {
            spool.set_len(size).map_err(|e| io_errno(&e))?;
            h.dirty = true;
        }
    }
    Ok(())
}
