// SPDX-License-Identifier: MPL-2.0
//! Getting a whole file from a connected device onto this one's disk. When the
//! connection drops, or the other device stops in the middle, it goes on from
//! where it was, as long as the file there is still the same one.

use tokio::sync::watch;

use super::*;
use crate::node::wait_until_notified;

/// Why a file from another device didn't arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stopped {
    /// By the user, or because this device shuts down.
    Cancelled,
    /// This device couldn't write it.
    NotWritten(std::io::ErrorKind),
    Failed(TransferFailure),
}

impl From<TransferFailure> for Stopped {
    fn from(failure: TransferFailure) -> Self {
        Stopped::Failed(failure)
    }
}

impl From<Stopped> for Error {
    fn from(stopped: Stopped) -> Self {
        match stopped {
            Stopped::Cancelled => Error::Cancelled,
            Stopped::NotWritten(why) => Error::Io(why.into()),
            Stopped::Failed(TransferFailure::Denied) => Error::Denied,
            Stopped::Failed(TransferFailure::NoSpace) => Error::NoSpace,
            Stopped::Failed(TransferFailure::Unreachable) => Error::Offline,
            Stopped::Failed(TransferFailure::Other(why)) => Error::Protocol(why),
            Stopped::Failed(other) => Error::Internal(format!("{other:?}")),
        }
    }
}

/// What a fetch does, with how many bytes are here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Doing {
    Running(u64),
    Paused(u64),
    /// For the other device to come back.
    Waiting(u64),
}

/// How often a connection that's up may bring nothing before the fetch gives up.
const TRIES: u32 = 5;
const TRY_AGAIN_AFTER: Duration = Duration::from_millis(500);

/// A file to fetch.
pub(super) struct Fetch<'a, F> {
    pub(super) shared: &'a Arc<Shared>,
    pub(super) peer: DeviceId,
    pub(super) path: String,
    pub(super) max_size: u64,
    /// How long the other device may stay away without the fetch giving up. Counted
    /// anew each time more of the file came.
    pub(super) wait_for: Duration,
    /// Whether it may go on over the connection that came back.
    pub(super) may_go_on: F,
    /// The other device didn't go on over a relay: it may not send files there. It's waited for
    /// like one that's away, until there's another path. `false` to begin with.
    pub(super) not_relayed: bool,
    pub(super) cancel: CancellationToken,
    pub(super) pause: watch::Receiver<bool>,
}

/// How reading one stream ended.
enum Read {
    /// All it promised is here.
    Whole,
    Paused,
    /// Broken off.
    Lost,
    /// Nothing came for [`STREAM_TIMEOUT`].
    Stalled,
}

impl<F: Fn() -> bool> Fetch<'_, F> {
    /// Writes the file to `writer`, which is flushed and closed at the end, and what it
    /// holds to `hasher`. `first` is a stream of it from its start that's open already.
    /// `doing` also hears how big the file is, or 0 while that isn't known.
    pub(super) async fn run(
        &mut self,
        writer: &mut PartWriter,
        hasher: Option<&mut blake3::Hasher>,
        mut first: Option<(StorageReadMeta, RecvStream)>,
        mut doing: impl FnMut(Doing, u64),
    ) -> std::result::Result<StorageVersion, Stopped> {
        let mut own = blake3::Hasher::new();
        let mut hasher = Some(hasher.unwrap_or(&mut own));
        let mut file: Option<StorageVersion> = None;
        let mut done = 0u64;
        let (mut tries, mut give_up_at) = (0u32, None);
        loop {
            let size = file.map_or(0, |file| file.size);
            if self.is_cancelled() {
                stop(first.take());
                return Err(Stopped::Cancelled);
            }
            if *self.pause.borrow_and_update() {
                // Not left open meanwhile. The file's version stays.
                if let Some((meta, recv)) = first.take() {
                    file.get_or_insert(version(&meta));
                    stop(Some((meta, recv)));
                }
                doing(Doing::Paused(done), size);
                self.resumed().await?;
                doing(Doing::Running(done), size);
                (tries, give_up_at) = (0, None);
                continue;
            }
            if let Some(file) = file.filter(|file| file.size == done) {
                let came = hasher.as_ref().map(|hasher| hasher.finalize());
                self.check_at_end(file, came).await?;
                if self.is_cancelled() {
                    return Err(Stopped::Cancelled);
                }
                writer.flush_and_close().await.map_err(|e| cant_write(&e))?;
                return Ok(file);
            }

            let opened = match first.take() {
                Some(stream) => Ok(stream),
                None => {
                    let until =
                        *give_up_at.get_or_insert_with(|| tokio::time::Instant::now() + self.wait_for);
                    let mut paused = self.pause.clone();
                    let Some(session) = self.session() else {
                        doing(Doing::Waiting(done), size);
                        let back = tokio::select! {
                            biased;
                            () = wait_paused(&mut paused) => continue,
                            back = self.wait_for_session(until) => back,
                        };
                        if back.is_none() && !self.is_cancelled() {
                            return Err(TransferFailure::Unreachable.into());
                        }
                        tries = 0;
                        doing(Doing::Running(done), size);
                        // What it runs over shows a moment later, and `may_go_on` goes by that.
                        tokio::time::sleep(TRY_AGAIN_AFTER).await;
                        continue;
                    };
                    let left = file.map(|file| file.size.saturating_sub(done));
                    let opening = open_read_stream(self.shared, &session, self.path.clone(), done, left);
                    let opened = tokio::select! {
                        biased;
                        () = self.cancelled() => continue,
                        () = wait_paused(&mut paused) => continue,
                        opened = tokio::time::timeout_at(until, opening) => opened.unwrap_or(Err(Error::Timeout)),
                    };
                    // It let the file go before, so only the way there isn't allowed.
                    let began = file.is_some();
                    if began && matches!(opened, Err(Error::Denied)) && over_relay(self.shared, &session) {
                        self.not_relayed = true;
                        continue;
                    }
                    opened
                }
            };
            let read = match opened {
                Ok((meta, recv)) => {
                    let mut fits = self.check(&meta, file, done);
                    if fits.is_ok() && done == 0 && !has_room(&writer.part.path, meta.size).await {
                        fits = Err(TransferFailure::NoSpace);
                    }
                    if let Err(failure) = fits {
                        stop(Some((meta, recv)));
                        return Err(failure.into());
                    }
                    file.get_or_insert(version(&meta));
                    let before = done;
                    let read = self.read(&meta, recv, writer, &mut hasher, &mut done, &mut doing).await?;
                    if done > before {
                        (tries, give_up_at) = (0, None);
                    }
                    read
                }
                Err(Error::Denied) => return Err(TransferFailure::Denied.into()),
                Err(Error::Offline | Error::Timeout | Error::Network(_)) => Read::Lost,
                Err(e) => return Err(TransferFailure::Other(e.to_string()).into()),
            };
            if matches!(read, Read::Lost | Read::Stalled) {
                tries += 1;
                // One that stalled was waited for already.
                let waited = matches!(read, Read::Stalled) && self.wait_for < STREAM_TIMEOUT;
                let late = waited || give_up_at.is_some_and(|until| tokio::time::Instant::now() >= until);
                if tries > TRIES || late {
                    return Err(TransferFailure::Unreachable.into());
                }
                let mut paused = self.pause.clone();
                tokio::select! {
                    () = self.cancelled() => {}
                    () = wait_paused(&mut paused) => {}
                    () = tokio::time::sleep(TRY_AGAIN_AFTER * tries) => {}
                }
            }
        }
    }

    /// Reads one stream to its end, a pause or a break, and counts what it writes in `done`.
    async fn read(
        &mut self,
        meta: &StorageReadMeta,
        mut recv: RecvStream,
        writer: &mut PartWriter,
        hasher: &mut Option<&mut blake3::Hasher>,
        done: &mut u64,
        doing: &mut impl FnMut(Doing, u64),
    ) -> std::result::Result<Read, Stopped> {
        let Some(end) = (*done).checked_add(meta.length) else {
            let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
            return Err(TransferFailure::Other("phone sent more bytes than length".into()).into());
        };
        let mut last_told = Instant::now();
        loop {
            let read = tokio::select! {
                biased;
                () = self.cancel.cancelled() => {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                    return Err(Stopped::Cancelled);
                }
                () = self.shared.cancel.cancelled() => {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                    return Err(Stopped::Cancelled);
                }
                () = wait_paused(&mut self.pause) => {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                    return Ok(Read::Paused);
                }
                chunk = tokio::time::timeout(STREAM_TIMEOUT, recv.read_chunk(CHUNK_SIZE)) => chunk,
            };
            let chunk = match read {
                Ok(Ok(Some(chunk))) => chunk,
                // One from before 0.1.8 ends a read that broke off like a whole one. One that
                // promised nothing but has more brings nothing the next time either.
                Ok(Ok(None)) if *done == end && meta.length > 0 => return Ok(Read::Whole),
                Ok(Ok(None)) if meta.size == *done => return Ok(Read::Whole),
                Ok(Ok(None) | Err(_)) => return Ok(Read::Lost),
                Err(_) => {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                    return Ok(Read::Stalled);
                }
            };
            if chunk.len() as u64 > end.saturating_sub(*done) {
                let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                return Err(TransferFailure::Other("phone sent more bytes than length".into()).into());
            }
            if let Err(e) = writer.write_all(&chunk).await {
                let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                return Err(cant_write(&e));
            }
            if let Some(hasher) = hasher {
                hasher.update(&chunk);
            }
            *done += chunk.len() as u64;
            note_moved(self.shared);
            #[cfg(feature = "test-support")]
            self.shared.holds.pass("fetch.read").await;
            if last_told.elapsed() >= SAVE_PROGRESS_EVERY {
                doing(Doing::Running(*done), meta.size);
                last_told = Instant::now();
            }
        }
    }

    /// Whether `meta` tells of the `file` this began with, and fits from offset `done`.
    fn check(
        &self,
        meta: &StorageReadMeta,
        file: Option<StorageVersion>,
        done: u64,
    ) -> std::result::Result<(), TransferFailure> {
        check_read_meta(meta, file, done, self.max_size)
    }

    /// Whether the other device still has the `file` that came: one written meanwhile would
    /// be a bit of both versions. All of it is here, so not being able to ask is no error.
    /// One that only got longer, such as a log, still begins with what `came`; if that can't
    /// be told, it changed.
    async fn check_at_end(
        &self,
        file: StorageVersion,
        came: Option<blake3::Hash>,
    ) -> std::result::Result<(), TransferFailure> {
        let Some(session) = self.session() else { return Ok(()) };
        // Reading nothing of it tells its size and date now.
        let asked = tokio::select! {
            biased;
            () = self.cancelled() => return Ok(()),
            asked = open_read_stream(self.shared, &session, self.path.clone(), 0, Some(0)) => asked,
        };
        let Ok((now, _)) = asked else { return Ok(()) };
        if now.size > file.size
            && let Some(came) = came
        {
            #[cfg(feature = "test-support")]
            self.shared.holds.pass("fetch.longer").await;
            let begins = tokio::select! {
                biased;
                () = self.cancelled() => return Ok(()),
                begins = self.hash_of_first(&session, file.size) => begins,
            };
            if begins == Some(came) {
                return Ok(());
            }
        }
        self.check(&now, Some(file), 0)
    }

    /// What the first `length` bytes of the file hash to now, or `None` when they don't all come.
    async fn hash_of_first(&self, session: &Arc<Session>, length: u64) -> Option<blake3::Hash> {
        let (_, mut recv) =
            open_read_stream(self.shared, session, self.path.clone(), 0, Some(length)).await.ok()?;
        let mut hasher = blake3::Hasher::new();
        let mut got = 0u64;
        while got < length {
            let chunk =
                tokio::time::timeout(STREAM_TIMEOUT, recv.read_chunk(CHUNK_SIZE)).await.ok()?.ok()??;
            got += chunk.len() as u64;
            hasher.update(&chunk);
        }
        (got == length).then(|| hasher.finalize())
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled() || self.shared.cancel.is_cancelled()
    }

    async fn cancelled(&self) {
        tokio::select! {
            () = self.cancel.cancelled() => {}
            () = self.shared.cancel.cancelled() => {}
        }
    }

    /// Waits for the end of a pause.
    async fn resumed(&mut self) -> std::result::Result<(), Stopped> {
        while *self.pause.borrow_and_update() {
            tokio::select! {
                biased;
                () = self.cancel.cancelled() => return Err(Stopped::Cancelled),
                () = self.shared.cancel.cancelled() => return Err(Stopped::Cancelled),
                changed = self.pause.changed() => if changed.is_err() {
                    return Err(Stopped::Cancelled);
                },
            }
        }
        Ok(())
    }

    /// A connection to read the file over. Bluetooth carries no files.
    fn session(&self) -> Option<Arc<Session>> {
        self.shared.session(&self.peer).filter(|session| {
            !session.on_bluetooth()
                && (self.may_go_on)()
                && !(self.not_relayed && over_relay(self.shared, session))
        })
    }

    /// The same, once there is one. `None` when that takes too long, or it's cancelled.
    async fn wait_for_session(&self, until: tokio::time::Instant) -> Option<Arc<Session>> {
        tokio::select! {
            () = self.cancel.cancelled() => None,
            // Also looked at now and then: what `may_go_on` goes by changes without a word.
            found = async {
                loop {
                    let next = until.min(tokio::time::Instant::now() + Duration::from_secs(5));
                    let found =
                        wait_until_notified(&self.shared.queue_notify, next, &self.shared.cancel, || self.session())
                            .await;
                    if found.is_some() || next >= until || self.shared.cancel.is_cancelled() {
                        return found;
                    }
                }
            } => found,
        }
    }
}

fn version(meta: &StorageReadMeta) -> StorageVersion {
    StorageVersion { size: meta.size, modified: meta.modified }
}

/// Whether `meta` tells of the `file` this began with, and fits from offset `done`.
pub(super) fn check_read_meta(
    meta: &StorageReadMeta,
    file: Option<StorageVersion>,
    done: u64,
    max_size: u64,
) -> std::result::Result<(), TransferFailure> {
    let same = file.is_none_or(|file| save_resume_matches(meta, file.size, file.modified, max_size));
    if !same || meta.size > max_size {
        return Err(TransferFailure::Other("file changed while copying".into()));
    }
    if done.checked_add(meta.length).is_none_or(|end| end > meta.size) {
        return Err(TransferFailure::Other("phone sent more bytes than length".into()));
    }
    Ok(())
}

fn stop(stream: Option<(StorageReadMeta, RecvStream)>) {
    if let Some((_, mut recv)) = stream {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
    }
}

fn cant_write(e: &std::io::Error) -> Stopped {
    if crate::transfer::is_full(e) { TransferFailure::NoSpace.into() } else { Stopped::NotWritten(e.kind()) }
}

/// Whether the drive of `part` can take `size` bytes. When it can't tell, it's tried.
async fn has_room(part: &Path, size: u64) -> bool {
    let folder = part.parent().unwrap_or(part).to_owned();
    let free = tokio::task::spawn_blocking(move || crate::transfer::free_space(&folder)).await;
    free.ok().flatten().is_none_or(|free| free >= size)
}

/// A file from another device, as [`crate::Node::storage_fetch`] got it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageFetched {
    pub version: StorageVersion,
    /// BLAKE3 of the bytes that came.
    pub hash: blake3::Hash,
}

/// How far [`crate::Node::storage_fetch`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageFetchProgress {
    /// Bytes that are here.
    pub done: u64,
    /// Bytes of the whole file, or 0 until the other device said.
    pub size: u64,
    /// For the other device to come back.
    pub waiting: bool,
}

/// What [`crate::Node::storage_fetch`] goes by.
pub struct StorageFetchOptions<G = fn() -> bool, P = fn(StorageFetchProgress)> {
    wait_for: Duration,
    wait_at_start: bool,
    max_size: u64,
    cancel: CancellationToken,
    may_go_on: G,
    progress: P,
}

impl<G, P> std::fmt::Debug for StorageFetchOptions<G, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageFetchOptions")
            .field("wait_for", &self.wait_for)
            .field("wait_at_start", &self.wait_at_start)
            .field("max_size", &self.max_size)
            .finish_non_exhaustive()
    }
}

impl StorageFetchOptions {
    /// Waits up to `wait_for` for the other device to come back when the connection drops,
    /// counted anew each time more of the file came.
    pub fn new(wait_for: Duration) -> Self {
        Self {
            wait_for,
            wait_at_start: false,
            max_size: u64::MAX,
            cancel: CancellationToken::new(),
            may_go_on: || true,
            progress: |_| {},
        }
    }
}

impl<G, P> StorageFetchOptions<G, P> {
    /// Waits as long for a device that isn't there when it starts: one of many files, say.
    pub fn wait_at_start(mut self) -> Self {
        self.wait_at_start = true;
        self
    }

    /// A larger file is [`Error::TooLarge`].
    pub fn max_size(mut self, max_size: u64) -> Self {
        self.max_size = max_size;
        self
    }

    /// Ends it with [`Error::Cancelled`], also while it waits.
    pub fn cancel(mut self, cancel: CancellationToken) -> Self {
        self.cancel = cancel;
        self
    }

    /// Whether it may go on over the connection that came back.
    pub fn may_go_on<F: Fn() -> bool>(self, may_go_on: F) -> StorageFetchOptions<F, P> {
        let Self { wait_for, wait_at_start, max_size, cancel, progress, .. } = self;
        StorageFetchOptions { wait_for, wait_at_start, max_size, cancel, may_go_on, progress }
    }

    /// Hears how far it is: once it's begun, a few times a second, and when all of it is here.
    pub fn progress<F: FnMut(StorageFetchProgress)>(self, progress: F) -> StorageFetchOptions<G, F> {
        let Self { wait_for, wait_at_start, max_size, cancel, may_go_on, .. } = self;
        StorageFetchOptions { wait_for, wait_at_start, max_size, cancel, may_go_on, progress }
    }
}

/// [`crate::Node::storage_fetch`].
pub(crate) async fn fetch_to(
    shared: &Arc<Shared>,
    peer: DeviceId,
    path: String,
    (file, part): (tokio::fs::File, PathBuf),
    options: StorageFetchOptions<impl Fn() -> bool, impl FnMut(StorageFetchProgress)>,
) -> Result<StorageFetched> {
    let StorageFetchOptions { wait_for, wait_at_start, max_size, cancel, may_go_on, mut progress } = options;
    let mut hasher = blake3::Hasher::new();
    // The caller's: it goes or stays as they like.
    let mut writer = PartWriter::new(file, PartFile::kept(part));
    let (_never, pause) = watch::channel(false);
    let mut fetch =
        Fetch { shared, peer, path, max_size, wait_for, may_go_on, not_relayed: false, cancel, pause };
    let session = if wait_at_start { fetch.session() } else { shared.session(&peer) };
    let opened = match session {
        Some(session) => tokio::select! {
            biased;
            () = fetch.cancelled() => return Err(Error::Cancelled),
            opened = open_read_stream(shared, &session, fetch.path.clone(), 0, None) => opened,
        },
        None => Err(Error::Offline),
    };
    let first = match opened {
        Ok((meta, recv)) if meta.size > max_size => {
            stop(Some((meta, recv)));
            return Err(Error::TooLarge);
        }
        Ok((meta, recv)) => {
            progress(StorageFetchProgress { done: 0, size: meta.size, waiting: false });
            Some((meta, recv))
        }
        Err(Error::Offline | Error::Timeout | Error::Network(_)) if wait_at_start => None,
        Err(e) => return Err(e),
    };
    let doing = |doing: Doing, size: u64| {
        let (done, waiting) = match doing {
            Doing::Running(done) | Doing::Paused(done) => (done, false),
            Doing::Waiting(done) => (done, true),
        };
        progress(StorageFetchProgress { done, size, waiting });
    };
    let version = fetch.run(&mut writer, Some(&mut hasher), first, doing).await?;
    progress(StorageFetchProgress { done: version.size, size: version.size, waiting: false });
    Ok(StorageFetched { version, hash: hasher.finalize() })
}
