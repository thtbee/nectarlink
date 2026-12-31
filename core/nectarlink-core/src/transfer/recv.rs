// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Receiving ----

/// Handles a stream the other device opened (its header not yet read).
pub(crate) async fn accept_stream(
    shared: Arc<Shared>,
    session: Arc<Session>,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let header = match tokio::time::timeout(REPLY_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(bytes))) => {
            Envelope::from_cbor(&bytes).ok().and_then(|e| e.expect_body::<StreamHeader>(types::STREAM).ok())
        }
        _ => None,
    };
    match header {
        Some(h) if session.is_visit() && !shared.visit_takes_stream(&h.svc) => {
            refuse(&mut send, ErrorCode::Unsupported, "not in a visit").await;
        }
        Some(h) if !shared.takes_stream(&session.peer, &h.svc) => {
            let reply = Envelope::error(ErrorCode::Denied, "not for this kind of device");
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
        }
        Some(h) if h.svc == files::SERVICE && h.op == files::OP_SEND && h.v == files::VERSION => {
            receive(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::send_helper::SERVICE
                && h.op == nectarlink_protocol::messages::send_helper::OP_NOTE
                && h.v == nectarlink_protocol::messages::send_helper::VERSION =>
        {
            crate::send_helper::receive_note(&shared, session.peer, send, recv).await;
        }
        Some(h) if h.svc == clip::SERVICE && h.op == clip::OP_IMAGE && h.v == clip::VERSION => {
            crate::clipboard::receive_image(shared, session.peer, send, recv).await;
        }
        Some(h) if h.svc == mirror::SERVICE && h.op == mirror::OP_VIDEO && h.v == mirror::VERSION => {
            crate::mirror::receive(shared, session.peer, send, recv).await;
        }
        Some(h) if h.svc == mirror::SERVICE && h.op == mirror::OP_AUDIO && h.v == mirror::VERSION => {
            crate::mirror::receive_audio(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::media_watch::SERVICE
                && h.op == nectarlink_protocol::messages::media_watch::OP_FILE
                && h.v == nectarlink_protocol::messages::media_watch::VERSION =>
        {
            crate::media::serve_file(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::photos::SERVICE
                && h.op == nectarlink_protocol::messages::photos::OP_READ
                && h.v == nectarlink_protocol::messages::photos::VERSION =>
        {
            crate::photos::serve_read(shared, &session, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::mic::SERVICE
                && h.op == nectarlink_protocol::messages::mic::OP_PCM
                && h.v == nectarlink_protocol::messages::mic::VERSION =>
        {
            crate::mic::receive(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::calls::AUDIO_SERVICE
                && h.v == nectarlink_protocol::messages::calls::AUDIO_VERSION
                && matches!(
                    h.op.as_str(),
                    nectarlink_protocol::messages::calls::OP_DOWNLINK
                        | nectarlink_protocol::messages::calls::OP_UPLINK
                        | nectarlink_protocol::messages::calls::OP_TEST_DOWNLINK
                        | nectarlink_protocol::messages::calls::OP_TEST_UPLINK
                ) =>
        {
            use nectarlink_protocol::messages::calls;
            match h.op.as_str() {
                calls::OP_DOWNLINK => {
                    crate::call_audio::receive_downlink(shared, session.peer, send, recv).await
                }
                calls::OP_UPLINK => crate::call_audio::receive_uplink(shared, session.peer, send, recv).await,
                calls::OP_TEST_DOWNLINK => {
                    crate::call_audio::receive_test_downlink(shared, session.peer, send, recv).await
                }
                _ => crate::call_audio::receive_test_uplink(shared, session.peer, send, recv).await,
            }
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::webcam::SERVICE
                && h.op == nectarlink_protocol::messages::webcam::OP_VIDEO
                && h.v == nectarlink_protocol::messages::webcam::VERSION =>
        {
            crate::webcam::receive(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::continuity_camera::SERVICE
                && h.op == nectarlink_protocol::messages::continuity_camera::OP_RESULT
                && h.v == nectarlink_protocol::messages::continuity_camera::VERSION =>
        {
            crate::continuity_camera::receive_result(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::remote::SERVICE
                && h.op == nectarlink_protocol::messages::remote::OP_MOTION
                && h.v == 1 =>
        {
            crate::remote::receive_motion(shared, session.peer, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::storage::SERVICE
                && h.op == nectarlink_protocol::messages::storage::OP_READ
                && h.v == nectarlink_protocol::messages::storage::VERSION =>
        {
            crate::storage::serve_read(shared, &session, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::storage::SERVICE
                && h.op == nectarlink_protocol::messages::storage::OP_WRITE
                && h.v == nectarlink_protocol::messages::storage::VERSION =>
        {
            crate::storage::serve_write(shared, &session, send, recv).await;
        }
        Some(h)
            if h.svc == nectarlink_protocol::messages::diag::SERVICE
                && h.v == nectarlink_protocol::messages::diag::VERSION
                && (h.op == nectarlink_protocol::messages::diag::OP_SINK
                    || h.op == nectarlink_protocol::messages::diag::OP_SOURCE) =>
        {
            let sink = h.op == nectarlink_protocol::messages::diag::OP_SINK;
            crate::link_test::receive(shared, session.peer, sink, send, recv).await;
        }
        _ => {
            let reply = Envelope::error(ErrorCode::Unsupported, "unknown stream");
            let _ = write_frame(&mut send, &reply.to_cbor()).await;
            let _ = send.finish();
        }
    }
}

pub(super) async fn refuse(send: &mut SendStream, code: ErrorCode, msg: &str) {
    let _ = write_frame(send, &Envelope::error(code, msg).to_cbor()).await;
    let _ = send.finish();
}

/// A file's size and BLAKE3 digest (hex), read from the start; the file is
/// handed back rewound, ready to send.
pub(crate) fn hash_whole_file(mut f: std::fs::File) -> std::io::Result<(std::fs::File, u64, String)> {
    use std::io::{Seek, SeekFrom};
    let (size, digest) = hash_file(&f, None, hash_threads())?;
    f.seek(SeekFrom::Start(0))?;
    Ok((f, size, digest))
}

/// Files at least this big are hashed on several threads ([`hash_file`]).
pub(super) const PARALLEL_HASH_MIN: u64 = 32 << 20;
/// Most threads hashing works on at once.
const MAX_HASH_THREADS: usize = 4;
/// How much hashing reads at a time.
pub(super) const HASH_READ: usize = 1024 * 1024;

pub(super) fn hash_threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get).clamp(1, MAX_HASH_THREADS)
}

/// [`hash_file`] of the file at `path`.
pub(super) fn hash_path(path: &Path, threads: usize) -> std::io::Result<(u64, String)> {
    hash_file(&std::fs::File::open(path)?, Some(path), threads)
}

#[derive(Clone)]
pub(super) struct HashStop {
    pub(super) cancel: CancellationToken,
    pub(super) shutdown: CancellationToken,
    /// How many bytes were read so far, for the ones waiting.
    pub(super) read: Arc<std::sync::atomic::AtomicU64>,
}

impl HashStop {
    pub(super) fn is_stopped(&self) -> bool {
        self.cancel.is_cancelled() || self.shutdown.is_cancelled()
    }

    fn note_read(&self, bytes: u64) {
        self.read.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The size and BLAKE3 digest (hex) of the file's first `metadata().len()`
/// bytes: exactly what's then sent, even if the file grows meanwhile. A large
/// file is hashed in parts of BLAKE3's own tree on up to `threads` threads,
/// which gives the digest hashing it in one go does. Each part reads through
/// a handle of its own when the file has a `path`: Windows reads through one
/// handle one at a time.
pub(super) fn hash_file(
    file: &std::fs::File,
    path: Option<&Path>,
    threads: usize,
) -> std::io::Result<(u64, String)> {
    hash_file_with_stop(file, path, threads, None)
}

pub(super) fn hash_file_with_stop(
    file: &std::fs::File,
    path: Option<&Path>,
    threads: usize,
    stop: Option<&HashStop>,
) -> std::io::Result<(u64, String)> {
    use blake3::hazmat::{Mode, left_subtree_len, merge_subtrees_root};
    if stop.is_some_and(HashStop::is_stopped) {
        return Err(std::io::Error::other("hashing cancelled"));
    }
    let size = file.metadata()?.len();
    let hash = if size < PARALLEL_HASH_MIN || threads < 2 {
        let mut hasher = blake3::Hasher::new();
        hash_range(file, &mut hasher, 0, size, stop)?;
        hasher.finalize()
    } else {
        // Two halves at the top, each split again until there's a part per thread.
        let depth = threads.ilog2() - 1;
        let left = left_subtree_len(size);
        let (l, r) = crate::threads::both(
            || subtree_cv(file, path, 0, left, depth, stop),
            || subtree_cv(file, path, left, size - left, depth, stop),
        )?;
        merge_subtrees_root(&l, &r, Mode::Hash)
    };
    Ok((size, hash.to_hex().to_string()))
}

/// The chaining value of the subtree of `len` bytes at `offset`, split in two
/// on a thread each, `depth` more times.
fn subtree_cv(
    file: &std::fs::File,
    path: Option<&Path>,
    offset: u64,
    len: u64,
    depth: u32,
    stop: Option<&HashStop>,
) -> std::io::Result<blake3::hazmat::ChainingValue> {
    use blake3::hazmat::{HasherExt, Mode, left_subtree_len, merge_subtrees_non_root};
    if stop.is_some_and(HashStop::is_stopped) {
        return Err(std::io::Error::other("hashing cancelled"));
    }
    if depth == 0 || len < PARALLEL_HASH_MIN / 2 {
        let mut hasher = blake3::Hasher::new();
        hasher.set_input_offset(offset);
        let own = path.map(std::fs::File::open).transpose()?;
        hash_range(own.as_ref().unwrap_or(file), &mut hasher, offset, len, stop)?;
        return Ok(hasher.finalize_non_root());
    }
    let left = left_subtree_len(len);
    let (l, r) = crate::threads::both(
        || subtree_cv(file, path, offset, left, depth - 1, stop),
        || subtree_cv(file, path, offset + left, len - left, depth - 1, stop),
    )?;
    Ok(merge_subtrees_non_root(&l, &r, Mode::Hash))
}

/// Feeds `len` bytes of `file` from `offset` to `hasher`, by position.
fn hash_range(
    file: &std::fs::File,
    hasher: &mut blake3::Hasher,
    mut offset: u64,
    mut len: u64,
    stop: Option<&HashStop>,
) -> std::io::Result<()> {
    let mut buf = vec![0u8; HASH_READ.min(usize::try_from(len).unwrap_or(usize::MAX))];
    while len > 0 {
        if stop.is_some_and(HashStop::is_stopped) {
            return Err(std::io::Error::other("hashing cancelled"));
        }
        let n = buf.len().min(usize::try_from(len).unwrap_or(usize::MAX));
        read_exact_at(file, &mut buf[..n], offset)?;
        hasher.update(&buf[..n]);
        if let Some(stop) = stop {
            stop.note_read(n as u64);
        }
        offset += n as u64;
        len -= n as u64;
    }
    Ok(())
}

/// Each queued file's size and digest, in order, several files at once; the
/// first that can't be read says why. One whose digest is known isn't read (its
/// size and time were checked before this).
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn hash_queued(
    specs: &[crate::QueuedFileSpec],
    platform: &dyn crate::Platform,
) -> std::result::Result<Vec<(u64, String)>, NotSent> {
    hash_queued_cancellable(specs, &[], platform, None)
}

/// `open`: the specs' files that are read from what's open, by index.
pub(super) fn hash_queued_cancellable(
    specs: &[crate::QueuedFileSpec],
    open: &[OpenSource],
    platform: &dyn crate::Platform,
    stop: Option<&HashStop>,
) -> std::result::Result<Vec<(u64, String)>, NotSent> {
    let one = |i: usize, threads: usize| -> std::result::Result<(u64, String), NotSent> {
        let spec = &specs[i];
        if stop.is_some_and(HashStop::is_stopped) {
            return Err(NotSent::Failed);
        }
        if spec.has_lasting_digest()
            && let Some(digest) = &spec.blake3
        {
            if let Some(stop) = stop {
                stop.note_read(spec.size);
            }
            return Ok((spec.size, digest.clone()));
        }
        if let Some(Some(file)) = open.get(i) {
            return hash_file_with_stop(file, None, threads, stop)
                .map_err(|_| NotSent::FileUnreadable { name: spec.name.clone() });
        }
        if let Some(uri) = spec.uri.as_deref() {
            let file = platform.open_uri(uri).map_err(|_| NotSent::FileGone { name: spec.name.clone() })?;
            return hash_file_with_stop(&file, None, threads, stop)
                .map_err(|_| NotSent::FileUnreadable { name: spec.name.clone() });
        }
        if spec.resolved {
            let file =
                open_resolved(&spec.path).map_err(|_| NotSent::FileChanged { name: spec.name.clone() })?;
            return hash_file_with_stop(&file, None, threads, stop)
                .map_err(|_| NotSent::FileUnreadable { name: spec.name.clone() });
        }
        let file =
            std::fs::File::open(&spec.path).map_err(|_| NotSent::FileGone { name: spec.name.clone() })?;
        hash_file_with_stop(&file, Some(&spec.path), threads, stop)
            .map_err(|_| NotSent::FileUnreadable { name: spec.name.clone() })
    };
    let threads = hash_threads();
    if specs.len() <= 1 || threads < 2 {
        return (0..specs.len()).map(|i| one(i, threads)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    type Hashed = std::result::Result<(u64, String), NotSent>;
    let results: Vec<std::sync::Mutex<Option<Hashed>>> =
        specs.iter().map(|_| std::sync::Mutex::new(None)).collect();
    crate::threads::on_several(threads.min(specs.len()), || {
        loop {
            if stop.is_some_and(HashStop::is_stopped) {
                break;
            }
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(result) = results.get(i) else { break };
            *result.lock().unwrap_or_else(|e| e.into_inner()) = Some(one(i, 1));
        }
    });
    results
        .into_iter()
        .zip(specs)
        .map(|(result, spec)| {
            result
                .into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(|| Err(NotSent::FileUnreadable { name: spec.name.clone() }))
        })
        .collect()
}

/// How much of each offered file is already here and can be kept: a part
/// file's length, or nothing for a complete one whose digest doesn't match (or
/// one longer than what's offered). What it says is complete has been checked.
pub(super) fn received_lengths(dir: &Path, files: &[FileEntry]) -> Vec<u64> {
    files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let path = dir.join(format!("{i}.part"));
            let len = std::fs::symlink_metadata(&path)
                .ok()
                .filter(|m| m.is_file() && !is_symlink_or_redirect_path(&path, m))
                .map(|m| m.len())
                .unwrap_or(0);
            match &file.blake3 {
                _ if len > file.size => 0,
                Some(expected) if len == file.size && file.size > 0 => {
                    if is_noted_checked(&path, expected) {
                        return file.size;
                    }
                    let matches = hash_path(&path, hash_threads())
                        .is_ok_and(|(_, actual)| actual.eq_ignore_ascii_case(expected));
                    if matches {
                        note_checked(&path, expected);
                        file.size
                    } else {
                        0
                    }
                }
                _ => len,
            }
        })
        .collect()
}

/// Where the note is that a part file's digest was checked: `0.ok` beside `0.part`.
fn checked_note(part: &Path) -> PathBuf {
    part.with_extension("ok")
}

/// What the note says: the digest, and the part's size and time, which change when
/// anything writes to it again.
fn checked_line(part: &Path, digest: &str) -> Option<String> {
    let meta = std::fs::symlink_metadata(part).ok().filter(std::fs::Metadata::is_file)?;
    let line = format!("{} {} {}", digest.to_ascii_lowercase(), meta.len(), crate::file_mtime_ms(&meta));
    Some(line)
}

/// Notes that the complete `part`, no longer open, has this digest. Best effort:
/// without the note it's read again on a resume.
pub(super) fn note_checked(part: &Path, digest: &str) {
    use std::io::Write;
    let big = std::fs::symlink_metadata(part).is_ok_and(|m| m.len() >= NOTE_CHECKED_MIN);
    let Some(line) = checked_line(part, digest).filter(|_| big) else { return };
    if let Ok(mut note) = open_safe_part_file(&checked_note(part), false) {
        let _ = note.set_len(0).and_then(|()| note.write_all(line.as_bytes()));
    }
}

fn is_noted_checked(part: &Path, digest: &str) -> bool {
    let note = checked_note(part);
    let small = std::fs::symlink_metadata(&note)
        .is_ok_and(|m| m.is_file() && m.len() < 256 && !is_symlink_or_redirect_path(&note, &m));
    small
        && checked_line(part, digest)
            .is_some_and(|line| std::fs::read(&note).is_ok_and(|n| n == line.as_bytes()))
}

/// Holds an incoming transfer's turn on its part files (`Shared::incoming_turn`).
pub(crate) struct IncomingTurn {
    pub(crate) shared: Arc<Shared>,
    pub(crate) key: (DeviceId, String),
    /// Fires when a newer attempt at this transfer arrives.
    pub(crate) stop: CancellationToken,
    pub(crate) held: Option<tokio::sync::OwnedMutexGuard<()>>,
}

impl Drop for IncomingTurn {
    fn drop(&mut self) {
        let mut turns = self.shared.incoming_turns.lock().unwrap_or_else(|e| e.into_inner());
        self.held = None;
        // Nobody else holds or waits for it: the entry can go.
        if turns.get(&self.key).is_some_and(|(lock, _)| Arc::strong_count(lock) == 1) {
            turns.remove(&self.key);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AcceptIncomingError {
    /// Another peer already owns `offer_id` before `ACCEPT` is sent.
    IdInUseBeforeAccept,
    /// Another peer registered `offer_id` while `ACCEPT` was in flight.
    IdInUseAfterAccept,
    /// This transfer was already cancelled by either side.
    Cancelled,
    /// Writing `ACCEPT` failed; any prior `Paused`/`Waiting` control entry and
    /// existing partials are left intact.
    WriteFailed,
}

async fn cleanup_empty_incoming_staging(
    shared: &Shared,
    peer: DeviceId,
    offer_id: &str,
    dir: &Path,
    have: &[u64],
) {
    if have.iter().all(|&n| n == 0) {
        let dir = dir.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
        shared.clear_incoming_target(peer, offer_id);
    }
}

/// Checks other-peer ownership, sends `FILES_ACCEPT`, and registers the
/// incoming transfer only after `ACCEPT` is written. Leaving registration
/// until after `write_accept` ensures a failed resume write never clobbers or
/// deletes a prior `Paused` / `Waiting` `TransferControl`, and a concurrent
/// local cancel during `write_accept` emits `Cancelled` cleanly.
pub(crate) async fn accept_and_register_incoming<F, E>(
    shared: &Shared,
    peer: DeviceId,
    offer_id: &str,
    dir: &Path,
    have: &[u64],
    write_accept: F,
) -> std::result::Result<(CancellationToken, tokio::sync::watch::Receiver<bool>), AcceptIncomingError>
where
    F: std::future::Future<Output = std::result::Result<(), E>>,
{
    if shared.is_transfer_owned_by_other_peer(offer_id, peer) {
        cleanup_empty_incoming_staging(shared, peer, offer_id, dir, have).await;
        return Err(AcceptIncomingError::IdInUseBeforeAccept);
    }
    if shared.is_transfer_cancelled(peer, offer_id) {
        shared.remove_incoming_staging_for(peer, offer_id).await;
        return Err(AcceptIncomingError::Cancelled);
    }
    if write_accept.await.is_err() {
        cleanup_empty_incoming_staging(shared, peer, offer_id, dir, have).await;
        return Err(AcceptIncomingError::WriteFailed);
    }
    let cancel = CancellationToken::new();
    match shared.try_register_incoming_transfer(offer_id, peer, cancel.clone()) {
        Ok(pause_rx) => Ok((cancel, pause_rx)),
        Err(crate::node::IncomingRegisterError::IdInUse) => {
            cleanup_empty_incoming_staging(shared, peer, offer_id, dir, have).await;
            Err(AcceptIncomingError::IdInUseAfterAccept)
        }
        Err(crate::node::IncomingRegisterError::Cancelled) => {
            shared.remove_incoming_staging_for(peer, offer_id).await;
            Err(AcceptIncomingError::Cancelled)
        }
    }
}

/// Answers an offer of files that are saved already: nothing is missing, and it's done.
/// The sender didn't hear so the first time (it paused or lost the connection just then).
async fn confirm_finished(offer: &FilesOffer, send: &mut SendStream, recv: &mut RecvStream) {
    let have = offer.files.iter().map(|f| f.size).collect();
    let Ok(accept) = Envelope::new(files::ACCEPT, &FilesAccept { have }) else { return };
    if write_frame(send, &accept.to_cbor()).await.is_err()
        || write_frame(send, &Envelope::empty(files::DONE).to_cbor()).await.is_err()
    {
        return;
    }
    let _ = send.finish();
    // The sender ends its side without a byte; then the answer has to reach it.
    let _ = tokio::time::timeout(REPLY_TIMEOUT, recv.read_to_end(1)).await;
    let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
}

/// Files `peer`'s share sheet sends with its own key (`crate::send_helper`): as from its
/// app, but nothing that would open by itself.
pub(crate) async fn receive_shared(shared: Arc<Shared>, peer: DeviceId, send: SendStream, recv: RecvStream) {
    receive_from(shared, peer, send, recv, true).await;
}

async fn receive(shared: Arc<Shared>, peer: DeviceId, send: SendStream, recv: RecvStream) {
    receive_from(shared, peer, send, recv, false).await;
}

async fn receive_from(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
    from_share_sheet: bool,
) {
    let offer = match tokio::time::timeout(REPLY_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(bytes))) => {
            Envelope::from_cbor(&bytes).ok().and_then(|e| e.expect_body::<FilesOffer>(files::OFFER).ok())
        }
        _ => None,
    };
    let Some(offer) = offer.filter(FilesOffer::is_valid) else {
        return refuse(&mut send, ErrorCode::BadMessage, "invalid offer").await;
    };
    if from_share_sheet && (offer.recording || offer.open_on_arrival || offer.share_on_arrival) {
        return refuse(&mut send, ErrorCode::Unsupported, "not taken from a share sheet").await;
    }
    if offer.recording {
        if !shared.we_offer(RECORDER) {
            return refuse(&mut send, ErrorCode::Unsupported, "recordings aren't supported").await;
        }
        if !shared.toggle_on(&peer, RECORDINGS_TOGGLE) {
            return refuse(&mut send, ErrorCode::Denied, "recordings are off for this device").await;
        }
    } else if !shared.toggle_on(&peer, TOGGLE) {
        return refuse(&mut send, ErrorCode::Denied, "files are off for this device").await;
    }
    // A PC hands over no more than fits; the rest waits for the app to be opened.
    if shared.is_visiting(&peer) && offer.total_size() > crate::VISIT_BYTES {
        return refuse(&mut send, ErrorCode::Other(crate::node::LATER.into()), "too much for a visit").await;
    }
    if shared.is_transfer_owned_by_other_peer(&offer.id, peer) {
        return refuse(&mut send, ErrorCode::BadMessage, "transfer id already in use").await;
    }
    if shared.is_transfer_cancelled(peer, &offer.id) {
        tracing::debug!(peer = %peer.short(), id = %offer.id, "refusing offer for cancelled transfer");
        let _ = recv.stop(VarInt::from_u32(files::CANCELLED));
        let _ = send.reset(VarInt::from_u32(files::CANCELLED));
        shared.remove_incoming_staging_for(peer, &offer.id).await;
        shared.notify_transfer_cancelled(peer, offer.id.clone());
        return;
    }
    let turn = shared.incoming_turn(peer, &offer.id).await;
    // Only now: the attempt before this one may just have saved it all.
    if shared.store.is_transfer_finished(&peer, &offer.id).unwrap_or(false) {
        tracing::debug!(peer = %peer.short(), id = %offer.id, "a transfer that's saved was offered again");
        #[cfg(feature = "test-support")]
        shared.holds.pass("files.saved_before").await;
        return confirm_finished(&offer, &mut send, &mut recv).await;
    }
    shared.wait_for_pending_photo_target(peer, &offer.id).await;
    let (save_to, staging) = match shared.prepare_incoming_staging_async(peer, &offer.id).await {
        Ok(pair) => pair,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(error = %e, "destination folder is unavailable for incoming files");
            return refuse(&mut send, ErrorCode::Internal, "destination folder is unavailable").await;
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't store incoming files");
            return refuse(&mut send, ErrorCode::Internal, "can't store files").await;
        }
    };
    let dir = staging.dir.clone();
    let part = |i: usize| dir.join(format!("{i}.part"));
    let have = {
        let (dir, files) = (dir.clone(), offer.files.clone());
        tokio::task::spawn_blocking(move || received_lengths(&dir, &files))
            .await
            .unwrap_or_else(|_| vec![0; offer.files.len()])
    };
    // What's still to come has to fit on the drive actually holding it (and the
    // destination drive as well when staging fell back to `data_dir/incoming`).
    // The sender reads Busy as "not enough space" (TransferFailure::NoSpace).
    // What other transfers coming in still bring is spoken for.
    let extra = room_to_copy_out(
        &offer.files,
        shared.copied_on_from.as_ref() == Some(&save_to)
                // The app's own folder and Downloads are one storage there, and the save is a copy.
                || (cfg!(target_os = "android") && !staging.on_destination),
    );
    let to_come = offer.total_size().saturating_sub(have.iter().sum()).saturating_add(extra);
    let set_aside = {
        let coming = Coming::new(&staging, &save_to, &offer.files, extra);
        let (dir, save, on_dest) = (dir.clone(), save_to.clone(), staging.on_destination);
        let shared = shared.clone();
        tokio::task::spawn_blocking(move || {
            let has_room = |more: u64, others: &dyn Fn(&Path) -> u64| {
                let free = |path: &Path| free_space(path).map(|free| free.saturating_sub(others(path)));
                let s_free = free(&dir);
                let d_free = if on_dest { s_free } else { free(&save) };
                has_space_once_freed(s_free, d_free, on_dest, to_come, more)
            };
            let coming = match set_room_aside(coming, |others| has_room(0, others)) {
                Ok(set_aside) => return Some(set_aside),
                Err(coming) => coming,
            };
            if let Some(root) = dir.parent().and_then(Path::parent) {
                let in_use = |peer: &str, id: &str| {
                    peer.parse::<DeviceId>().is_ok_and(|peer| shared.is_receiving(&peer, id))
                };
                make_room(root, &peer, in_use, |more| has_room(more, &needed_by_others));
            }
            set_room_aside(coming, |others| has_room(0, others)).ok()
        })
        .await
        .ok()
        .flatten()
    };
    let Some(set_aside) = set_aside else {
        cleanup_empty_incoming_staging(&shared, peer, &offer.id, &dir, &have).await;
        tracing::warn!(
            bytes = to_come,
            on_destination = staging.on_destination,
            "not enough space for incoming files"
        );
        return refuse(&mut send, ErrorCode::Busy, "not enough space").await;
    };
    let Ok(accept) = Envelope::new(files::ACCEPT, &FilesAccept { have: have.clone() }) else {
        cleanup_empty_incoming_staging(&shared, peer, &offer.id, &dir, &have).await;
        return;
    };
    let accept_bytes = accept.to_cbor();
    let accept_result = accept_and_register_incoming(
        &shared,
        peer,
        &offer.id,
        &dir,
        &have,
        write_frame(&mut send, &accept_bytes),
    )
    .await;
    let (cancel, mut pause_rx) = match accept_result {
        Ok(pair) => pair,
        Err(AcceptIncomingError::IdInUseBeforeAccept) => {
            return refuse(&mut send, ErrorCode::BadMessage, "transfer id already in use").await;
        }
        Err(AcceptIncomingError::IdInUseAfterAccept) | Err(AcceptIncomingError::Cancelled) => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            let _ = recv.stop(VarInt::from_u32(files::CANCELLED));
            return;
        }
        Err(AcceptIncomingError::WriteFailed) => return,
    };
    let open_on_arrival = offer.open_on_arrival
        && !offer.recording
        && offer.files.len() == 1
        && offer.files[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&offer.files[0].name);
    let transfer = Transfer {
        id: offer.id.clone(),
        device: peer,
        direction: Direction::Incoming,
        names: items(&offer.files).iter().map(|name| shown_name(name)).collect(),
        files: offer.files.len(),
        total: offer.total_size(),
        done: have.iter().sum(),
        reading: None,
        state: TransferState::Running,
        recording: offer.recording,
        markers: offer.markers.clone(),
        open_on_arrival,
        share_on_arrival: offer.share_on_arrival && !offer.recording && !offer.open_on_arrival,
    };
    let mut reporter = Reporter::new(shared.clone(), transfer);
    reporter.set(TransferState::Running);
    let speed = shared.session(&peer).map(|s| (super::speed::Speed::start(&s, reporter.transfer.done), s));
    let received = receive_bytes(
        &mut reporter,
        &offer,
        &have,
        &part,
        &mut send,
        &mut recv,
        &cancel,
        &mut pause_rx,
        &turn.stop,
    )
    .await;
    // All of it is here, or no more comes: saving moves the part files away.
    drop(set_aside);
    let state = match received {
        // Paused just as the last bytes came in: tell the sender, which is
        // waiting for the confirmation, as any other pause does.
        Ok(()) if *pause_rx.borrow() => {
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            TransferState::Paused
        }
        Ok(()) => match store(&shared, save_to.clone(), &offer, &part, &dir).await {
            Ok(saved) => {
                if from_share_sheet {
                    tracing::info!(
                        peer = %peer.short(),
                        files = offer.files.len(),
                        bytes = reporter.transfer.total,
                        via = crate::send_helper::VIA,
                        "files received"
                    );
                } else if let Some((speed, session)) = &speed {
                    speed.log(session, false, reporter.transfer.total);
                }
                if let Err(e) = shared.store.record_finished_transfer(&peer, &offer.id, crate::now_unix()) {
                    tracing::warn!(error = %e, "can't note a finished transfer");
                }
                shared.clear_incoming_target(peer, &offer.id);
                #[cfg(feature = "test-support")]
                shared.holds.pass("files.saved").await;
                let _ = write_frame(&mut send, &Envelope::empty(files::DONE).to_cbor()).await;
                let _ = send.finish();
                // Let the confirmation reach the sender before the stream goes.
                let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
                let kind = if offer.recording {
                    crate::TimelineKind::Recording
                } else if take_photo_transfer(peer, &offer.id) {
                    crate::TimelineKind::Photo
                } else {
                    crate::TimelineKind::File
                };
                let detail = if kind == crate::TimelineKind::Photo {
                    match offer.files.len() {
                        1 => "Photo".into(),
                        n => format!("{n} photos"),
                    }
                } else if open_on_arrival {
                    "Handoff document".into()
                } else {
                    transfer_timeline_detail(&offer.files, offer.recording, &offer.markers)
                };
                let target =
                    saved.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
                if !take_quiet_transfer(peer, &offer.id) {
                    let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
                        kind,
                        device_id: peer,
                        device_name: shared.peer_name(&peer),
                        incoming: true,
                        timestamp: crate::now_unix(),
                        title: transfer_timeline_title(&reporter.transfer.names),
                        detail,
                        target,
                        size_bytes: reporter.transfer.total,
                        duration_secs: 0,
                        ref_id: Some(offer.id.clone()),
                    });
                    if kind == crate::TimelineKind::File {
                        catch_late_photo_mark(&shared, peer, &offer.id);
                    }
                }
                TransferState::Done { saved }
            }
            Err(e) => {
                tracing::warn!(error = %e, "can't save received files");
                if is_missing_volume_error(&save_to, &e) {
                    shared.clear_incoming_target(peer, &offer.id);
                    let dir = dir.clone();
                    let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
                    refuse(&mut send, ErrorCode::Internal, "destination folder is unavailable").await;
                    TransferState::Failed(TransferFailure::Other("destination folder is unavailable".into()))
                } else {
                    let (code, said, failure) = save_failure(&e);
                    refuse(&mut send, code, said).await;
                    TransferState::Failed(failure)
                }
            }
        },
        Err(state) => {
            if state == TransferState::Cancelled {
                if !shared.is_transfer_cancelled(peer, &offer.id) {
                    shared.record_transfer_cancelled(peer, &offer.id, false);
                }
                let _ = take_photo_transfer(peer, &offer.id);
                let _ = take_quiet_transfer(peer, &offer.id);
                shared.clear_incoming_target(peer, &offer.id);
                let dir = dir.clone();
                let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
            }
            state
        }
    };
    if state == TransferState::Paused
        && let Some(session) = shared.session(&peer)
        && let Ok(env) = Envelope::new(
            types::FILES_PAUSED,
            &FilesPaused { id: offer.id.clone(), have: reporter.transfer.done },
        )
    {
        // An older sender ignores it.
        shared.runtime.spawn(async move {
            let _ = session.send(env).await;
        });
    }
    if matches!(state, TransferState::Paused | TransferState::Waiting) {
        // Shown first: a cancel from here on is reported after it, below or
        // by the cancel itself.
        reporter.set(state);
        if shared.incoming_attempt_ended(&offer.id, peer, &reporter.transfer, &cancel) {
            return;
        }
        // Cancelled while this attempt was stopping: the cancel left it to
        // this attempt to report, and to remove what arrived.
        if !shared.is_transfer_cancelled(peer, &offer.id) {
            shared.record_transfer_cancelled(peer, &offer.id, false);
        }
        let _ = take_photo_transfer(peer, &offer.id);
        let _ = take_quiet_transfer(peer, &offer.id);
        shared.clear_incoming_target(peer, &offer.id);
        let dir = dir.clone();
        let _ = tokio::task::spawn_blocking(move || remove_incoming_staging(&dir)).await;
        reporter.set(TransferState::Cancelled);
        return;
    }
    reporter.set(state);
    shared.unregister_incoming_transfer(&offer.id, peer);
}

#[allow(clippy::too_many_arguments)]
/// Reads each file's remaining bytes, from where the receiver is, in
/// blocks; stops early when the sending side is gone.
pub(super) fn read_ahead(
    plan: Vec<(ReadSource, u64, u64)>,
    blocks: &tokio::sync::mpsc::Sender<std::result::Result<Bytes, TransferFailure>>,
) {
    for (source, mut at, mut left) in plan {
        // Read by position (never through a shared cursor): an older attempt's
        // reader may still hold the same open file.
        let by_path = match &source {
            ReadSource::Path(path) => Some(std::fs::File::open(path)),
            ReadSource::Resolved(path) => Some(open_resolved(path)),
            ReadSource::File(_) | ReadSource::Uri(..) => None,
        };
        let file = match (by_path, source) {
            (Some(opened), _) => match opened {
                Ok(f) => f,
                Err(e) => {
                    let failure = TransferFailure::Other(format!("can't read a file: {}", e.kind()));
                    let _ = blocks.blocking_send(Err(failure));
                    return;
                }
            },
            (None, ReadSource::File(f)) => f,
            (None, ReadSource::Uri(uri, platform)) => match platform.open_uri(&uri) {
                Ok(f) => f,
                Err(_) => {
                    let failure = TransferFailure::Other("can't read a file".into());
                    let _ = blocks.blocking_send(Err(failure));
                    return;
                }
            },
            // Opened above.
            (None, ReadSource::Path(_) | ReadSource::Resolved(_)) => return,
        };
        while left > 0 {
            let mut block = vec![0u8; BLOCK.min(usize::try_from(left).unwrap_or(usize::MAX))];
            if let Err(e) = read_exact_at(&file, &mut block, at) {
                let failure = if e.kind() == std::io::ErrorKind::UnexpectedEof {
                    TransferFailure::Other("a file got shorter while sending".into())
                } else {
                    TransferFailure::Other(format!("can't read a file: {}", e.kind()))
                };
                let _ = blocks.blocking_send(Err(failure));
                return;
            }
            at += block.len() as u64;
            left -= block.len() as u64;
            if blocks.blocking_send(Ok(Bytes::from(block))).is_err() {
                return;
            }
        }
    }
}

/// Fills `block` from `at`, whatever the file's position is. Handles from
/// `try_clone` share one position, and a reader from an attempt that just ended
/// can still be going: moving it under the next one would send the wrong bytes.
pub(super) fn read_exact_at(file: &std::fs::File, block: &mut [u8], at: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, block, at)
    }
    #[cfg(windows)]
    {
        let mut filled = 0;
        while filled < block.len() {
            let offset = at + filled as u64;
            match std::os::windows::fs::FileExt::seek_read(file, &mut block[filled..], offset) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
