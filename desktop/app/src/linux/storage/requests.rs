// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

const DIR_CACHE_TTL: Duration = Duration::from_secs(3);
/// How often a file is saved at most while more processes that have it close it.
const SAVE_AGAIN_AFTER: Duration = Duration::from_secs(5);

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
    /// Who opened it.
    pub(super) who: Option<Program>,
    /// It was opened to read, whether or not to write as well.
    pub(super) reads: bool,
    /// Everything written goes after what's there.
    pub(super) appends: bool,
    /// The file was changed through this one: closing it saves the file.
    pub(super) wrote: bool,
    /// A close of it saved the file before. Each process that got it from its
    /// parent closes it as well.
    pub(super) flushed: bool,
    pub(super) read_cache_offset: u64,
    pub(super) read_cache_data: Vec<u8>,
}

/// A file's contents once it has been truncated or written to, for every
/// program that has it open: with one each, the last to close would save over
/// what the others wrote. Kept while one that changed it has it open.
#[derive(Debug)]
pub(super) struct Edit {
    pub(super) spool: Spool,
    /// It started from the phone's copy: no program is known to have all of it.
    from_phone: bool,
    /// The phone has no room for it, and a program that wrote it was told.
    pub(super) refused: bool,
    /// When the phone last got it.
    pub(super) saved_at: Option<Instant>,
    /// The version it was made from, if that can be told: another one there is kept.
    pub(super) base: Option<PhoneVersion>,
    /// Whose version that is.
    who: Option<Program>,
}

/// A file with writes the phone doesn't have.
pub(super) struct ToSave {
    pub(super) rel_path: String,
    pub(super) spool: PathBuf,
    pub(super) base: Option<PhoneVersion>,
}

impl OpenFileHandle {
    /// `want` bytes at `offset`, if the last read from the phone brought them all.
    fn read_before(&self, offset: u64, want: usize) -> Option<&[u8]> {
        let start = usize::try_from(offset.checked_sub(self.read_cache_offset)?).ok()?;
        self.read_cache_data.get(start..start.checked_add(want)?)
    }
}

pub(super) struct FuseState {
    pub(super) link: Arc<Link>,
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
    /// How much room the phone said each storage has, by the folder at the top it's in. An SD card
    /// is one of those.
    space: HashMap<String, StorageSpace>,
    pub(super) handles: HashMap<u64, OpenFileHandle>,
    /// The files being changed, by inode.
    pub(super) edits: HashMap<u64, Edit>,
    /// Goes up when what was read from the phone before may be old.
    changes: u64,
}

impl FuseState {
    pub(super) fn new(link: Link) -> Self {
        // SAFETY: `geteuid` and `getegid` are always safe.
        let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
        let mut ino_to_path = HashMap::new();
        let mut path_to_ino = HashMap::new();
        let mut meta_by_ino = HashMap::new();
        ino_to_path.insert(FUSE_ROOT_ID, String::new());
        path_to_ino.insert(String::new(), FUSE_ROOT_ID);
        meta_by_ino.insert(FUSE_ROOT_ID, InodeMeta { is_dir: true, size: 4096, modified_ms: 0 });
        Self {
            link: Arc::new(link),
            uid,
            gid,
            next_ino: 2,
            next_fh: 1,
            ino_to_path,
            path_to_ino,
            meta_by_ino,
            lookups: HashMap::new(),
            dir_cache: HashMap::new(),
            space: HashMap::new(),
            handles: HashMap::new(),
            edits: HashMap::new(),
            changes: 0,
        }
    }

    pub(super) fn invalidate_all(&mut self) {
        self.dir_cache.clear();
    }

    pub(super) fn invalidate_dir(&mut self, dir_rel: &str) {
        crate::storage::listing_changed(self.link.device, dir_rel);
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

    /// What the phone said about the room where `dir_rel` is.
    pub(super) fn note_space(&mut self, dir_rel: &str, space: Option<StorageSpace>) {
        let top = top_of(dir_rel).to_owned();
        match space {
            Some(space) => self.space.insert(top, space),
            None => self.space.remove(&top),
        };
    }

    /// The room where `ino` is, if the phone said so.
    pub(super) fn space_at(&self, ino: u64) -> Option<StorageSpace> {
        self.space.get(top_of(self.ino_to_path.get(&ino)?)).copied()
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
            self.drop_file(replaced);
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
            // If it can't be noted, a crash would leave it under its old name.
            if let Some(edit) = self.edits.get_mut(&ino).filter(|edit| edit.spool.unsaved()) {
                let _ = edit.spool.mark_unsaved(&self.link.phone, &new_path);
            }
            self.path_to_ino.insert(new_path, ino);
        }
        for handle in self.handles.values_mut() {
            if let Some(new_path) = moved(&handle.rel_path) {
                handle.rel_path = new_path;
            }
        }
    }

    /// Forgets a file that's gone: deleted, or replaced by a rename. Programs
    /// that have it open keep what they write to themselves.
    fn drop_file(&mut self, ino: u64) {
        self.ino_to_path.remove(&ino);
        self.meta_by_ino.remove(&ino);
        if let Some(edit) = self.edits.get_mut(&ino) {
            edit.spool.mark_saved();
        }
    }

    /// The version of `ino` its folder showed last.
    fn listed(&self, ino: u64) -> Option<PhoneVersion> {
        let meta = self.meta_by_ino.get(&ino).filter(|meta| !meta.is_dir)?;
        Some(PhoneVersion { size: meta.size, modified: meta.modified_ms.max(0) })
    }

    /// Notes for those who have the file `ino` open to read that it's empty, if it is: the
    /// kernel doesn't ask for any of it then.
    fn note_empty(&self, ino: u64) {
        let Some(version) = self.listed(ino).filter(|version| version.size == 0) else { return };
        let Some(rel_path) = self.ino_to_path.get(&ino).filter(|_| !self.edits.contains_key(&ino)) else {
            return;
        };
        let mut versions = lock(&self.link.versions);
        for handle in self.handles.values().filter(|handle| handle.nodeid == ino && handle.reads) {
            versions.seen(handle.who, rel_path, version);
        }
    }

    /// What `who`, writing all of the file `ino` anew, made it from.
    pub(super) fn base_of(&self, ino: u64, who: Option<Program>) -> Option<PhoneVersion> {
        let rel_path = self.ino_to_path.get(&ino)?;
        lock(&self.link.versions).base(who, rel_path, self.listed(ino))
    }

    /// `from_phone`: `spool` holds the phone's copy.
    pub(super) fn start_edit(
        &mut self,
        ino: u64,
        spool: Spool,
        from_phone: bool,
        base: Option<PhoneVersion>,
        who: Option<Program>,
    ) {
        if let Some(meta) = self.meta_by_ino.get_mut(&ino) {
            meta.size = spool.len;
        }
        self.changes += 1;
        self.edits.insert(ino, Edit { spool, from_phone, refused: false, saved_at: None, base, who });
    }

    /// `fh` emptied the file `ino`, which is being written here: from now on it's what that
    /// program has, not who began.
    pub(super) fn takes_over(&mut self, ino: u64, fh: u64) {
        let Some(who) = self.handles.get(&fh).filter(|handle| !handle.wrote).map(|handle| handle.who) else {
            return;
        };
        let base = self.base_of(ino, who);
        if let Some(edit) = self.edits.get_mut(&ino).filter(|edit| edit.who != who) {
            (edit.base, edit.who) = (base, who);
        }
    }

    /// Changes what's being written to `ino`, noted as unsaved before.
    pub(super) fn change<T>(
        &mut self,
        ino: u64,
        change: impl FnOnce(&mut Spool) -> std::io::Result<T>,
    ) -> Result<T, i32> {
        let Some(edit) = self.edits.get_mut(&ino) else {
            return Err(-libc::EBADF);
        };
        // A file that's gone has nothing to save.
        if let Some(rel_path) = self.ino_to_path.get(&ino) {
            edit.spool.mark_unsaved(&self.link.phone, rel_path).map_err(|e| io_errno(&e))?;
        }
        edit.refused = false;
        let changed = change(&mut edit.spool).map_err(|e| io_errno(&e))?;
        edit.from_phone &= edit.spool.len > 0;
        if let Some(meta) = self.meta_by_ino.get_mut(&ino) {
            meta.size = edit.spool.len;
        }
        Ok(changed)
    }

    /// Whether the first change through `fh` has to bring the phone's copy over.
    /// Not when unsaved changes are here, which this one adds to. When they are
    /// saved, the phone's copy may be newer than the one here.
    pub(super) fn needs_loading(&self, fh: u64) -> bool {
        let Some(handle) = self.handles.get(&fh) else { return false };
        let Some(edit) = self.edits.get(&handle.nodeid) else { return true };
        let live = self.ino_to_path.contains_key(&handle.nodeid);
        live && !handle.wrote && !edit.spool.unsaved()
    }

    /// The file `ino`, if it has writes to save. One that's gone (deleted, or
    /// replaced by a rename, while open) keeps them to itself.
    pub(super) fn unsaved(&self, ino: u64) -> Option<ToSave> {
        let edit = self.edits.get(&ino).filter(|edit| edit.spool.unsaved())?;
        let rel_path = self.ino_to_path.get(&ino)?;
        Some(ToSave { rel_path: rel_path.clone(), spool: edit.spool.path.clone(), base: edit.base })
    }

    /// Whether a close of `fh` can leave saving to a later one: the phone got the
    /// file moments ago through an earlier close, and the last one always saves.
    /// `for f in *; do md5sum "$f"; done > sums.txt` closes it once for each file.
    fn saves_later(&mut self, fh: u64) -> bool {
        let Some(handle) = self.handles.get_mut(&fh) else { return false };
        let again = std::mem::replace(&mut handle.flushed, true);
        let saved_at = self.edits.get(&handle.nodeid).and_then(|edit| edit.saved_at);
        again && saved_at.is_some_and(|at| at.elapsed() < SAVE_AGAIN_AFTER)
    }

    /// The phone has what was written to `ino`.
    pub(super) fn saved(&mut self, ino: u64, rel_path: &str, saved: &Saved) {
        if let Some(edit) = self.edits.get_mut(&ino) {
            let whole = !edit.from_phone;
            lock(&self.link.versions).saved(edit.who, rel_path, saved, whole);
            edit.spool.mark_saved();
            edit.saved_at = Some(Instant::now());
            if let Saved::There { version, .. } | Saved::Kept { version, .. } | Saved::Same(version) = saved {
                edit.base = Some(*version);
            }
        }
        self.invalidate_dir(parent_and_name(rel_path).0);
    }

    /// A program is told that saving `ino` failed with `err`. On a full phone
    /// that's the end of it for most files of a large copy: whoever copies files
    /// there has them, and a copy of each here would fill this PC instead
    /// ([`keeps_refused`]). What was changed in a file of the phone's is nowhere
    /// else, so that's still kept.
    pub(super) fn save_refused(&mut self, ino: u64, err: i32) {
        if let Some(edit) = self.edits.get_mut(&ino) {
            edit.refused = err == -libc::ENOSPC && !edit.from_phone;
            edit.saved_at = None;
        }
    }

    /// What closing `fh` has to save: its own changes, or anyone's when nobody
    /// else has the file open.
    fn unsaved_at_close(&self, fh: u64) -> Option<ToSave> {
        let handle = self.handles.get(&fh)?;
        let last = !self.handles.iter().any(|(other, h)| *other != fh && h.nodeid == handle.nodeid);
        if handle.wrote || last { self.unsaved(handle.nodeid) } else { None }
    }

    /// Forgets `fh`, and gives back the file's changes once nobody who made some
    /// has it open. Whoever still reads it gets the phone's copy again.
    fn close(&mut self, fh: u64) -> Option<Edit> {
        let ino = self.handles.remove(&fh)?.nodeid;
        if self.handles.values().any(|h| h.nodeid == ino && h.wrote) {
            return None;
        }
        let mut edit = self.edits.remove(&ino)?;
        self.forget_read(ino);
        if !self.ino_to_path.contains_key(&ino) {
            edit.spool.mark_saved();
        }
        Some(edit)
    }

    /// Drops what open files kept of the phone's copy of `ino`, which changed.
    pub(super) fn forget_read(&mut self, ino: u64) {
        self.changes += 1;
        for handle in self.handles.values_mut().filter(|h| h.nodeid == ino) {
            handle.read_cache_data = Vec::new();
        }
    }

    /// The size of a file with unsaved writes, which the phone doesn't know yet.
    pub(super) fn unsaved_len(&self, ino: u64) -> Option<u64> {
        self.edits.get(&ino).filter(|edit| edit.spool.unsaved()).map(|edit| edit.spool.len)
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

/// The folder at the top that `rel_path` is in, `""` for the top itself.
fn top_of(rel_path: &str) -> &str {
    rel_path.split('/').next().unwrap_or(rel_path)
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
    let link = &state.link;
    // This holds up the whole mount, so not for as long as a big folder takes.
    let (folder, _) = link.ask(End::Stopping, async {
        crate::storage::list_for_mount(&node, link.device, dir_rel, None).await.map_err(|e| storage_errno(&e))
    })?;
    state.note_space(dir_rel, folder.space);
    let shown = folder.entries.iter().filter(|entry| !crate::storage::in_trash(entry));
    let entries: Arc<Vec<StorageEntry>> = Arc::new(shown.cloned().collect());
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

/// Bytes of a file on the phone, and which version of it they're from.
fn read_remote_slice(
    link: &Link,
    rel_path: &str,
    offset: u64,
    size: usize,
) -> Result<(Vec<u8>, PhoneVersion), i32> {
    let Some(node) = core_host::node() else {
        return Err(-libc::ENOTCONN);
    };
    let max_len = size as u64;
    link.ask(End::Stopping, async {
        let (meta, mut recv) = node
            .storage_read_stream(link.device, rel_path, offset, Some(max_len))
            .await
            .map_err(|e| storage_errno(&e))?;
        let mut out = Vec::with_capacity(size.min(128 * 1024));
        while out.len() < size {
            let want = (size - out.len()).min(STREAM_READ_CHUNK_BYTES);
            match in_time(READ_TIMEOUT, recv.read_chunk(want)).await? {
                Some(chunk) if !chunk.is_empty() => out.extend_from_slice(&chunk),
                _ => break,
            }
        }
        all_arrived(out.len() as u64, meta.length)?;
        if out.len() > size {
            out.truncate(size);
        }
        Ok((out, PhoneVersion { size: meta.size, modified: meta.modified.max(0) }))
    })
}

/// How long a read waits for the next bytes. The phone's card, or the app behind
/// a folder picked there, can hang while the phone itself still answers.
pub(super) const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// What `read` brings from the phone, or an error when nothing comes within `limit`.
pub(super) async fn in_time<T, E>(
    limit: Duration,
    read: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, i32> {
    match tokio::time::timeout(limit, read).await {
        Ok(read) => read.map_err(|_| -libc::EIO),
        Err(_) => {
            tracing::debug!("the phone stopped in the middle of a read");
            Err(-libc::ETIMEDOUT)
        }
    }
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
        FUSE_STATFS => fuse_statfs(fuse_fd, state_arc, &hdr),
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

/// Says how much room there is where the asked file or folder is, as the phone said when it was
/// listed last. The phone isn't asked for this: `df` goes through every mount and would wait for it.
fn fuse_statfs(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader) {
    let space = lock(state_arc).space_at(hdr.nodeid);
    send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&statfs_of(space)));
}

/// `None`: a phone from before 0.1.9, or one that can't say. File managers refuse a copy that's
/// larger than what's free, so it's more than any phone has. One that's full says so itself.
pub(super) fn statfs_of(space: Option<StorageSpace>) -> FuseKStatfs {
    const BLOCK: u32 = 4096;
    const UNKNOWN: u64 = 1 << 50;
    let StorageSpace { free, total } = space.unwrap_or(StorageSpace { free: UNKNOWN, total: UNKNOWN });
    let (free, total) = (free / u64::from(BLOCK), total / u64::from(BLOCK));
    FuseKStatfs {
        blocks: total,
        bfree: free,
        bavail: free,
        files: 1_000_000,
        ffree: 900_000,
        bsize: BLOCK,
        namelen: 255,
        frsize: BLOCK,
        padding: 0,
        spare: [0; 6],
    }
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
            // Also asked by the kernel before a read, to see where the file ends.
            state.note_empty(hdr.nodeid);
            let out = state.attr_out(hdr.nodeid, &meta);
            send_fuse_reply(fuse_fd, hdr.unique, 0, as_bytes(&out));
        }
        Err(err) => send_fuse_reply(fuse_fd, hdr.unique, err, &[]),
    }
}

/// The open file a change of size was asked through (`ftruncate`), if any.
fn open_file(state: &FuseState, attr: &FuseSetAttrIn) -> Option<u64> {
    (attr.valid & FATTR_FH != 0 && state.handles.contains_key(&attr.fh)).then_some(attr.fh)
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
        let fh = open_file(&lock(state_arc), &setattr_in);
        let who = Program::of(hdr.pid);
        if let Err(err) = truncate_file(state_arc, hdr.nodeid, fh, who, &rel_path, setattr_in.size) {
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
    let (link, parent_rel, child_rel) = {
        let state = lock(state_arc);
        let Some(parent_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
            return;
        };
        let child_rel = join_rel_path(&parent_rel, dir_name);
        (Arc::clone(&state.link), parent_rel, child_rel)
    };
    let Some(node) = core_host::node() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTCONN, &[]);
        return;
    };
    let made = link.ask(End::Over, async {
        node.storage_mkdir(link.device, child_rel.as_str()).await.map_err(|e| storage_errno(&e))
    });
    if let Err(errno) = made {
        send_fuse_reply(fuse_fd, hdr.unique, errno, &[]);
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

/// Whether opening a file empties it.
pub(super) fn empties(open: &FuseOpenIn) -> bool {
    (open.flags as i32 & libc::O_TRUNC) != 0
}

/// Opens a file as a new handle, emptied at once with `O_TRUNC`.
fn fuse_open(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(open_in) = read_struct::<FuseOpenIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let who = Program::of(hdr.pid);
    let mut state = lock(state_arc);
    let Some(rel_path) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
        return;
    };
    let fh = state.next_fh;
    state.next_fh += 1;
    state.handles.insert(
        fh,
        OpenFileHandle {
            nodeid: hdr.nodeid,
            rel_path,
            who,
            reads: (open_in.flags as i32 & libc::O_ACCMODE) != libc::O_WRONLY,
            appends: (open_in.flags as i32 & libc::O_APPEND) != 0,
            wrote: false,
            flushed: false,
            read_cache_offset: 0,
            read_cache_data: Vec::new(),
        },
    );
    if !empties(&open_in) && state.listed(hdr.nodeid).is_some_and(|version| version.size == 0) {
        // A file that was made here just now has its date only in a new listing.
        let _ = refresh_inode_meta(&mut state, hdr.nodeid);
        state.note_empty(hdr.nodeid);
    }
    drop(state);
    if empties(&open_in)
        && let Err(err) = empty_for_writing(state_arc, hdr.nodeid, fh)
    {
        lock(state_arc).handles.remove(&fh);
        send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
        return;
    }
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
    if let Some(h) = state.handles.get(&read_in.fh) {
        if let Some(edit) = state.edits.get(&h.nodeid) {
            let read = edit.spool.read_at(offset, want);
            // What's saved of it later is this program's too.
            let mut versions = lock(&state.link.versions);
            match edit.base {
                Some(base) => versions.seen(h.who, &h.rel_path, base),
                None => versions.seen_unsaved(h.who, &h.rel_path),
            }
            drop(versions);
            drop(state);
            match read {
                Ok(slice) => send_fuse_reply(fuse_fd, hdr.unique, 0, &slice),
                Err(e) => send_fuse_reply(fuse_fd, hdr.unique, io_errno(&e), &[]),
            }
            return;
        }
        if let Some(slice) = h.read_before(offset, want).map(<[u8]>::to_vec) {
            drop(state);
            send_fuse_reply(fuse_fd, hdr.unique, 0, &slice);
            return;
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
    let (link, changes) = (Arc::clone(&state.link), state.changes);
    drop(state);

    let prefetch_len = want.max(256 * 1024);
    match read_remote_slice(&link, &rel_path, offset, prefetch_len) {
        Ok((data, version)) => {
            let ret_len = want.min(data.len());
            let ret_slice = data[..ret_len].to_vec();
            let mut state = lock(state_arc);
            // Not once a file was changed meanwhile: this may be what it was before.
            let changed = state.changes != changes;
            if let Some(h) = state.handles.get_mut(&read_in.fh) {
                if !changed {
                    h.read_cache_offset = offset;
                    h.read_cache_data = data;
                }
                lock(&link.versions).seen(h.who, &h.rel_path, version);
            }
            drop(state);
            send_fuse_reply(fuse_fd, hdr.unique, 0, &ret_slice);
        }
        Err(err) => {
            // Renamed between looking up its path and asking the phone: it has a new one.
            let path = lock(state_arc).handles.get(&read_in.fh).map(|h| h.rel_path.clone());
            if path.is_some_and(|path| path != rel_path) {
                return fuse_read(fuse_fd, state_arc, hdr, body);
            }
            send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
        }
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
    let who = Program::of(hdr.pid);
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
        let fh = state.next_fh;
        state.next_fh += 1;
        state.handles.insert(
            fh,
            OpenFileHandle {
                nodeid: ino,
                rel_path: child_rel,
                who,
                reads: false,
                appends: false,
                wrote: false,
                flushed: false,
                read_cache_offset: 0,
                read_cache_data: Vec::new(),
            },
        );
        // One that's being written here already is opened as it is.
        if !state.edits.contains_key(&ino) {
            drop(state);
            let emptied = empty_for_writing(state_arc, ino, fh);
            state = lock(state_arc);
            if let Err(err) = emptied {
                state.handles.remove(&fh);
                drop(state);
                send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
                return;
            }
        }
        state.looked_up(ino);
        let open_out = FuseOpenOut { fh, open_flags: 0, padding: 0 };
        let mut payload =
            Vec::with_capacity(std::mem::size_of::<FuseEntryOut>() + std::mem::size_of::<FuseOpenOut>());
        payload.extend_from_slice(as_bytes(&entry));
        payload.extend_from_slice(as_bytes(&open_out));
        send_fuse_reply(fuse_fd, hdr.unique, 0, &payload);
    } else {
        let link = Arc::clone(&state.link);
        state.invalidate_dir(&parent_rel);
        drop(state);
        let saved = link.new_spool().and_then(|empty| link.upload(&child_rel, &empty.path, None));
        let mut state = match saved {
            Ok(saved) => {
                let state = lock(state_arc);
                lock(&link.versions).saved(who, &child_rel, &saved, true);
                state
            }
            Err(err) => {
                send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
                return;
            }
        };
        state.looked_up(ino);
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
    let written = {
        let mut state = lock(state_arc);
        match state.handles.get(&write_in.fh).map(|h| h.nodeid) {
            Some(ino) => state.change(ino, |spool| spool.write_at(write_in.offset, write_bytes)),
            None => Err(-libc::EBADF),
        }
    };
    if let Err(err) = written {
        send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
        return;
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
    let (link, unsaved) = {
        let mut state = lock(state_arc);
        let handle = state.handles.get(&fh).map(|h| (h.nodeid, h.wrote));
        // Closing a file that was only read saves nothing: others may be in the
        // middle of writing it. An fsync is for the file, whoever wrote it.
        let ino = handle.filter(|(_, wrote)| *wrote || hdr.opcode == FUSE_FSYNC).map(|(ino, _)| ino);
        if hdr.opcode == FUSE_FLUSH && ino.is_some() && state.saves_later(fh) {
            drop(state);
            send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
            return;
        }
        let unsaved = ino.and_then(|ino| state.unsaved(ino).map(|file| (ino, file)));
        // A file deleted, or replaced by a rename, while open: its writes must
        // not bring it back or save over its replacement.
        if unsaved.is_none()
            && let Some(ino) = ino
            && let Some(edit) = state.edits.get_mut(&ino)
        {
            edit.spool.mark_saved();
        }
        (Arc::clone(&state.link), unsaved)
    };
    // Changes to one file are handled one at a time (`FuseMount::dispatch`), so
    // nothing writes to the spool while it uploads.
    if let Some((ino, file)) = unsaved {
        match link.upload(&file.rel_path, &file.spool, file.base) {
            Ok(saved) => lock(state_arc).saved(ino, &file.rel_path, &saved),
            Err(err) => {
                lock(state_arc).save_refused(ino, err);
                send_fuse_reply(fuse_fd, hdr.unique, err, &[]);
                return;
            }
        }
    }
    send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
}

/// Closes a file, saving what is still unsaved.
fn fuse_release(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(rel_in) = read_struct::<FuseReleaseIn>(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let (link, unsaved) = {
        let state = lock(state_arc);
        let refused = state.edits.get(&hdr.nodeid).is_some_and(|edit| edit.refused);
        (Arc::clone(&state.link), state.unsaved_at_close(rel_in.fh).filter(|_| !refused))
    };
    if let Some(file) = unsaved {
        // Nothing can receive an error by now: the file has been closed.
        match link.upload(&file.rel_path, &file.spool, file.base) {
            Ok(saved) => lock(state_arc).saved(hdr.nodeid, &file.rel_path, &saved),
            Err(err) => tracing::warn!(err, "couldn't save a file to the phone"),
        }
    }
    // Only now: until it's saved, or kept here, its writes are in there. While
    // another program that wrote to it has it open, that one saves them.
    let closed = lock(state_arc).close(rel_in.fh);
    if let Some(mut edit) = closed.filter(|edit| edit.spool.unsaved()) {
        if edit.refused && !keeps_refused(link.device, edit.spool.len) {
            edit.spool.mark_saved();
            tell_full(&link);
        } else {
            keep_here(vec![edit.spool]);
        }
    }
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

/// Whether answering a request reads a part of a file from the phone.
pub(super) fn reads_from_phone(state: &FuseState, hdr: &FuseInHeader, body: &[u8]) -> bool {
    if hdr.opcode != FUSE_READ {
        return false;
    }
    let Some(read) = read_struct::<FuseReadIn>(body) else { return false };
    !state.handles.get(&read.fh).is_some_and(|h| {
        state.edits.contains_key(&h.nodeid) || h.read_before(read.offset, read.size as usize).is_some()
    })
}

/// Whether answering a request copies a whole file from or to the phone.
pub(super) fn copies_a_file(state: &FuseState, hdr: &FuseInHeader, body: &[u8]) -> bool {
    match hdr.opcode {
        FUSE_FLUSH | FUSE_FSYNC | FUSE_RELEASE => state.unsaved(hdr.nodeid).is_some(),
        // The first write to an open file brings the phone's copy over.
        FUSE_WRITE => read_struct::<FuseWriteIn>(body).is_some_and(|w| state.needs_loading(w.fh)),
        FUSE_SETATTR => read_struct::<FuseSetAttrIn>(body).is_some_and(|attr| {
            if attr.valid & FATTR_SIZE == 0 {
                return false;
            }
            match open_file(state, &attr) {
                Some(fh) => attr.size > 0 && state.needs_loading(fh),
                // The phone's file itself, unless it's being written here.
                None => !state.edits.contains_key(&hdr.nodeid),
            }
        }),
        _ => false,
    }
}

/// The folder a request removes. That can take long: each photo of it in the phone's trash is
/// moved out of it first.
pub(super) fn removes_a_folder(state: &FuseState, hdr: &FuseInHeader, body: &[u8]) -> Option<u64> {
    if hdr.opcode != FUSE_RMDIR {
        return None;
    }
    // The kernel looked it up before it asks for this.
    paths_changed(state, hdr, body).first().and_then(|path| state.path_to_ino.get(path)).copied()
}

/// Deletes a file, or an empty folder, on the phone.
fn fuse_unlink_or_rmdir(fuse_fd: i32, state_arc: &Arc<Mutex<FuseState>>, hdr: &FuseInHeader, body: &[u8]) {
    let Some(child_name) = parse_cstr(body) else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::EINVAL, &[]);
        return;
    };
    let (link, parent_rel, child_rel) = {
        let state = lock(state_arc);
        let Some(parent_rel) = state.ino_to_path.get(&hdr.nodeid).cloned() else {
            send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOENT, &[]);
            return;
        };
        let child_rel = join_rel_path(&parent_rel, child_name);
        (Arc::clone(&state.link), parent_rel, child_rel)
    };
    let Some(node) = core_host::node() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTCONN, &[]);
        return;
    };
    if hdr.opcode == FUSE_RMDIR {
        // rmdir(2) may remove only an empty directory. `storage_delete`
        // recursively removes a folder and everything in it, so a plain
        // rmdir of a populated phone folder must stop here, not empty it.
        let removed = link.ask(End::Over, async {
            crate::storage::remove_folder(&node, link.device, &child_rel).await.map_err(|e| storage_errno(&e))
        });
        match removed {
            Ok(true) => {
                let mut state = lock(state_arc);
                state.invalidate_dir(&parent_rel);
                if let Some(ino) = state.path_to_ino.remove(&child_rel) {
                    state.drop_file(ino);
                }
                send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
            }
            Ok(false) => send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTEMPTY, &[]),
            Err(errno) => send_fuse_reply(fuse_fd, hdr.unique, errno, &[]),
        }
        return;
    }
    let who = Program::of(hdr.pid);
    let deleted = link.ask(End::Over, async {
        let deleted = crate::storage::delete(&node, link.device, &link.versions, who, &child_rel).await;
        deleted.map_err(|e| storage_errno(&e))
    });
    match deleted {
        Ok(None) => {}
        Ok(Some(kept)) => crate::storage::tell_phones_kept(link.device, &kept.of, &kept.path),
        Err(errno) => {
            send_fuse_reply(fuse_fd, hdr.unique, errno, &[]);
            return;
        }
    }
    let mut state = lock(state_arc);
    state.invalidate_dir(&parent_rel);
    if let Some(ino) = state.path_to_ino.remove(&child_rel) {
        state.drop_file(ino);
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
    let (link, old_parent, new_parent, old_rel, new_rel) = {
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
        (Arc::clone(&state.link), old_parent, new_parent, old_rel, new_rel)
    };
    let Some(node) = core_host::node() else {
        send_fuse_reply(fuse_fd, hdr.unique, -libc::ENOTCONN, &[]);
        return;
    };
    let who = Program::of(hdr.pid);
    let renamed = link.ask(End::Over, async {
        crate::storage::rename(&node, link.device, &link.versions, who, &old_rel, &new_rel, replace)
            .await
            .map_err(|e| storage_errno(&e))
    });
    let kept = match renamed {
        Ok(kept) => kept,
        Err(errno) => {
            send_fuse_reply(fuse_fd, hdr.unique, errno, &[]);
            return;
        }
    };
    if let Some(phones) = kept {
        crate::storage::tell_phones_kept(link.device, &new_rel, &phones);
    }
    let mut state = lock(state_arc);
    state.invalidate_dir(&old_parent);
    state.invalidate_dir(&new_parent);
    state.rename_path(&old_rel, &new_rel);
    send_fuse_reply(fuse_fd, hdr.unique, 0, &[]);
}
