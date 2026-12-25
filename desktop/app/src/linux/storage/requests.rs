// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

const DIR_CACHE_TTL: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub(super) struct InodeMeta {
    pub(super) is_dir: bool,
    pub(super) size: u64,
    pub(super) modified_ms: i64,
}

#[derive(Debug)]
pub(super) struct OpenFileHandle {
    pub(super) nodeid: u64,
    pub(super) rel_path: String,
    pub(super) dirty: bool,
    /// The file's contents once it has been truncated or written to.
    pub(super) spool: Option<Spool>,
    pub(super) read_cache_offset: u64,
    pub(super) read_cache_data: Vec<u8>,
}

pub(super) struct FuseState {
    pub(super) device: DeviceId,
    uid: u32,
    gid: u32,
    next_ino: u64,
    next_fh: u64,
    pub(super) ino_to_path: HashMap<u64, String>,
    pub(super) path_to_ino: HashMap<String, u64>,
    meta_by_ino: HashMap<u64, InodeMeta>,
    /// How often the kernel was given each inode; it's dropped once the kernel
    /// has forgotten it as often.
    lookups: HashMap<u64, u64>,
    dir_cache: HashMap<String, (Instant, Arc<Vec<StorageEntry>>)>,
    pub(super) handles: HashMap<u64, OpenFileHandle>,
}

impl FuseState {
    pub(super) fn new(device: DeviceId) -> Self {
        // SAFETY: `geteuid` and `getegid` are always safe.
        let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
        let mut ino_to_path = HashMap::new();
        let mut path_to_ino = HashMap::new();
        let mut meta_by_ino = HashMap::new();
        ino_to_path.insert(FUSE_ROOT_ID, String::new());
        path_to_ino.insert(String::new(), FUSE_ROOT_ID);
        meta_by_ino.insert(FUSE_ROOT_ID, InodeMeta { is_dir: true, size: 4096, modified_ms: 0 });
        Self {
            device,
            uid,
            gid,
            next_ino: 2,
            next_fh: 1,
            ino_to_path,
            path_to_ino,
            meta_by_ino,
            lookups: HashMap::new(),
            dir_cache: HashMap::new(),
            handles: HashMap::new(),
        }
    }

    pub(super) fn invalidate_all(&mut self) {
        self.dir_cache.clear();
    }

    pub(super) fn invalidate_dir(&mut self, dir_rel: &str) {
        self.dir_cache.remove(dir_rel);
    }

    /// The kernel was given `ino` in an answer.
    pub(super) fn looked_up(&mut self, ino: u64) {
        if ino != FUSE_ROOT_ID {
            *self.lookups.entry(ino).or_default() += 1;
        }
    }

    /// The kernel dropped `count` of the times it was given `ino`.
    pub(super) fn forget(&mut self, ino: u64, count: u64) {
        let Some(left) = self.lookups.get_mut(&ino) else { return };
        *left = left.saturating_sub(count);
        if *left > 0 {
            return;
        }
        self.lookups.remove(&ino);
        self.meta_by_ino.remove(&ino);
        if let Some(path) = self.ino_to_path.remove(&ino)
            && self.path_to_ino.get(&path) == Some(&ino)
        {
            self.path_to_ino.remove(&path);
        }
    }

    pub(super) fn cache_dir(&mut self, dir_rel: &str, entries: Arc<Vec<StorageEntry>>) {
        self.dir_cache.retain(|_, (fetched_at, _)| fetched_at.elapsed() < DIR_CACHE_TTL);
        self.dir_cache.insert(dir_rel.to_owned(), (Instant::now(), entries));
    }

    pub(super) fn intern_path(&mut self, rel_path: &str, meta: InodeMeta) -> u64 {
        let ino = if let Some(&existing) = self.path_to_ino.get(rel_path) {
            existing
        } else {
            let id = self.next_ino;
            self.next_ino += 1;
            self.path_to_ino.insert(rel_path.to_owned(), id);
            self.ino_to_path.insert(id, rel_path.to_owned());
            id
        };
        self.meta_by_ino.insert(ino, meta);
        ino
    }

    /// Moves a renamed file or folder, and everything under it, to its new path,
    /// so open files and paths the kernel still holds keep working.
    pub(super) fn rename_path(&mut self, old_rel: &str, new_rel: &str) {
        if let Some(replaced) = self.path_to_ino.remove(new_rel) {
            self.ino_to_path.remove(&replaced);
            self.meta_by_ino.remove(&replaced);
        }
        let moved = |path: &str| {
            let rest = path.strip_prefix(old_rel)?;
            (rest.is_empty() || rest.starts_with('/')).then(|| format!("{new_rel}{rest}"))
        };
        let renames: Vec<(String, u64, String)> = self
            .path_to_ino
            .iter()
            .filter_map(|(path, ino)| moved(path).map(|new_path| (path.clone(), *ino, new_path)))
            .collect();
        for (path, ino, new_path) in renames {
            self.path_to_ino.remove(&path);
            self.ino_to_path.insert(ino, new_path.clone());
            self.path_to_ino.insert(new_path, ino);
        }
        for handle in self.handles.values_mut() {
            if let Some(new_path) = moved(&handle.rel_path) {
                handle.rel_path = new_path;
            }
        }
    }

    /// The place on the phone and the spool of handle `fh`, if it has writes
    /// to save. A file that's gone (deleted, or replaced by a rename, while
    /// open) keeps them to itself.
    pub(super) fn unsaved(&self, fh: u64) -> Option<(String, PathBuf)> {
        let handle = self.handles.get(&fh).filter(|h| h.dirty)?;
        let spool = handle.spool.as_ref().filter(|_| self.ino_to_path.contains_key(&handle.nodeid))?;
        Some((handle.rel_path.clone(), spool.path.clone()))
    }

    /// The size of a file with unsaved writes, which the phone doesn't know yet.
    pub(super) fn unsaved_len(&self, ino: u64) -> Option<u64> {
        self.handles
            .values()
            .filter(|h| h.nodeid == ino && h.dirty)
            .find_map(|h| h.spool.as_ref().map(|spool| spool.len))
    }

    fn build_attr(&self, ino: u64, meta: &InodeMeta) -> FuseAttr {
        let (sec, nsec) = if meta.modified_ms > 0 {
            let ms = meta.modified_ms as u64;
            (ms / 1000, ((ms % 1000) * 1_000_000) as u32)
        } else {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            (now.as_secs(), now.subsec_nanos())
        };
        let (mode, nlink, size) = if meta.is_dir {
            (libc::S_IFDIR | 0o755, 2, 4096)
        } else {
            (libc::S_IFREG | 0o644, 1, meta.size)
        };
        FuseAttr {
            ino,
            size,
            blocks: size.div_ceil(512),
            atime: sec,
            mtime: sec,
            ctime: sec,
            atimensec: nsec,
            mtimensec: nsec,
            ctimensec: nsec,
            mode,
            nlink,
            uid: self.uid,
            gid: self.gid,
            rdev: 0,
            blksize: 4096,
            padding: 0,
        }
    }

    fn entry_out(&self, ino: u64, meta: &InodeMeta) -> FuseEntryOut {
        FuseEntryOut {
            nodeid: ino,
            generation: 1,
            entry_valid: 2,
            attr_valid: 2,
            entry_valid_nsec: 0,
            attr_valid_nsec: 0,
            attr: self.build_attr(ino, meta),
        }
    }

    fn attr_out(&self, ino: u64, meta: &InodeMeta) -> FuseAttrOut {
        FuseAttrOut { attr_valid: 2, attr_valid_nsec: 0, dummy: 0, attr: self.build_attr(ino, meta) }
    }
}

fn join_rel_path(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") }
}

pub(super) fn parent_and_name(rel_path: &str) -> (&str, &str) {
    match rel_path.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", rel_path),
    }
}

fn fetch_dir_entries(state: &mut FuseState, dir_rel: &str) -> Result<Arc<Vec<StorageEntry>>, i32> {
    if let Some((fetched_at, entries)) = state.dir_cache.get(dir_rel)
        && fetched_at.elapsed() < DIR_CACHE_TTL
    {
        return Ok(entries.clone());
    }
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let device = state.device;
    let rel_owned = dir_rel.to_owned();
    let entries = core_host::host()
        .runtime
        .block_on(async move { node.storage_list(device, &rel_owned).await })
        .map_err(|e| storage_errno(&e))?;
    let entries = Arc::new(entries);
    state.cache_dir(dir_rel, entries.clone());
    Ok(entries)
}

fn refresh_inode_meta(state: &mut FuseState, ino: u64) -> Result<InodeMeta, i32> {
    if ino == FUSE_ROOT_ID {
        return Ok(InodeMeta { is_dir: true, size: 4096, modified_ms: 0 });
    }
    let Some(rel_path) = state.ino_to_path.get(&ino).cloned() else {
        return Err(-libc::ENOENT);
    };
    let (parent_rel, file_name) = parent_and_name(&rel_path);
    if let Ok(entries) = fetch_dir_entries(state, parent_rel)
        && let Some(found) = find_named(&entries, file_name)
    {
        let size = state.unsaved_len(ino).unwrap_or(found.size);
        let meta = InodeMeta { is_dir: found.is_dir, size, modified_ms: found.modified };
        state.meta_by_ino.insert(ino, meta.clone());
        return Ok(meta);
    }
    state.meta_by_ino.get(&ino).cloned().ok_or(-libc::ENOENT)
}

fn read_remote_slice(device: DeviceId, rel_path: &str, offset: u64, size: usize) -> Result<Vec<u8>, i32> {
    if size == 0 {
        return Ok(Vec::new());
    }
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let rel_owned = rel_path.to_owned();
    let max_len = size as u64;
    core_host::host().runtime.block_on(async move {
        let (meta, mut recv) = node
            .storage_read_stream(device, &rel_owned, offset, Some(max_len))
            .await
            .map_err(|e| storage_errno(&e))?;
        let mut out = Vec::with_capacity(size.min(128 * 1024));
        while out.len() < size {
            let want = (size - out.len()).min(STREAM_READ_CHUNK_BYTES);
            match recv.read_chunk(want).await {
                Ok(Some(chunk)) => {
                    if chunk.is_empty() {
                        break;
                    }
                    out.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(_) => return Err(-libc::EIO),
            }
        }
        all_arrived(out.len() as u64, meta.length)?;
        if out.len() > size {
            out.truncate(size);
        }
        Ok(out)
    })
}

/// Whether a read brought what the phone said it would. A phone from before
/// 0.1.8 ends one that broke off like a whole one, and the part must neither
/// pass for the file here nor be saved over it.
pub(super) fn all_arrived(got: u64, promised: u64) -> Result<(), i32> {
    if got < promised {
        tracing::debug!(got, promised, "a read from the phone broke off");
        return Err(-libc::EIO);
    }
    Ok(())
}

pub(super) fn io_errno(error: &std::io::Error) -> i32 {
    -error.raw_os_error().unwrap_or(libc::EIO)
}

/// The errno a failed phone request reports to the file manager, so "the
/// phone is offline" and "the phone refused" don't both read as an I/O error.
/// Logs only the kind of failure, never a path or file name.
pub(super) fn storage_errno(error: &nectarlink_core::Error) -> i32 {
    use nectarlink_core::Error;
    let (errno, kind) = match error {
        Error::Offline | Error::NotPaired => (libc::ENOTCONN, "offline"),
        Error::Denied | Error::Declined | Error::PhoneAway => (libc::EACCES, "denied"),
        Error::NotFound => (libc::ENOENT, "not found"),
        Error::Timeout => (libc::ETIMEDOUT, "timed out"),
        Error::Unsupported => (libc::EOPNOTSUPP, "unsupported"),
        Error::TooLarge => (libc::EFBIG, "too large"),
        Error::NoSpace => (libc::ENOSPC, "no space"),
        Error::Io(e) => (e.raw_os_error().unwrap_or(libc::EIO), "i/o"),
        _ => (libc::EIO, "other"),
    };
    tracing::debug!(errno, kind, "phone storage request failed");
    -errno
}

pub(super) fn handle_fuse_request(
    fuse_fd: i32,
    state_arc: &Arc<Mutex<FuseState>>,
    hdr: FuseInHeader,
    body: &[u8],
) -> bool {
    match hdr.opcode {
        FUSE_INIT => fuse_init(fuse_fd, &hdr, body),
        FUSE_DESTROY => {
            send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
            return false;
        }
        // No reply for these.
        FUSE_FORGET => {
            if let Some(forget) = read_struct::<FuseForgetIn>(body) {
                lock(state_arc).forget(hdr.nodeid, forget.nlookup);
            }
        }
        FUSE_BATCH_FORGET => fuse_batch_forget(state_arc, body),
        FUSE_ACCESS | FUSE_FSYNCDIR | FUSE_RELEASEDIR => {
            send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
        }
        FUSE_STATFS => fuse_statfs(fuse_fd, &hdr),
        FUSE_LOOKUP => fuse_lookup(fuse_fd, state_arc, &hdr, body),
        FUSE_GETATTR => fuse_getattr(fuse_fd, state_arc, &hdr),
        FUSE_SETATTR => fuse_setattr(fuse_fd, state_arc, &hdr, body),
        FUSE_OPENDIR => fuse_opendir(fuse_fd, state_arc, &hdr),
        FUSE_READDIR => fuse_readdir(fuse_fd, state_arc, &hdr, body),
        FUSE_OPEN => fuse_open(fuse_fd, state_arc, &hdr, body),
        FUSE_READ => fuse_read(fuse_fd, state_arc, &hdr, body),
        FUSE_CREATE | FUSE_MKNOD => fuse_create_or_mknod(fuse_fd, state_arc, &hdr, body),
        FUSE_WRITE => fuse_write(fuse_fd, state_arc, &hdr, body),
        FUSE_FLUSH | FUSE_FSYNC => fuse_flush_or_fsync(fuse_fd, state_arc, &hdr, body),
        FUSE_RELEASE => fuse_release(fuse_fd, state_arc, &hdr, body),
        FUSE_MKDIR => fuse_mkdir(fuse_fd, state_arc, &hdr, body),
        FUSE_UNLINK | FUSE_RMDIR => fuse_unlink_or_rmdir(fuse_fd, state_arc, &hdr, body),
        FUSE_RENAME | FUSE_RENAME2 => fuse_rename(fuse_fd, state_arc, &hdr, body),
        _ => {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOSYS, &[]);
        }
    }
    true
}

// ---- Session

/// Agrees the protocol version and limits with the kernel.
fn fuse_init(fuse_fd: i32, hdr: &FuseInHeader, body: &[u8]) {
    let Some(init_in) = read_struct::<FuseInitIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let reply = FuseInitOut {
        major: FUSE_KERNEL_VERSION,
        minor: init_in.minor.min(FUSE_KERNEL_MINOR_VERSION),
        max_readahead: init_in.max_readahead.max(128 * 1024),
        flags: (init_in.flags & (FUSE_ASYNC_READ | FUSE_BIG_WRITES | FUSE_ATOMIC_O_TRUNC)),
        max_background: 16,
        congestion_threshold: 12,
        max_write: 128 * 1024,
        time_gran: 1_000_000_000,
        unused: [0; 9],
    };
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&reply));
}

/// Reports fixed, roomy file system sizes: the phone's own free space isn't asked.
fn fuse_statfs(fuse_fd: i32, hdr: &FuseInHeader) {
    let kstat = FuseKStatfs {
        blocks: 16 * 1024 * 1024,
        bfree: 8 * 1024 * 1024,
        bavail: 8 * 1024 * 1024,
        files: 1_000_000,
        ffree: 900_000,
        bsize: 4096,
        namelen: 255,
        frsize: 4096,
        padding: 0,
        spare: [0; 6],
    };
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&kstat));
}

// ---- Names and attributes

fn fuse_batch_forget(state_arc: &Arc<Mutex<FuseState>>, body: &[u8]) {
    let Some(batch) = read_struct::<FuseBatchForgetIn>(body) else { return };
    let mut state = lock(state_arc);
    let each = std::mem::size_of::<FuseForgetOne>();
    for one in body[std::mem::size_of::<FuseBatchForgetIn>()..].chunks_exact(each).take(batch.count as usize)
    {
        if let Some(one) = read_struct::<FuseForgetOne>(one) {
            state.forget(one.nodeid, one.nlookup);
        }
    }
}

/// Finds a name in a folder, asking the phone for the folder's listing.
fn fuse_lookup(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(child_name) = parse_cstr(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    let mut state = lock(state_arc);
    let Some(parent_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    let entries = match fetch_dir_entries(&mut state, &parent_rel) {
        Ok(e) => e,
        Err(err) => {
            send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
            return;
        }
    };
    // A name the phone takes for one it has is that file, under an inode of its
    // own: a rename that only changes the case still reaches the phone.
    let child_rel = join_rel_path(&parent_rel, child_name);
    if let Some(found) = find_named(&entries, child_name) {
        let mut meta = InodeMeta { is_dir: found.is_dir, size: found.size, modified_ms: found.modified };
        if let Some(&ino) = state.path_to_ino.get(&child_rel)
            && let Some(len) = state.unsaved_len(ino)
        {
            meta.size = len;
        }
        let ino = state.intern_path(&child_rel, meta.clone());
        state.looked_up(ino);
        let out = state.entry_out(ino, &meta);
        send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
    } else if let Some(&ino) = state.path_to_ino.get(&child_rel)
        && state.handles.values().any(|h| h.nodeid == ino)
        && let Some(meta) = state.meta_by_ino.get(&ino).cloned()
    {
        state.looked_up(ino);
        let out = state.entry_out(ino, &meta);
        send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
    } else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
    }
}

/// A file's or folder's attributes, refreshed from its folder's listing.
fn fuse_getattr(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader) {
    let mut state = lock(state_arc);
    match refresh_inode_meta(&mut state, hdr.nodeid) {
        Ok(meta) => {
            let out = state.attr_out(hdr.nodeid, &meta);
            send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
        }
        Err(err) => send_fuse_reply(fuse_fd, hdr.unique, err, &[]),
    }
}

/// Changes a file's attributes: only its size is kept, the rest is answered as is.
fn fuse_setattr(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(setattr_in) = read_struct::<FuseSetAttrIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let Some(rel_path) = lock(state_arc).ino_to_path.get(&hdr.nodeid).cloned() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    if (setattr_in.valid & FATTR_SIZE) != 0 {
        if let Err(err) = truncate_file(state_arc, hdr.nodeid, &rel_path, setattr_in.size) {
            send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
            return;
        }
        if let Some(meta) = lock(state_arc).meta_by_ino.get_mut(&hdr.nodeid) {
            meta.size = setattr_in.size;
        }
    }
    let state = lock(state_arc);
    let meta = state.meta_by_ino.get(&hdr.nodeid).cloned().unwrap_or(InodeMeta {
        is_dir: false,
        size: 0,
        modified_ms: 0,
    });
    let out = state.attr_out(hdr.nodeid, &meta);
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
}

// ---- Folders

/// Opens a folder: a new handle number, with nothing kept for it.
fn fuse_opendir(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader) {
    let mut state = lock(state_arc);
    if !state.ino_to_path.contains_key(&hdr.nodeid) {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    }
    let fh = state.next_fh;
    state.next_fh += 1;
    let out = FuseOpenOut { fh, open_flags: 0, padding: 0 };
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
}

/// Lists a folder, from the phone or its cached listing.
fn fuse_readdir(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(read_in) = read_struct::<FuseReadIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let mut state = lock(state_arc);
    let Some(dir_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    let entries = match fetch_dir_entries(&mut state, &dir_rel) {
        Ok(e) => e,
        Err(err) => {
            send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
            return;
        }
    };
    let mut dirents: Vec<(u64, u32, String)> = Vec::with_capacity(entries.len() + 2);
    dirents.push((hdr.nodeid, DT_DIR, ".".into()));
    let parent_ino = state.path_to_ino.get(parent_and_name(&dir_rel).0).copied();
    dirents.push((parent_ino.unwrap_or(FUSE_ROOT_ID), DT_DIR, "..".into()));
    for entry in entries.iter() {
        let name = entry.name.trim_matches('/');
        if name.is_empty() || name == "." || name == ".." || name.contains('/') {
            continue;
        }
        let child_rel = join_rel_path(&dir_rel, name);
        // Only a number for the listing: a name gets an inode when it's looked
        // up, which is also what the kernel later forgets.
        let ino = state.path_to_ino.get(&child_rel).copied().unwrap_or(FUSE_UNKNOWN_INO);
        let dt = if entry.is_dir { DT_DIR } else { DT_REG };
        dirents.push((ino, dt, name.to_owned()));
    }
    let packed = pack_fuse_dirents(&dirents, read_in.offset, read_in.size as usize);
    send_fuse_reply(fuse_fd, hdr.unique, 0, &packed);
}

/// Makes a folder on the phone.
fn fuse_mkdir(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let name_offset = std::mem::size_of::<FuseMkdirIn>();
    if body.len() <= name_offset {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    }
    let Some(dir_name) = parse_cstr(&body[name_offset..]) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let (dev, parent_rel, child_rel) = {
        let state = lock(state_arc);
        let Some(parent_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
            return;
        };
        let child_rel = join_rel_path(&parent_rel, dir_name);
        (state.device, parent_rel, child_rel)
    };
    let Some(node) = core_host::node() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTCONN, &[]);
        return;
    };
    let child_clone = child_rel.clone();
    let res = core_host::host().runtime.block_on(async move { node.storage_mkdir(dev, &child_clone).await });
    if let Err(e) = res {
        send_fuse_reply(fuse_fd, hdr.unique, storage_errno(&e), &[]);
        return;
    }
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let mut state = lock(state_arc);
    state.invalidate_dir(&parent_rel);
    let meta = InodeMeta { is_dir: true, size: 4096, modified_ms: now_ms };
    let ino = state.intern_path(&child_rel, meta.clone());
    state.looked_up(ino);
    let entry = state.entry_out(ino, &meta);
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&entry));
}

// ---- Files and their handles

/// Opens a file as a new handle, emptied at once with `O_TRUNC`.
fn fuse_open(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(open_in) = read_struct::<FuseOpenIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let mut state = lock(state_arc);
    let Some(rel_path) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    let truncate = (open_in.flags as i32 & libc::O_TRUNC) != 0;
    if truncate && let Some(meta) = state.meta_by_ino.get_mut(&hdr.nodeid) {
        meta.size = 0;
    }
    let spool = if truncate {
        match new_spool() {
            Ok(spool) => Some(spool),
            Err(err) => {
                send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
                return;
            }
        }
    } else {
        None
    };
    let fh = state.next_fh;
    state.next_fh += 1;
    state.handles.insert(
        fh,
        OpenFileHandle {
            nodeid: hdr.nodeid,
            rel_path,
            dirty: truncate,
            spool,
            read_cache_offset: 0,
            read_cache_data: Vec::new(),
        },
    );
    let out = FuseOpenOut { fh, open_flags: 0, padding: 0 };
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
}

/// Reads from an open file: its spool, its read cache, or the phone.
fn fuse_read(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(read_in) = read_struct::<FuseReadIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let want = read_in.size as usize;
    let offset = read_in.offset;
    let state = lock(state_arc);
    let device = state.device;
    if let Some(h) = state.handles.get(&read_in.fh) {
        if let Some(spool) = &h.spool {
            let read = spool.read_at(offset, want);
            drop(state);
            match read {
                Ok(slice) => send_fuse_reply(fuse_fd, hdr.unique, 0, &slice),
                Err(e) => send_fuse_reply(fuse_fd, hdr.unique, io_errno(&e), &[]),
            }
            return;
        }
        if offset >= h.read_cache_offset {
            let rel_off = (offset - h.read_cache_offset) as usize;
            if rel_off + want <= h.read_cache_data.len() {
                let slice = h.read_cache_data[rel_off..rel_off + want].to_vec();
                drop(state);
                send_fuse_reply(fuse_fd, hdr.unique, 0, &slice);
                return;
            }
        }
    }
    let Some(rel_path) = state
        .handles
        .get(&read_in.fh)
        .map(|h| h.rel_path.clone())
        .or_else(|| state.ino_to_path.get(&hdr.nodeid).cloned())
    else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    drop(state);

    let prefetch_len = want.max(256 * 1024);
    match read_remote_slice(device, &rel_path, offset, prefetch_len) {
        Ok(data) => {
            let ret_len = want.min(data.len());
            let ret_slice = data[..ret_len].to_vec();
            let mut state = lock(state_arc);
            if let Some(h) = state.handles.get_mut(&read_in.fh) {
                h.read_cache_offset = offset;
                h.read_cache_data = data;
            }
            drop(state);
            send_fuse_reply(fuse_fd, hdr.unique, 0, &ret_slice);
        }
        Err(err) => send_fuse_reply(fuse_fd, hdr.unique, err, &[]),
    }
}

/// Creates a file: open, with an empty spool (CREATE), or saved empty on the phone (MKNOD).
fn fuse_create_or_mknod(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let (name_offset, is_create) = if hdr.opcode == FUSE_CREATE {
        (std::mem::size_of::<FuseCreateIn>(), true)
    } else {
        (std::mem::size_of::<FuseMknodIn>(), false)
    };
    if body.len() <= name_offset {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    }
    let Some(child_name) = parse_cstr(&body[name_offset..]) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let mut state = lock(state_arc);
    let Some(parent_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    let child_rel = join_rel_path(&parent_rel, child_name);
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let meta = InodeMeta { is_dir: false, size: 0, modified_ms: now_ms };
    let ino = state.intern_path(&child_rel, meta.clone());
    let entry = state.entry_out(ino, &meta);

    if is_create {
        let spool = match new_spool() {
            Ok(spool) => spool,
            Err(err) => {
                send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
                return;
            }
        };
        let fh = state.next_fh;
        state.next_fh += 1;
        state.handles.insert(
            fh,
            OpenFileHandle {
                nodeid: ino,
                rel_path: child_rel,
                dirty: true,
                spool: Some(spool),
                read_cache_offset: 0,
                read_cache_data: Vec::new(),
            },
        );
        state.looked_up(ino);
        let open_out = FuseOpenOut { fh, open_flags: 0, padding: 0 };
        let mut payload =
            Vec::with_capacity(std::mem::size_of::<FuseEntryOut>() + std::mem::size_of::<FuseOpenOut>());
        payload.extend_from_slice(as_bytes(&entry));
        payload.extend_from_slice(as_bytes(&open_out));
        send_fuse_reply(fuse_fd, hdr.unique, 0, &payload);
    } else {
        let dev = state.device;
        state.invalidate_dir(&parent_rel);
        drop(state);
        let saved = new_spool().and_then(|empty| upload_file(dev, &child_rel, &empty.path));
        if let Err(err) = saved {
            send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
            return;
        }
        lock(state_arc).looked_up(ino);
        send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&entry));
    }
}

/// Writes to an open file's spool, loading the phone's copy first.
fn fuse_write(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(write_in) = read_struct::<FuseWriteIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let data_offset = std::mem::size_of::<FuseWriteIn>();
    let write_len = write_in.size as usize;
    if body.len() < data_offset + write_len {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    }
    let write_bytes = &body[data_offset..data_offset + write_len];

    if let Err(err) = load_for_writing(state_arc, write_in.fh) {
        send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
        return;
    }
    let mut state = lock(state_arc);
    let Some(h) = state.handles.get_mut(&write_in.fh) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EBADF, &[]);
        return;
    };
    let Some(spool) = h.spool.as_mut() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EBADF, &[]);
        return;
    };
    if let Err(e) = spool.write_at(write_in.offset, write_bytes) {
        send_fuse_reply(fuse_fd, hdr.unique, io_errno(&e), &[]);
        return;
    }
    let new_len = spool.len;
    h.dirty = true;
    let ino = h.nodeid;
    if let Some(meta) = state.meta_by_ino.get_mut(&ino) {
        meta.size = new_len;
    }
    let out = FuseWriteOut { size: write_in.size, padding: 0 };
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
}

/// Saves an open file's unsaved writes to the phone.
fn fuse_flush_or_fsync(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let fh = if hdr.opcode == FUSE_FLUSH {
        read_struct::<FuseFlushIn>(body).map(|f| f.fh)
    } else {
        read_struct::<FuseFsyncIn>(body).map(|f| f.fh)
    };
    let Some(fh) = fh else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let mut state = lock(state_arc);
    let dev = state.device;
    let live = state.handles.get(&fh).is_some_and(|h| state.ino_to_path.contains_key(&h.nodeid));
    let pending = state.handles.get_mut(&fh).and_then(|h| {
        let path = h.spool.as_ref().filter(|_| h.dirty)?.path.clone();
        h.dirty = false;
        // A file deleted, or replaced by a rename, while open: its
        // writes must not bring it back or save over its replacement.
        live.then(|| (dev, h.rel_path.clone(), path))
    });
    drop(state);
    // Changes to one file are handled one at a time (`FuseMount::dispatch`), so
    // nothing writes to the spool while it uploads.
    if let Some((dev, rel_path, path)) = pending {
        if let Err(err) = upload_file(dev, &rel_path, &path) {
            let mut st = lock(state_arc);
            if let Some(h) = st.handles.get_mut(&fh) {
                h.dirty = true;
            }
            send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
            return;
        }
        let (parent_rel, _) = parent_and_name(&rel_path);
        lock(state_arc).invalidate_dir(parent_rel);
    }
    send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
}

/// Closes a file, saving what is still unsaved.
fn fuse_release(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(rel_in) = read_struct::<FuseReleaseIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let unsaved = {
        let state = lock(state_arc);
        state.unsaved(rel_in.fh).map(|(rel_path, spool)| (state.device, rel_path, spool))
    };
    if let Some((dev, rel_path, spool)) = unsaved {
        // Nothing can receive an error by now: the file has been closed.
        if let Err(err) = upload_file(dev, &rel_path, &spool) {
            tracing::warn!(err, "couldn't save a file to the phone");
            keep_here(dev, &rel_path, &spool);
        }
        let (parent_rel, _) = parent_and_name(&rel_path);
        lock(state_arc).invalidate_dir(parent_rel);
    }
    // Only now: until it's saved, its writes are in this handle.
    lock(state_arc).handles.remove(&rel_in.fh);
    send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
}

// ---- Deleting and renaming

/// The paths a delete or a rename is about, for [`FuseMount::dispatch`].
pub(super) fn paths_changed(state: &FuseState, hdr: &FuseInHeader, body: &[u8]) -> Vec<String> {
    let in_folder =
        |ino: u64, name: &str| state.ino_to_path.get(&ino).map(|folder| join_rel_path(folder, name));
    let (newdir, names) = match hdr.opcode {
        FUSE_UNLINK | FUSE_RMDIR => {
            return parse_cstr(body).and_then(|name| in_folder(hdr.nodeid, name)).into_iter().collect();
        }
        FUSE_RENAME => match read_struct::<FuseRenameIn>(body) {
            Some(r) => (r.newdir, std::mem::size_of::<FuseRenameIn>()),
            None => return Vec::new(),
        },
        FUSE_RENAME2 => match read_struct::<FuseRename2In>(body) {
            Some(r) => (r.newdir, std::mem::size_of::<FuseRename2In>()),
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let Some((old, new)) = parse_two_cstrs(&body[names..]) else { return Vec::new() };
    in_folder(hdr.nodeid, old).into_iter().chain(in_folder(newdir, new)).collect()
}

/// Whether answering a request copies a whole file from or to the phone.
pub(super) fn copies_a_file(state: &FuseState, hdr: &FuseInHeader, body: &[u8]) -> bool {
    match hdr.opcode {
        FUSE_FLUSH => read_struct::<FuseFlushIn>(body).is_some_and(|f| state.unsaved(f.fh).is_some()),
        FUSE_FSYNC => read_struct::<FuseFsyncIn>(body).is_some_and(|f| state.unsaved(f.fh).is_some()),
        FUSE_RELEASE => read_struct::<FuseReleaseIn>(body).is_some_and(|f| state.unsaved(f.fh).is_some()),
        // The first write to an open file brings the phone's copy over.
        FUSE_WRITE => read_struct::<FuseWriteIn>(body)
            .is_some_and(|w| state.handles.get(&w.fh).is_some_and(|h| h.spool.is_none())),
        FUSE_SETATTR => read_struct::<FuseSetAttrIn>(body).is_some_and(|attr| {
            if attr.valid & FATTR_SIZE == 0 {
                return false;
            }
            let mut open = state.handles.values().filter(|h| h.nodeid == hdr.nodeid).peekable();
            open.peek().is_none() || (attr.size > 0 && open.any(|h| h.spool.is_none()))
        }),
        _ => false,
    }
}

/// Deletes a file, or an empty folder, on the phone.
fn fuse_unlink_or_rmdir(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(child_name) = parse_cstr(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let (dev, parent_rel, child_rel) = {
        let state = lock(state_arc);
        let Some(parent_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
            return;
        };
        let child_rel = join_rel_path(&parent_rel, child_name);
        (state.device, parent_rel, child_rel)
    };
    let Some(node) = core_host::node() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTCONN, &[]);
        return;
    };
    if hdr.opcode == FUSE_RMDIR {
        // rmdir(2) may remove only an empty directory. `storage_delete`
        // recursively removes a folder and everything in it, so a plain
        // rmdir of a populated phone folder must stop here, not empty it.
        let list_node = node.clone();
        let list_path = child_rel.clone();
        let listed =
            core_host::host().runtime.block_on(async move { list_node.storage_list(dev, &list_path).await });
        match listed {
            Ok(entries) if !entries.is_empty() => {
                send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTEMPTY, &[]);
                return;
            }
            Ok(_) => {}
            Err(e) => {
                send_fuse_reply(fuse_fd, hdr.unique, storage_errno(&e), &[]);
                return;
            }
        }
    }
    let child_clone = child_rel.clone();
    let folder = hdr.opcode == FUSE_RMDIR;
    let res = core_host::host().runtime.block_on(async move {
        if folder {
            // The phone checks it's still empty, with what it doesn't list too.
            node.storage_remove_empty_folder(dev, &child_clone).await
        } else {
            node.storage_delete(dev, &child_clone, true).await
        }
    });
    if let Err(e) = res {
        // What's in the way isn't listed, or came just now.
        let still_there = folder && matches!(e, nectarlink_core::Error::Protocol(_));
        let errno = if still_there { -libc::ENOTEMPTY } else { storage_errno(&e) };
        send_fuse_reply(fuse_fd, hdr.unique, errno, &[]);
        return;
    }
    let mut state = lock(state_arc);
    state.invalidate_dir(&parent_rel);
    if let Some(ino) = state.path_to_ino.remove(&child_rel) {
        state.ino_to_path.remove(&ino);
        state.meta_by_ino.remove(&ino);
    }
    send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
}

/// Renames or moves a file or folder on the phone.
fn fuse_rename(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let (newdir, names_offset, flags) = if hdr.opcode == FUSE_RENAME {
        let Some(r) = read_struct::<FuseRenameIn>(body) else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
            return;
        };
        (r.newdir, std::mem::size_of::<FuseRenameIn>(), 0)
    } else {
        let Some(r) = read_struct::<FuseRename2In>(body) else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
            return;
        };
        (r.newdir, std::mem::size_of::<FuseRename2In>(), r.flags)
    };
    // Swapping two names (RENAME_EXCHANGE) or leaving a whiteout isn't
    // something the phone can do.
    if flags & !RENAME_NOREPLACE != 0 {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    }
    // A plain rename replaces a file at the new name, as on a disk: a
    // safe save (QSaveFile, KeePassXC) ends with one (#948).
    let replace = flags & RENAME_NOREPLACE == 0;
    if body.len() <= names_offset {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    }
    let Some((old_name, new_name)) = parse_two_cstrs(&body[names_offset..]) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let (dev, old_parent, new_parent, old_rel, new_rel) = {
        let mut state = lock(state_arc);
        let Some(old_parent) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
            return;
        };
        let Some(new_parent) = state.ino_to_path.get(&newdir).cloned() else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
            return;
        };
        let old_rel = join_rel_path(&old_parent, old_name);
        let new_rel = join_rel_path(&new_parent, new_name);
        if !replace && old_rel != new_rel {
            // The phone refuses either way; this says why (EEXIST).
            state.invalidate_dir(&new_parent);
            match fetch_dir_entries(&mut state, &new_parent) {
                Ok(entries)
                    if find_named(&entries, new_name).is_some_and(|there| {
                        // Not in its own way: only its letter case changes.
                        old_parent != new_parent || name_key(&there.name) != name_key(old_name)
                    }) =>
                {
                    send_fuse_reply(fuse_fd, hdr.unique, -libc::EEXIST, &[]);
                    return;
                }
                Ok(_) => {}
                Err(err) => {
                    send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
                    return;
                }
            }
        }
        (state.device, old_parent, new_parent, old_rel, new_rel)
    };
    let Some(node) = core_host::node() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTCONN, &[]);
        return;
    };
    let old_clone = old_rel.clone();
    let new_clone = new_rel.clone();
    let res = core_host::host()
        .runtime
        .block_on(async move { node.storage_rename(dev, &old_clone, &new_clone, replace).await });
    if let Err(e) = res {
        send_fuse_reply(fuse_fd, hdr.unique, storage_errno(&e), &[]);
        return;
    }
    let mut state = lock(state_arc);
    state.invalidate_dir(&old_parent);
    state.invalidate_dir(&new_parent);
    state.rename_path(&old_rel, &new_rel);
    send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
}
