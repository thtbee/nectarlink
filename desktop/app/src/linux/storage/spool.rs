// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

static STAGE_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) const SPOOL_EXT: &str = "tmp";
/// Beside a spool with something in it that the phone doesn't have: whose it is.
const UNSAVED_EXT: &str = "name";
/// Beside a spool the phone has all of. One with neither mark counts as unsaved.
pub(super) const SAVED_EXT: &str = "saved";

pub(super) fn beside(spool: &Path, ext: &str) -> PathBuf {
    spool.with_extension(ext)
}

/// Removes a spool, and its marks after it: alone, they mean nothing.
pub(super) fn remove_spool(path: &Path) {
    let _ = fs::remove_file(path);
    for ext in [UNSAVED_EXT, SAVED_EXT] {
        let _ = fs::remove_file(beside(path, ext));
    }
}

/// Whose a spool's contents are: the phone's name, and the file's path on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Noted {
    pub(super) phone: String,
    pub(super) rel_path: String,
}

impl Noted {
    pub(super) fn name(&self) -> String {
        parent_and_name(&self.rel_path).1.to_owned()
    }

    pub(super) fn read(spool: &Path) -> Option<Self> {
        let text = fs::read(beside(spool, UNSAVED_EXT)).ok()?;
        let text = String::from_utf8_lossy(&text);
        let (phone, rel_path) = text.split_once('\n').unwrap_or_default();
        Some(Self { phone: phone.to_owned(), rel_path: rel_path.to_owned() })
    }

    /// Whole or not at all: a crash can't leave half a name.
    fn write(&self, spool: &Path) -> std::io::Result<()> {
        let new = beside(spool, "new");
        fs::write(&new, format!("{}\n{}", self.phone.replace('\n', " "), self.rel_path))
            .and_then(|()| fs::rename(&new, beside(spool, UNSAVED_EXT)))
            .inspect_err(|_| {
                let _ = fs::remove_file(&new);
            })
    }
}

/// A file being written through the mount, kept on disk until it's uploaded:
/// a phone holds videos larger than this PC's memory.
///
/// A mark beside it says whether the phone has what's in it, so that after a
/// crash the next start knows which ones to keep (`kept.rs`).
#[derive(Debug)]
pub(super) struct Spool {
    file: fs::File,
    pub(super) path: PathBuf,
    pub(super) len: u64,
    /// Whose it is, while the phone doesn't have what's in it.
    noted: Option<Noted>,
}

impl Spool {
    /// An empty one, with nothing in it that has to be saved.
    pub(super) fn create(dir: &Path) -> std::io::Result<Self> {
        let new_file = |path: &Path| {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)
        };
        fs::create_dir_all(dir)?;
        loop {
            let seq = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("upload-{}-{seq}.{SPOOL_EXT}", std::process::id()));
            // One an earlier run left, with the same process ID.
            if path.exists() || beside(&path, UNSAVED_EXT).exists() {
                continue;
            }
            // The mark first: a spool without one is taken for unsaved.
            fs::write(beside(&path, SAVED_EXT), "")?;
            match new_file(&path) {
                Ok(file) => return Ok(Self { file, path, len: 0, noted: None }),
                Err(error) => {
                    let _ = fs::remove_file(beside(&path, SAVED_EXT));
                    return Err(error);
                }
            }
        }
    }

    pub(super) fn noted(&self) -> Option<&Noted> {
        self.noted.as_ref()
    }

    /// Whether it has something in it that the phone doesn't.
    pub(super) fn unsaved(&self) -> bool {
        self.noted.is_some()
    }

    /// Call before a change: if the app ends after it, the next start finds what
    /// was written, and under which name. An error means the change can't be taken.
    pub(super) fn mark_unsaved(&mut self, phone: &str, rel_path: &str) -> std::io::Result<()> {
        if self.noted.as_ref().is_some_and(|noted| noted.rel_path == rel_path) {
            return Ok(());
        }
        let noted = Noted { phone: phone.to_owned(), rel_path: rel_path.to_owned() };
        noted.write(&self.path)?;
        let _ = fs::remove_file(beside(&self.path, SAVED_EXT));
        self.noted = Some(noted);
        Ok(())
    }

    /// The phone has it all, or nobody wants it anymore.
    pub(super) fn mark_saved(&mut self) {
        if self.noted.take().is_some() && fs::write(beside(&self.path, SAVED_EXT), "").is_ok() {
            let _ = fs::remove_file(beside(&self.path, UNSAVED_EXT));
        }
    }

    /// Its file was moved to where the user finds it.
    pub(super) fn moved_away(mut self) {
        // Dropping it takes the marks.
        self.noted = None;
    }

    pub(super) fn write_at(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        if let Err(error) = self.file.write_all_at(bytes, offset) {
            // A full disk can take a part, which isn't in the file as far as anyone was told.
            let _ = self.file.set_len(self.len);
            return Err(error);
        }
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
        if self.unsaved() {
            tracing::warn!("a file the phone doesn't have waits for the next start");
            return;
        }
        remove_spool(&self.path);
    }
}

/// Has a spool and its mark survive a power cut.
fn sync_spool(path: &Path) -> std::io::Result<()> {
    fs::File::open(path)?.sync_all()?;
    fs::File::open(beside(path, UNSAVED_EXT))?.sync_all()?;
    fs::File::open(path.parent().unwrap_or(Path::new(".")))?.sync_all()
}

/// How far the end of a mount has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum End {
    NotYet,
    /// Nothing waits for the phone anymore, except files on their way to it.
    Stopping,
    /// Those don't either: they stay on this PC.
    Over,
}

/// Ends the waits for the phone when a mount goes away.
#[derive(Debug)]
pub(super) struct Ending(tokio::sync::watch::Sender<End>);

impl Default for Ending {
    fn default() -> Self {
        Self(tokio::sync::watch::Sender::new(End::NotYet))
    }
}

impl Ending {
    fn reach(&self, end: End) {
        self.0.send_if_modified(|now| {
            let later = end > *now;
            if later {
                *now = end;
            }
            later
        });
    }

    async fn reached(&self, end: End) {
        let _ = self.0.subscribe().wait_for(|now| *now >= end).await;
    }
}

/// A save still going after this is put on this PC's disk for good, in case the
/// power goes before it's done.
const SYNC_AFTER: Duration = Duration::from_secs(2);

/// The way to one phone: what a mount's requests ask it goes through here.
#[derive(Debug)]
pub(super) struct Link {
    pub(super) device: DeviceId,
    /// The phone's name, for the files it doesn't get.
    pub(super) phone: String,
    /// The folder for [`Spool`]s.
    stage: PathBuf,
    /// Which versions of the phone's files were read and saved here.
    pub(super) versions: Arc<Mutex<Versions>>,
    ending: Ending,
}

impl Link {
    pub(super) fn new(device: DeviceId, phone: String, stage: PathBuf) -> Self {
        Self { device, phone, stage, versions: Arc::default(), ending: Ending::default() }
    }

    pub(super) fn reach(&self, end: End) {
        self.ending.reach(end);
    }

    /// What the phone answers `request`, or ENOTCONN once the mount's end is at `end`.
    pub(super) fn ask<T>(
        &self,
        end: End,
        request: impl std::future::Future<Output = Result<T, i32>>,
    ) -> Result<T, i32> {
        core_host::host().runtime.block_on(async {
            tokio::select! {
                biased;
                () = self.ending.reached(end) => Err(-libc::ENOTCONN),
                answer = request => answer,
            }
        })
    }

    pub(super) fn new_spool(&self) -> Result<Spool, i32> {
        Spool::create(&self.stage).map_err(|e| io_errno(&e))
    }

    /// Saves `source` as `rel_path` on the phone, and keeps the phone's file beside it if
    /// that isn't what it was made from (`base`). The mount's end leaves it time
    /// ([`time_to_save`]).
    pub(super) fn upload(
        &self,
        rel_path: &str,
        source: &Path,
        base: Option<PhoneVersion>,
    ) -> Result<Saved, i32> {
        let Some(node) = core_host::node() else {
            return Err(-libc::ENOTCONN);
        };
        let saved = self.ask(End::Over, async {
            let saving = crate::storage::save(&node, self.device, rel_path, source, base);
            tokio::pin!(saving);
            let saved = tokio::select! {
                saved = &mut saving => saved,
                () = tokio::time::sleep(SYNC_AFTER) => {
                    let source = source.to_owned();
                    drop(tokio::task::spawn_blocking(move || sync_spool(&source)));
                    saving.await
                }
            };
            saved.map_err(|e| storage_errno(&e))
        })?;
        crate::storage::tell_saved(self.device, rel_path, &saved);
        Ok(saved)
    }

    /// The phone's copy of a file, on disk, and which version it is. A failed read is an error rather than
    /// an empty file, which an upload would then save over the real one.
    fn download(&self, rel_path: &str) -> Result<(Spool, PhoneVersion), i32> {
        let Some(node) = core_host::node() else {
            return Err(-libc::ENOTCONN);
        };
        let mut spool = self.new_spool()?;
        let version = self.ask(End::Stopping, fetch_into(&node, self.device, rel_path, &mut spool))?;
        Ok((spool, version))
    }
}

/// How long a program that opens a file waits for a phone that went away in the middle of
/// it. The kernel holds the program meanwhile, and a file manager that hangs is worse than
/// an error.
const PHONE_BACK_WITHIN: Duration = Duration::from_secs(10);

/// Brings the phone's file `rel_path` into `spool`, an empty one, and says which version it is.
pub(super) async fn fetch_into(
    node: &nectarlink_core::Node,
    device: DeviceId,
    rel_path: &str,
    spool: &mut Spool,
) -> Result<PhoneVersion, i32> {
    // The spool reads and writes at offsets, so it doesn't mind where this handle is.
    let file = spool.file.try_clone().map_err(|e| io_errno(&e))?;
    let options = StorageFetchOptions::new(PHONE_BACK_WITHIN);
    let fetched = node
        .storage_fetch(device, rel_path, tokio::fs::File::from_std(file), spool.path.clone(), options)
        .await
        .map_err(|e| storage_errno(&e))?;
    let StorageVersion { size, modified } = fetched.version;
    spool.len = size;
    Ok(PhoneVersion { size, modified: modified.max(0) })
}

/// How long files with unsaved writes get to reach the phone when the mount
/// goes away.
const SAVE_AT_END: Duration = Duration::from_secs(10);
/// The same while the app quits, which has to be done in
/// [`crate::quit_watchdog::DEADLINE`] with everything else.
const SAVE_AT_QUIT: Duration = Duration::from_secs(3);

/// Asked again while waiting: the app may start to quit meanwhile.
pub(super) fn time_to_save() -> Duration {
    if SHUTTING_DOWN.load(Ordering::Acquire) { SAVE_AT_QUIT } else { SAVE_AT_END }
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
/// so does renaming or deleting it, or a folder it's in. Removing a folder has a
/// thread too, and so what's done to that folder waits behind it.
///
/// Reading a part of a file from the phone has a thread for each file too: a
/// phone that stops halfway holds up that file, not the folder.
pub(super) struct FuseMount {
    fd: OwnedFd,
    pub(super) state: Arc<Mutex<FuseState>>,
    busy: Mutex<Busy>,
    /// A file is done.
    done: Condvar,
    link: Arc<Link>,
}

/// What a file's thread does.
#[derive(Clone, Copy)]
enum Lane {
    Copying,
    Reading,
}

/// Each file or folder with a thread at work (by inode), and what waits for that.
#[derive(Default)]
struct Busy {
    copying: HashMap<u64, VecDeque<Request>>,
    reading: HashMap<u64, VecDeque<Request>>,
}

impl Busy {
    fn lane(&mut self, lane: Lane) -> &mut HashMap<u64, VecDeque<Request>> {
        match lane {
            Lane::Copying => &mut self.copying,
            Lane::Reading => &mut self.reading,
        }
    }
}

impl FuseMount {
    pub(super) fn new(fd: OwnedFd, state: Arc<Mutex<FuseState>>) -> Arc<Self> {
        let link = Arc::clone(&lock(&state).link);
        Arc::new(Self { fd, state, busy: Mutex::default(), done: Condvar::new(), link })
    }

    /// Answers a request now, or has it answered in its turn. False when the
    /// kernel ended the session.
    pub(super) fn dispatch(self: &Arc<Self>, hdr: FuseInHeader, body: &[u8]) -> bool {
        if reads_from_phone(&lock(&self.state), &hdr, body) {
            self.queue(Lane::Reading, hdr.nodeid, Request { hdr, body: body.to_vec() });
            return true;
        }
        let file = self.waits_for(&hdr, body, None).or_else(|| {
            let state = lock(&self.state);
            let copies = copies_a_file(&state, &hdr, body).then_some(hdr.nodeid);
            copies.or_else(|| removes_a_folder(&state, &hdr, body))
        });
        match file {
            Some(file) => {
                self.queue(Lane::Copying, file, Request { hdr, body: body.to_vec() });
                true
            }
            None => handle_fuse_request(self.fd.as_raw_fd(), &self.state, hdr, body),
        }
    }

    /// Has `file` count as being copied or removed.
    #[cfg(test)]
    pub(super) fn pretend_busy(&self, file: u64) {
        lock(&self.busy).copying.insert(file, VecDeque::new());
    }

    /// The file or folder at work that a request has to wait for, other than `mine`.
    pub(super) fn waits_for(&self, hdr: &FuseInHeader, body: &[u8], mine: Option<u64>) -> Option<u64> {
        let copying: Vec<u64> =
            lock(&self.busy).copying.keys().copied().filter(|file| Some(*file) != mine).collect();
        if copying.is_empty() {
            return None;
        }
        match hdr.opcode {
            // Also behind the removal of a folder it's in: a phone from before 0.1.8 deletes a
            // folder with what's in it, so a save has to come after that, not in between.
            FUSE_WRITE | FUSE_FLUSH | FUSE_FSYNC | FUSE_RELEASE | FUSE_SETATTR => {
                let state = lock(&self.state);
                let changed = state.ino_to_path.get(&hdr.nodeid);
                copying.into_iter().find(|file| {
                    *file == hdr.nodeid
                        || state.ino_to_path.get(file).zip(changed).is_some_and(|(folder, path)| {
                            path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/'))
                        })
                })
            }
            // Emptying it changes what's being copied.
            FUSE_OPEN if read_struct::<FuseOpenIn>(body).is_some_and(|open| empties(&open)) => {
                copying.into_iter().find(|file| *file == hdr.nodeid)
            }
            // Something new in a folder that's being removed.
            FUSE_CREATE | FUSE_MKNOD | FUSE_MKDIR => copying.into_iter().find(|file| *file == hdr.nodeid),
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

    fn queue(self: &Arc<Self>, lane: Lane, file: u64, request: Request) {
        {
            let mut busy = lock(&self.busy);
            let files = busy.lane(lane);
            if let Some(waiting) = files.get_mut(&file) {
                waiting.push_back(request);
                return;
            }
            files.insert(file, VecDeque::from([request]));
        }
        let mount = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("storage-fuse-file".into())
            .spawn(move || mount.work_off(lane, file));
        if started.is_err() {
            self.work_off(lane, file);
        }
    }

    /// Answers what waits for `file`, in order, until nothing does.
    fn work_off(self: &Arc<Self>, lane: Lane, file: u64) {
        let _given_up = GivenUp { mount: self, lane, file };
        loop {
            let next = {
                let mut busy = lock(&self.busy);
                let files = busy.lane(lane);
                let next = files.get_mut(&file).and_then(VecDeque::pop_front);
                if next.is_none() {
                    files.remove(&file);
                    self.done.notify_all();
                }
                next
            };
            let Some(request) = next else { return };
            // A folder's rename may have another file in it to wait for.
            if let Some(other) = self.waits_for(&request.hdr, &request.body, Some(file)) {
                self.queue(Lane::Copying, other, request);
                continue;
            }
            handle_fuse_request(self.fd.as_raw_fd(), &self.state, request.hdr, &request.body);
        }
    }

    /// The mount is gone: gives what isn't saved yet [`time_to_save`] to reach
    /// the phone, and keeps the rest on this PC.
    pub(super) fn finish(&self) {
        self.link.reach(End::Stopping);
        let started = Instant::now();
        let (saved, all_saved) = std::sync::mpsc::channel::<()>();
        let link = &self.link;
        std::thread::scope(|scope| {
            let timer = std::thread::Builder::new().name("storage-fuse-end".into());
            let timer = timer.spawn_scoped(scope, move || {
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    all_saved.recv_timeout(Duration::from_millis(50))
                {
                    if started.elapsed() >= time_to_save() {
                        link.reach(End::Over);
                        return;
                    }
                }
            });
            if timer.is_err() {
                self.link.reach(End::Over);
            }
            // Dropped at the end, also by a panic: it ends the timer.
            let _saved = saved;
            self.save_what_is_left();
        });
    }

    fn save_what_is_left(&self) {
        // What the kernel asked before is still answered. Once the time is up
        // nothing in it waits for the phone, only for this PC's disk.
        let mut busy = lock(&self.busy);
        while !(busy.copying.is_empty() && busy.reading.is_empty()) {
            busy = self.done.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        drop(busy);
        // Nobody else changes these now: the mount's thread and its files' are done.
        let unsaved: Vec<_> = {
            let state = lock(&self.state);
            let inos = state.edits.keys();
            inos.filter_map(|ino| state.unsaved(*ino).map(|file| (*ino, file))).collect()
        };
        for (ino, file) in unsaved {
            if let Ok(saved) = self.link.upload(&file.rel_path, &file.spool, file.base) {
                lock(&self.state).saved(ino, &file.rel_path, &saved);
            }
        }
        let left: Vec<Spool> = {
            let mut state = lock(&self.state);
            state.handles.clear();
            let edits = std::mem::take(&mut state.edits);
            edits
                .into_iter()
                .filter_map(|(ino, mut edit)| {
                    if !state.ino_to_path.contains_key(&ino) {
                        // Deleted while open.
                        edit.spool.mark_saved();
                    }
                    edit.spool.unsaved().then_some(edit.spool)
                })
                .collect()
        };
        keep_here(left);
    }
}

/// Has nothing wait for a file whose thread panicked: the mount couldn't end.
struct GivenUp<'a> {
    mount: &'a FuseMount,
    lane: Lane,
    file: u64,
}

impl Drop for GivenUp<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            lock(&self.mount.busy).lane(self.lane).remove(&self.file);
            self.mount.done.notify_all();
        }
    }
}

/// Readies the file open as `fh` for its first change there: it gets a spool,
/// starting from the phone's copy, unless another program's changes are in one
/// already. Those two write to the same one.
pub(super) fn load_for_writing(state_arc: &Arc<Mutex<FuseState>>, fh: u64) -> Result<(), i32> {
    let (link, ino, rel_path) = {
        let mut state = lock(state_arc);
        let Some(ino) = state.handles.get(&fh).map(|h| h.nodeid) else {
            return Err(-libc::EBADF);
        };
        if !state.needs_loading(fh) {
            if let Some(h) = state.handles.get_mut(&fh) {
                h.wrote = true;
            }
            return Ok(());
        }
        let Some(rel_path) = state.ino_to_path.get(&ino).cloned() else {
            return Err(-libc::ENOENT);
        };
        (Arc::clone(&state.link), ino, rel_path)
    };
    // Never trust the cached size here: the phone can fill an empty file after
    // the listing was taken. Starting empty then would save over those bytes.
    let (spool, version) = link.download(&rel_path)?;
    let mut state = lock(state_arc);
    let Some(h) = state.handles.get_mut(&fh) else {
        return Err(-libc::EBADF);
    };
    h.wrote = true;
    let who = h.who;
    // It may write all of it anew, from what it read before. Not when it only adds to the
    // end: all of the phone's stays then.
    let base =
        if h.appends { Some(version) } else { lock(&link.versions).base(who, &rel_path, Some(version)) };
    // One that's there has only what the phone had too (`needs_loading`).
    if !state.edits.get(&ino).is_some_and(|edit| edit.spool.unsaved()) {
        state.start_edit(ino, spool, true, base, who);
    }
    Ok(())
}

/// Resizes the file `ino`: what's being written to it, or else the phone's file
/// itself. `fh` is the open file `who` asked through, if any.
pub(super) fn truncate_file(
    state_arc: &Arc<Mutex<FuseState>>,
    ino: u64,
    fh: Option<u64>,
    who: Option<Program>,
    rel_path: &str,
    size: u64,
) -> Result<(), i32> {
    if let Some(fh) = fh {
        if size == 0 {
            // Nothing of the phone's copy stays.
            return empty_for_writing(state_arc, ino, fh);
        }
        load_for_writing(state_arc, fh)?;
    }
    let link = {
        let mut state = lock(state_arc);
        if state.edits.contains_key(&ino) {
            return state.change(ino, |spool| spool.set_len(size));
        }
        Arc::clone(&state.link)
    };
    let (mut spool, base) = if size == 0 {
        (link.new_spool()?, lock(state_arc).base_of(ino, who))
    } else {
        let (spool, version) = link.download(rel_path)?;
        let base = lock(&link.versions).base(who, rel_path, Some(version));
        (spool, base)
    };
    spool.set_len(size).map_err(|e| io_errno(&e))?;
    let saved = link.upload(rel_path, &spool.path, base)?;
    let mut state = lock(state_arc);
    lock(&link.versions).saved(who, rel_path, &saved, size == 0);
    state.forget_read(ino);
    state.invalidate_dir(parent_and_name(rel_path).0);
    Ok(())
}

/// Empties the file `ino`, open as `fh`: what's written next is all of it.
pub(super) fn empty_for_writing(state_arc: &Arc<Mutex<FuseState>>, ino: u64, fh: u64) -> Result<(), i32> {
    let mut state = lock(state_arc);
    if state.edits.contains_key(&ino) {
        state.change(ino, |spool| spool.set_len(0))?;
        state.takes_over(ino, fh);
    } else {
        let mut spool = state.link.new_spool()?;
        if let Some(rel_path) = state.ino_to_path.get(&ino) {
            spool.mark_unsaved(&state.link.phone, rel_path).map_err(|e| io_errno(&e))?;
        }
        let who = state.handles.get(&fh).and_then(|h| h.who);
        let base = state.base_of(ino, who);
        state.start_edit(ino, spool, false, base, who);
    }
    // Only once it worked: until then the file is what the phone has.
    if let Some(h) = state.handles.get_mut(&fh) {
        h.wrote = true;
    }
    Ok(())
}
