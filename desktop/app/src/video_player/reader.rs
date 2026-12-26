// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A video on a phone, read as if it were a file here: parts come over when
//! they're needed and a little before (`read_ahead` says which), and stay in
//! memory only.

use std::{
    any::Any,
    collections::HashMap,
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, PhotoPart};
use nectarlink_desktop_logic::{
    read_ahead::{BLOCK, ReadAhead},
    video_file::ReadAt,
};

use super::Failure;

/// Called with a part once it came, or why it didn't.
pub(super) type Done = Box<dyn FnOnce(Result<PhotoPart, Failure>) + Send>;

/// Where the parts come from.
pub(super) trait Fetch: Send + Sync {
    /// Asks for `length` bytes at `offset`. Dropping what it returns stops it,
    /// and `done` may then never be called.
    fn fetch(&self, offset: u64, length: u64, done: Done) -> Box<dyn Any + Send>;
}

/// The video `id` on the phone `device`.
#[derive(Debug)]
pub(super) struct FromPhone {
    pub device: DeviceId,
    pub id: String,
}

struct StopOnDrop(tokio::task::AbortHandle);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Fetch for FromPhone {
    fn fetch(&self, offset: u64, length: u64, done: Done) -> Box<dyn Any + Send> {
        let (device, id) = (self.device, self.id.clone());
        let task = crate::core_host::host().runtime.spawn(async move {
            let part = match crate::core_host::node() {
                Some(node) => node.photo_read(device, &id, offset, length).await.map_err(|e| {
                    tracing::info!(error = %e, "a part of a phone's video didn't come");
                    Failure::from(e)
                }),
                None => Err(Failure::Offline),
            };
            done(part);
        });
        Box::new(StopOnDrop(task.abort_handle()))
    }
}

struct State {
    window: ReadAhead<PhotoPart>,
    /// What each block being fetched is stopped by.
    fetching: HashMap<u64, Box<dyn Any + Send>>,
    /// The file's last change, once a part of it came.
    modified: Option<i64>,
    failed: Option<Failure>,
    /// A part fetched ahead didn't come: until then, only what a reader waits
    /// for is asked for.
    not_ahead_until: Option<Instant>,
    closed: bool,
}

/// How long to leave a phone alone that didn't answer.
const AHEAD_AGAIN: Duration = Duration::from_secs(1);

struct Shared {
    fetch: Box<dyn Fetch>,
    state: Mutex<State>,
    changed: Condvar,
}

/// The file, for as many readers as need it: clones share what came.
#[derive(Clone)]
pub(crate) struct VideoFile(Arc<Shared>);

impl std::fmt::Debug for VideoFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.0.lock();
        f.debug_struct("VideoFile")
            .field("size", &state.window.size())
            .field("failed", &state.failed)
            .field("closed", &state.closed)
            .finish_non_exhaustive()
    }
}

impl VideoFile {
    pub(super) fn new(fetch: Box<dyn Fetch>) -> VideoFile {
        VideoFile(Arc::new(Shared {
            fetch,
            state: Mutex::new(State {
                window: ReadAhead::default(),
                fetching: HashMap::new(),
                modified: None,
                failed: None,
                not_ahead_until: None,
                closed: false,
            }),
            changed: Condvar::new(),
        }))
    }

    /// The file's size: waits for its first part.
    pub(crate) fn size(&self) -> Result<u64, Failure> {
        if let Some(size) = self.0.lock().window.size() {
            return Ok(size);
        }
        self.read(0, &mut [0])?;
        Ok(self.0.lock().window.size().unwrap_or(0))
    }

    /// The video lasts this many seconds, so it's known how fast it's read.
    pub(crate) fn set_duration(&self, seconds: f64) {
        self.0.lock().window.set_duration(seconds);
        self.0.fetch_more();
    }

    /// Whether enough came to play on after it ran dry. Also when the last part fetched ahead
    /// didn't come: what's here plays, and the read after it asks again or says why it can't.
    // AVPlayer judges that itself.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn has_enough(&self) -> bool {
        let state = self.0.lock();
        state.closed || state.failed.is_some() || state.not_ahead_until.is_some() || state.window.has_enough()
    }

    /// Why it can't be read any more, if it can't.
    pub(crate) fn failure(&self) -> Option<Failure> {
        self.0.lock().failed
    }

    /// Reads into `buf` from `offset`, waiting for what isn't here yet.
    /// Returns how much was read: less than asked for only at the end.
    pub(crate) fn read(&self, offset: u64, buf: &mut [u8]) -> Result<usize, Failure> {
        let mut done = 0;
        while done < buf.len() {
            let at = offset.saturating_add(done as u64);
            let copied = self.read_block(at, &mut buf[done..])?;
            self.0.fetch_more();
            if copied == 0 {
                break;
            }
            done += copied;
        }
        Ok(done)
    }

    /// Reads what the block at `at` has for `buf`.
    fn read_block(&self, at: u64, buf: &mut [u8]) -> Result<usize, Failure> {
        let mut asked = false;
        let mut state = self.0.lock();
        loop {
            if state.closed {
                return Err(Failure::Closed);
            }
            if state.window.size().is_some_and(|size| at >= size) {
                return Ok(0);
            }
            if let Some(part) = state.window.read(at) {
                let bytes = part.data.get((at % BLOCK) as usize..).unwrap_or_default();
                let copied = bytes.len().min(buf.len());
                buf[..copied].copy_from_slice(&bytes[..copied]);
                return Ok(copied);
            }
            if let Some(failure) = state.failed {
                return Err(failure);
            }
            // With nothing on its way nobody would wake this: another reader moved on meanwhile.
            if asked && !state.window.is_idle() {
                state = self.0.changed.wait(state).unwrap_or_else(|e| e.into_inner());
                // Another reader may have asked for a part elsewhere, which stops this one's.
                asked = false;
            } else {
                // It may be here by the time this looks again.
                asked = true;
                drop(state);
                self.0.fetch_more();
                state = self.0.lock();
            }
        }
    }

    /// Ends every read, here and on the phone, and lets go of the memory.
    pub(crate) fn close(&self) {
        let fetching = {
            let mut state = self.0.lock();
            state.closed = true;
            state.window = ReadAhead::default();
            std::mem::take(&mut state.fetching)
        };
        self.0.changed.notify_all();
        drop(fetching);
    }
}

impl ReadAt for VideoFile {
    fn size(&self) -> u64 {
        VideoFile::size(self).unwrap_or(0)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        match self.read(offset, buf) {
            Ok(read) if read == buf.len() => Ok(()),
            Ok(_) => Err(io::ErrorKind::UnexpectedEof.into()),
            Err(failure) => Err(io::Error::other(format!("{failure:?}"))),
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fetches what's wanted next, as much at once as goes.
    fn fetch_more(self: &Arc<Self>) {
        loop {
            let (stale, next) = {
                let mut state = self.lock();
                if state.closed || state.failed.is_some() {
                    return;
                }
                if state.not_ahead_until.is_some_and(|until| Instant::now() < until)
                    && !state.window.is_waiting()
                {
                    return;
                }
                let stale: Vec<_> = state
                    .window
                    .drop_stale()
                    .into_iter()
                    .filter_map(|block| state.fetching.remove(&block))
                    .collect();
                (stale, state.window.fetch_next())
            };
            // Outside the lock: stopping one and asking for one may call back.
            drop(stale);
            let Some(block) = next else { return };
            let shared = self.clone();
            let task = self.fetch.fetch(block * BLOCK, BLOCK, Box::new(move |part| shared.came(block, part)));
            let mut state = self.lock();
            if !state.closed && state.window.is_fetching(block) {
                state.fetching.insert(block, task);
            }
        }
    }

    fn came(self: &Arc<Self>, block: u64, part: Result<PhotoPart, Failure>) {
        let good = part.is_ok();
        let task = {
            let mut state = self.lock();
            if state.closed {
                return;
            }
            let task = state.fetching.remove(&block);
            match part {
                Ok(part) => {
                    state.not_ahead_until = None;
                    state.take(block, part);
                }
                Err(failure) => {
                    // One fetched ahead may work when it's needed.
                    if state.window.needs(block) {
                        state.failed = Some(failure);
                    }
                    state.window.failed(block);
                    state.not_ahead_until = Some(Instant::now() + AHEAD_AGAIN);
                }
            }
            task
        };
        self.changed.notify_all();
        drop(task);
        if good {
            self.fetch_more();
        }
    }
}

impl State {
    fn take(&mut self, block: u64, part: PhotoPart) {
        let other = self.window.size().is_some_and(|size| size != part.size)
            || self.modified.is_some_and(|modified| modified != part.modified);
        if other {
            self.failed = Some(Failure::Changed);
            return;
        }
        let expected = part.size.saturating_sub(block * BLOCK).min(BLOCK);
        if part.data.len() as u64 != expected {
            tracing::warn!(got = part.data.len(), expected, "a part of a phone's video has the wrong size");
            self.failed = Some(Failure::Offline);
            return;
        }
        self.window.set_size(part.size);
        self.modified = Some(part.modified);
        self.window.arrived(block, part);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A phone in this process: answers from `bytes`, on other threads.
    #[derive(Debug, Default)]
    pub(crate) struct Phone {
        pub bytes: Mutex<Vec<u8>>,
        pub modified: Mutex<i64>,
        pub fails: Mutex<Option<Failure>>,
        /// Reads that never get an answer.
        pub silent: Mutex<bool>,
        pub reads: Mutex<Vec<u64>>,
        pub stopped: AtomicUsize,
    }

    impl Phone {
        pub(crate) fn with(bytes: Vec<u8>) -> Arc<Phone> {
            Arc::new(Phone { bytes: Mutex::new(bytes), ..Phone::default() })
        }

        pub(crate) fn file(self: &Arc<Self>) -> VideoFile {
            VideoFile::new(Box::new(self.clone()))
        }
    }

    struct Task(Arc<Phone>);

    impl Drop for Task {
        fn drop(&mut self) {
            self.0.stopped.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl Fetch for Arc<Phone> {
        fn fetch(&self, offset: u64, length: u64, done: Done) -> Box<dyn Any + Send> {
            self.reads.lock().unwrap().push(offset / BLOCK);
            if !*self.silent.lock().unwrap() {
                let phone = self.clone();
                std::thread::spawn(move || {
                    let failure = *phone.fails.lock().unwrap();
                    let part = failure.map_or_else(
                        || {
                            let bytes = phone.bytes.lock().unwrap();
                            let start = (offset as usize).min(bytes.len());
                            let end = (start + length as usize).min(bytes.len());
                            Ok(PhotoPart {
                                size: bytes.len() as u64,
                                modified: *phone.modified.lock().unwrap(),
                                data: bytes[start..end].to_vec().into(),
                            })
                        },
                        Err,
                    );
                    done(part);
                });
            }
            Box::new(Task(self.clone()))
        }
    }

    fn sample(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never happened: {what}");
    }

    #[test]
    fn it_reads_like_a_file() {
        let bytes = sample(3 * BLOCK as usize + 1234);
        let phone = Phone::with(bytes.clone());
        let mut file = phone.file();
        assert_eq!(file.size(), Ok(bytes.len() as u64));
        // Over a block's edge, at the end, and past it.
        let mut buf = vec![0; 5000];
        let at = BLOCK as usize - 2500;
        assert_eq!(file.read(at as u64, &mut buf), Ok(5000));
        assert_eq!(buf, bytes[at..at + 5000]);
        let tail = bytes.len() - 100;
        assert_eq!(file.read(tail as u64, &mut buf), Ok(100));
        assert_eq!(buf[..100], bytes[tail..]);
        assert_eq!(file.read(u64::MAX, &mut buf), Ok(0));
        assert!(file.read_at(tail as u64, &mut buf).is_err(), "not all of it is there");
        // Each block came once.
        until("everything ahead came", || phone.reads.lock().unwrap().len() == 4);
        let mut reads = phone.reads.lock().unwrap().clone();
        reads.sort_unstable();
        assert_eq!(reads, [0, 1, 2, 3]);
    }

    #[test]
    fn nothing_is_read_that_nobody_will_need_for_a_while() {
        let phone = Phone::with(sample(40 * BLOCK as usize));
        let file = phone.file();
        file.size().unwrap();
        file.set_duration(40.0);
        until("20 seconds ahead", || phone.reads.lock().unwrap().len() == 21);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(phone.reads.lock().unwrap().len(), 21, "paused, it stops there");
    }

    #[test]
    fn closing_ends_a_waiting_read_and_the_phones_at_once() {
        let phone = Phone::with(sample(10 * BLOCK as usize));
        *phone.silent.lock().unwrap() = true;
        let file = phone.file();
        let waiting = std::thread::spawn({
            let file = file.clone();
            move || file.read(0, &mut [0; 10])
        });
        until("it asked", || !phone.reads.lock().unwrap().is_empty());
        file.close();
        assert_eq!(waiting.join().unwrap(), Err(Failure::Closed));
        assert_eq!(phone.stopped.load(Ordering::SeqCst), phone.reads.lock().unwrap().len());
        assert_eq!(file.read(0, &mut [0; 10]), Err(Failure::Closed));
        assert!(file.0.lock().fetching.is_empty());
    }

    #[test]
    fn a_jump_stops_what_was_on_its_way() {
        let phone = Phone::with(sample(100 * BLOCK as usize));
        let file = phone.file();
        file.size().unwrap();
        until("the first few", || file.has_enough() && phone.reads.lock().unwrap().len() >= 5);
        *phone.silent.lock().unwrap() = true;
        // Two that never come, then a jump elsewhere.
        file.read(2 * BLOCK, &mut [0; 1]).unwrap();
        until("two more", || phone.reads.lock().unwrap().len() == 7);
        let before = phone.stopped.load(Ordering::SeqCst);
        *phone.silent.lock().unwrap() = false;
        let mut buf = [0; 3];
        assert_eq!(file.read(90 * BLOCK, &mut buf), Ok(3));
        assert!(phone.stopped.load(Ordering::SeqCst) >= before + 2);
    }

    #[test]
    fn a_phone_that_went_away_says_so_after_what_came() {
        let phone = Phone::with(sample(100 * BLOCK as usize));
        let file = phone.file();
        file.size().unwrap();
        until("the first few", || file.has_enough() && phone.reads.lock().unwrap().len() >= 5);
        until("they came", || file.0.lock().fetching.is_empty());
        *phone.fails.lock().unwrap() = Some(Failure::Offline);
        assert_eq!(file.read(BLOCK, &mut [0; 1]), Ok(1), "what's here plays on");
        assert_eq!(file.read(50 * BLOCK, &mut [0; 1]), Err(Failure::Offline));
        assert_eq!(file.failure(), Some(Failure::Offline));
    }

    /// The link goes while the player waits for enough to play on: it plays what came instead of
    /// waiting for good, and then says why it can't go on.
    #[test]
    fn a_part_ahead_that_didnt_come_doesnt_keep_the_player_waiting() {
        let phone = Phone::with(sample(100 * BLOCK as usize));
        let file = phone.file();
        file.size().unwrap();
        until("the first few", || phone.reads.lock().unwrap().len() >= 5);
        until("they came", || file.0.lock().fetching.is_empty());
        // Three seconds are 30 blocks: far from enough.
        file.set_duration(10.0);
        until("more came", || file.0.lock().fetching.is_empty());
        *phone.fails.lock().unwrap() = Some(Failure::Offline);
        assert_eq!(file.read(4 * BLOCK, &mut [0; 1]), Ok(1));
        until("the next one failed", || file.has_enough());
        assert_eq!(file.failure(), None);
        assert_eq!(file.read(60 * BLOCK, &mut [0; 1]), Err(Failure::Offline));
    }

    /// The Mac's player reads in several places at once.
    #[test]
    fn readers_far_apart_all_get_their_part() {
        let bytes = sample(100 * BLOCK as usize);
        let phone = Phone::with(bytes.clone());
        let file = phone.file();
        file.size().unwrap();
        let readers: Vec<_> = (0..4u64)
            .map(|reader| {
                let (file, bytes) = (file.clone(), bytes.clone());
                std::thread::spawn(move || {
                    for step in 0..20 {
                        let at = (reader * 24 + step) * BLOCK + 7;
                        let mut buf = [0; 5];
                        assert_eq!(file.read(at, &mut buf), Ok(5));
                        assert_eq!(buf, bytes[at as usize..at as usize + 5]);
                    }
                })
            })
            .collect();
        until("all of them", || readers.iter().all(|reader| reader.is_finished()));
        for reader in readers {
            reader.join().unwrap();
        }
    }

    #[test]
    fn another_file_in_its_place_is_noticed() {
        let phone = Phone::with(sample(100 * BLOCK as usize));
        let file = phone.file();
        file.size().unwrap();
        *phone.modified.lock().unwrap() = 1;
        assert_eq!(file.read(50 * BLOCK, &mut [0; 1]), Err(Failure::Changed));
    }
}
