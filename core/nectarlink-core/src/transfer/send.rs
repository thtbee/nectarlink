// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Sending ----

/// Starts sending files; progress and the outcome arrive as
/// [`NodeEvent::Transfer`]. Returns the transfer's ID.
pub(crate) async fn send(shared: &Arc<Shared>, peer: DeviceId, files: Vec<OutgoingFile>) -> Result<String> {
    enqueue_outgoing(shared, peer, files, false, Vec::new(), None, Arrival::Save).await
}

/// [`send`] as the transfer `id`, to finish one that something else began with that ID: the
/// share sheet of an iPhone ([`crate::send_helper`]). Once it's in the queue, it isn't put
/// there again.
pub(crate) async fn send_as(
    shared: &Arc<Shared>,
    peer: DeviceId,
    id: String,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    if !nectarlink_protocol::messages::is_valid_transfer_id(&id) {
        return Err(Error::Protocol("invalid transfer ID".into()));
    }
    if shared.store.get_queue_item(&id)?.is_some() {
        return Ok(id);
    }
    enqueue_outgoing(shared, peer, files, false, Vec::new(), Some(id), Arrival::Save).await
}

/// Starts sending a handed-off document that should open with the default app
/// on the receiving device once it arrives (`docs/protocol/files.md`).
pub(crate) async fn send_handoff(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    let arrival = if files.len() == 1
        && files[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&files[0].name)
    {
        Arrival::Open
    } else {
        Arrival::Save
    };
    enqueue_outgoing(shared, peer, files, false, Vec::new(), None, arrival).await
}

/// [`send`] for files another app on this device handed over: the receiver
/// saves them and leaves its clipboard alone ([`is_from_app`]).
pub(crate) async fn send_from_app(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    enqueue_outgoing(shared, peer, files, false, Vec::new(), None, Arrival::FromApp).await
}

/// Starts sending files for the receiving device's share chooser.
pub(crate) async fn send_share(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    enqueue_outgoing(shared, peer, files, false, Vec::new(), None, Arrival::Share).await
}

/// Starts sending photos requested via `photos.get`. Returns the transfer's ID
/// and a one-shot gate that the caller fires once `photos.sending` has been
/// sent on the control stream, so `FILES_OFFER` doesn't overtake it.
///
/// Only then are the files read for their digests, which takes minutes for many
/// videos: the device that asked waits a few seconds for its answer, and what came
/// after that landed in the wrong folder. One that can't be read is left out.
///
/// `backup`: for the PC's photo backup, so it's told as
/// [`NodeEvent::PhotoBackupSending`] and leaves nothing in the Timeline.
pub(crate) async fn send_photos_files(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: PhotoFiles,
    backup: bool,
) -> Result<(String, tokio::sync::oneshot::Sender<()>)> {
    if !shared.store.is_paired(&peer)? {
        return Err(Error::NotPaired);
    }
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let (mut photos, later) = match files {
        PhotoFiles::Open(files) => (OpenPhotos::new(shared, files).await?, None),
        PhotoFiles::Later(open) => (OpenPhotos::default(), Some(open)),
    };
    let entries: Vec<FileEntry> = photos.files.iter().map(|(entry, _)| entry.clone()).collect();
    let id = new_id();
    let transfer = Transfer {
        id: id.clone(),
        device: peer,
        direction: Direction::Outgoing,
        names: items(&entries),
        files: entries.len(),
        total: total_size(&entries),
        done: 0,
        reading: None,
        state: TransferState::Waiting,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };
    // The user's cancel only: shutting down interrupts a transfer (so it
    // can resume later), it doesn't cancel it.
    let cancel = CancellationToken::new();
    let mut pause_rx = shared.register_transfer_control(&id, peer, Direction::Outgoing, cancel.clone());
    let mut reporter = Reporter::new(shared.clone(), transfer);
    reporter.backup = backup;
    // Photos still to be opened have no names to show yet.
    if later.is_none() {
        reporter.set(TransferState::Waiting);
    }
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let shared = reporter.shared.clone();
        let state = if ready_rx.await.is_err() {
            // The answer didn't go out: nobody waits for these.
            TransferState::Failed(TransferFailure::Unreachable)
        } else {
            #[cfg(feature = "test-support")]
            shared.holds.pass("photos.read").await;
            if let Some(open) = later {
                photos = tokio::select! {
                    opened = open_photos(&shared, open) => opened,
                    () = shared.cancel.cancelled() => OpenPhotos::default(),
                };
            }
            let opened = std::mem::take(&mut photos.files);
            let stop =
                HashStop { cancel: cancel.clone(), shutdown: shared.cancel.clone(), read: Arc::default() };
            let reading = hash_sources(&shared, opened, &stop);
            let opened = if backup {
                reading.await
            } else {
                while_reading(&shared, &reporter.transfer, &stop.read, reading).await
            };
            if cancel.is_cancelled() {
                TransferState::Cancelled
            } else if shared.cancel.is_cancelled() {
                TransferState::Failed(TransferFailure::Interrupted)
            } else if opened.is_empty() {
                // It was told these are coming.
                shared.record_transfer_cancelled(peer, &reporter.transfer.id, true);
                shared.notify_transfer_cancelled(peer, reporter.transfer.id.clone());
                TransferState::Failed(TransferFailure::Other("can't read the photos".into()))
            } else {
                let entries: Vec<FileEntry> = opened.iter().map(|(entry, _)| entry.clone()).collect();
                reporter.transfer.names = items(&entries);
                reporter.transfer.files = entries.len();
                reporter.transfer.total = total_size(&entries);
                send_until_done(&mut reporter, opened, &cancel, &mut pause_rx).await
            }
        };
        for path in &photos.paths {
            shared.platform.photo_file_done(path);
        }
        if matches!(state, TransferState::Done { .. }) && !backup {
            let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
                kind: crate::TimelineKind::Photo,
                device_id: peer,
                device_name: shared.peer_name(&peer),
                incoming: false,
                timestamp: crate::now_unix(),
                title: transfer_timeline_title(&reporter.transfer.names),
                detail: match reporter.transfer.files {
                    1 => "File".into(),
                    n => format!("{n} files"),
                },
                target: photos.targets.join("\n"),
                size_bytes: reporter.transfer.total,
                duration_secs: 0,
                ref_id: Some(reporter.transfer.id.clone()),
            });
        }
        // Photos that never opened weren't shown, so there's nothing to end.
        if backup || !reporter.transfer.names.is_empty() {
            reporter.set(state);
        }
        shared.unregister_transfer(&reporter.transfer.id);
    });
    Ok((id, ready_tx))
}

/// The photos a PC asked for: open already, or opened once it knows they're coming
/// ([`Platform::photos_open_slowly`](crate::Platform::photos_open_slowly)).
pub(crate) enum PhotoFiles {
    Open(Vec<OutgoingFile>),
    /// Blocks, for as long as they take to come from the cloud.
    Later(Box<dyn FnOnce() -> Vec<OutgoingFile> + Send>),
}

#[derive(Default)]
struct OpenPhotos {
    files: Vec<(FileEntry, OutgoingDataSource)>,
    /// What the Timeline opens for them.
    targets: Vec<String>,
    /// Files by path, which the platform may take away afterwards.
    paths: Vec<PathBuf>,
}

impl OpenPhotos {
    async fn new(shared: &Shared, files: Vec<OutgoingFile>) -> Result<OpenPhotos> {
        if files.is_empty() || files.len() > files::MAX_FILES {
            return Err(Error::Protocol("send between 1 and 5000 files".into()));
        }
        let mut photos = OpenPhotos::default();
        for file in files {
            photos.add(shared, file).await?;
        }
        Ok(photos)
    }

    async fn add(&mut self, shared: &Shared, file: OutgoingFile) -> std::io::Result<()> {
        let source = match file.source {
            FileSource::Path(path) => {
                self.targets.push(outgoing_target_path(&path, None));
                self.paths.push(path.clone());
                OutgoingDataSource::Path(path)
            }
            FileSource::Resolved(path) => {
                self.targets.push(outgoing_target_path(&path, None));
                self.paths.push(path.clone());
                OutgoingDataSource::Resolved(path)
            }
            FileSource::Uri(uri) => {
                self.targets.push(uri.clone());
                OutgoingDataSource::Uri(uri)
            }
            FileSource::File(handle) => OutgoingDataSource::File(tokio::fs::File::from_std(handle)),
        };
        let size = source.size(shared).await?;
        let entry = FileEntry { name: safe_file_name(&file.name), size, folder: None, blake3: None };
        self.files.push((entry, source));
        Ok(())
    }
}

/// Opens the photos a PC was told are coming. One that can't be read is left out.
async fn open_photos(shared: &Shared, open: Box<dyn FnOnce() -> Vec<OutgoingFile> + Send>) -> OpenPhotos {
    let files = tokio::task::spawn_blocking(open).await.unwrap_or_default();
    let mut photos = OpenPhotos::default();
    for file in files {
        if let Err(e) = photos.add(shared, file).await {
            tracing::info!(kind = %e.kind(), "a requested photo can't be read");
        }
    }
    photos
}

fn total_size(entries: &[FileEntry]) -> u64 {
    entries.iter().map(|e| e.size).fold(0, u64::saturating_add)
}

/// Does `work`, which reads a transfer's files before the first byte goes, and
/// shows every [`READING_EVERY`] how far it is, as `read` counts it. Files read
/// sooner than that show nothing of it.
pub(super) async fn while_reading<T>(
    shared: &Shared,
    transfer: &Transfer,
    read: &std::sync::atomic::AtomicU64,
    work: impl Future<Output = T>,
) -> T {
    let mut work = std::pin::pin!(work);
    let mut shown = None;
    loop {
        tokio::select! {
            biased;
            done = &mut work => {
                if shown.is_some() {
                    shared.emit(NodeEvent::Transfer(transfer.clone()));
                }
                return done;
            }
            () = tokio::time::sleep(READING_EVERY) => {}
        }
        let so_far = Some(read.load(std::sync::atomic::Ordering::Relaxed).min(transfer.total));
        if so_far != shown {
            shown = so_far;
            shared.emit(NodeEvent::Transfer(Transfer { reading: so_far, ..transfer.clone() }));
        }
    }
}

/// The files with the size and digest each has now, those that can't be read left
/// out. Ends early when `stop` says so.
async fn hash_sources(
    shared: &Arc<Shared>,
    files: Vec<(FileEntry, OutgoingDataSource)>,
    stop: &HashStop,
) -> Vec<(FileEntry, OutgoingDataSource)> {
    let mut hashed = Vec::with_capacity(files.len());
    for (mut entry, source) in files {
        if stop.is_stopped() {
            break;
        }
        match source.hash(shared, stop.clone()).await {
            Ok((size, digest)) => {
                (entry.size, entry.blake3) = (size, Some(digest));
                hashed.push((entry, source));
            }
            Err(e) => tracing::info!(kind = %e.kind(), "a requested photo can't be read"),
        }
    }
    hashed
}

/// Starts sending a voice recording and its markers (`docs/protocol/recorder.md`);
/// progress and the outcome arrive as [`NodeEvent::Transfer`]. Returns the transfer's ID.
pub(crate) async fn send_recording(
    shared: &Arc<Shared>,
    peer: DeviceId,
    mut file: OutgoingFile,
    markers: Vec<RecordingMarker>,
) -> Result<String> {
    file.folder = None;
    let clean_markers = sanitize_markers(markers);
    enqueue_outgoing(shared, peer, vec![file], true, clean_markers, None, Arrival::Save).await
}

fn sanitize_markers(markers: Vec<RecordingMarker>) -> Vec<RecordingMarker> {
    markers
        .into_iter()
        .take(files::MAX_MARKERS)
        .map(|m| {
            let label = m.label.and_then(|raw| {
                let mut clean: String = raw
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect::<String>()
                    .trim()
                    .to_owned();
                while clean.len() > files::MAX_MARKER_LABEL_BYTES {
                    clean.pop();
                }
                let trimmed = clean.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            });
            RecordingMarker { at_ms: m.at_ms, label }
        })
        .collect()
}

pub(crate) fn outgoing_target_path(path: &Path, folder: Option<&str>) -> String {
    if let Some(f) = folder {
        let depth = f.split('/').filter(|s| !s.is_empty()).count();
        let mut p = path;
        for _ in 0..depth {
            if let Some(parent) = p.parent() {
                p = parent;
            }
        }
        p.to_string_lossy().into_owned()
    } else {
        path.to_string_lossy().into_owned()
    }
}

/// Reads the size and time of each file to queue, and copies open files
/// (which can't be reopened later) into `stage_dir`, hashing them on the way.
/// With `send_open`, one that can be read again from the start isn't copied but
/// handed back open, at its index: its spec says where its copy goes if it has to wait.
/// Blocking: run it off the async workers. On an error, what was staged so far
/// stays in `stage_dir` for the caller to remove.
pub(super) fn prepare_outgoing(
    files: Vec<OutgoingFile>,
    stage_dir: &Path,
    platform: &dyn crate::Platform,
    max_staged_bytes: Option<u64>,
    send_open: bool,
) -> Result<(Vec<crate::QueuedFileSpec>, Vec<FileEntry>, Vec<OpenSource>)> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut specs = Vec::with_capacity(files.len());
    let mut entries = Vec::with_capacity(files.len());
    let mut open: Vec<OpenSource> = vec![None; files.len()];
    // One copy buffer for every open file in the list.
    let mut buf: Vec<u8> = Vec::new();
    let mut staged_so_far: u64 = 0;
    for (idx, file) in files.into_iter().enumerate() {
        let clean_name = safe_file_name(&file.name);
        let spec = match file.source {
            FileSource::Path(path) => {
                let meta = std::fs::File::open(&path)?.metadata()?;
                crate::QueuedFileSpec {
                    path,
                    uri: None,
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: false,
                    resolved: false,
                    blake3: None,
                }
            }
            FileSource::Resolved(path) => {
                let meta = open_resolved(&path)?.metadata()?;
                crate::QueuedFileSpec {
                    path,
                    uri: None,
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: false,
                    resolved: true,
                    blake3: None,
                }
            }
            FileSource::Uri(uri) => {
                let opened = platform
                    .open_uri(&uri)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
                let meta = opened.metadata()?;
                crate::QueuedFileSpec {
                    path: PathBuf::new(),
                    uri: Some(uri),
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: false,
                    resolved: false,
                    blake3: None,
                }
            }
            FileSource::File(src) if send_open && can_read_again(&src) => {
                let meta = src.metadata()?;
                open[idx] = Some(Arc::new(src));
                crate::QueuedFileSpec {
                    path: stage_path(stage_dir, idx, &clean_name),
                    uri: None,
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: true,
                    resolved: false,
                    blake3: None,
                }
            }
            FileSource::File(mut src) => {
                std::fs::create_dir_all(stage_dir)?;
                let stage_path = stage_path(stage_dir, idx, &clean_name);
                let _ = src.seek(SeekFrom::Start(0));
                let mut dst = std::fs::File::create(&stage_path)?;
                // Hashed while it's copied, in large pieces: hashing the copy
                // before sending read the whole file a second time.
                let mut hasher = blake3::Hasher::new();
                if buf.is_empty() {
                    buf = vec![0u8; HASH_READ];
                }
                loop {
                    let n = match src.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e.into()),
                    };
                    staged_so_far = staged_so_far.saturating_add(n as u64);
                    if let Some(budget) = max_staged_bytes
                        && staged_so_far > budget
                    {
                        return Err(Error::QueueFull(crate::QueueFullError {
                            kind: crate::QueueFullKind::BytesLimit,
                            requested: staged_so_far,
                            used: crate::MAX_QUEUE_ACTIVE_BYTES.saturating_sub(budget),
                            limit: crate::MAX_QUEUE_ACTIVE_BYTES,
                        }));
                    }
                    hasher.update(&buf[..n]);
                    dst.write_all(&buf[..n])?;
                }
                dst.flush()?;
                let meta = dst.metadata()?;
                crate::QueuedFileSpec {
                    path: stage_path,
                    uri: None,
                    name: clean_name.clone(),
                    folder: file.folder.clone(),
                    size: meta.len(),
                    mtime_ms: crate::file_mtime_ms(&meta),
                    staged: true,
                    resolved: false,
                    blake3: Some(hasher.finalize().to_hex().to_string()),
                }
            }
        };
        entries.push(FileEntry {
            name: clean_name,
            size: spec.size,
            folder: file.folder,
            blake3: Some("0".repeat(64)),
        });
        specs.push(spec);
    }
    Ok((specs, entries, open))
}

/// Where the copy of an open file goes, the `idx`th of its transfer.
fn stage_path(stage_dir: &Path, idx: usize, clean_name: &str) -> PathBuf {
    stage_dir.join(format!("{idx}_{}", storable_name(clean_name)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrival {
    Save,
    Open,
    Share,
    FromApp,
}

async fn enqueue_outgoing(
    shared: &Arc<Shared>,
    peer: DeviceId,
    files: Vec<OutgoingFile>,
    recording: bool,
    markers: Vec<RecordingMarker>,
    known_id: Option<String>,
    arrival: Arrival,
) -> Result<String> {
    if files.is_empty() || files.len() > files::MAX_FILES || (recording && files.len() != 1) {
        return Err(Error::Protocol("send between 1 and 5000 files".into()));
    }
    if !shared.store.is_paired(&peer)? {
        if !recording && arrival != Arrival::Share && shared.localsend.has_peer(&peer) {
            return crate::localsend::send_files(shared, peer, files).await;
        }
        return Err(Error::NotPaired);
    }
    let toggle = if recording { RECORDINGS_TOGGLE } else { TOGGLE };
    if !shared.toggle_on(&peer, toggle) {
        return Err(Error::Denied);
    }

    let id = match known_id {
        Some(id) => id,
        None if arrival == Arrival::FromApp => format!("{FROM_APP}{}", new_id()),
        None => new_id(),
    };
    if files.iter().any(|file| file.folder.as_deref().is_some_and(|f| !is_valid_folder(f))) {
        return Err(Error::Protocol("invalid folder name".into()));
    }
    let queue_kind = if recording {
        crate::QueueKind::Recording
    } else if arrival == Arrival::Open
        && files.len() == 1
        && files[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&safe_file_name(&files[0].name))
    {
        crate::QueueKind::HandoffDocument
    } else if files.iter().any(|f| f.folder.is_some()) {
        crate::QueueKind::Folder
    } else {
        crate::QueueKind::Files
    };
    // Check queue capacity BEFORE copying any FileSource::File bytes to disk,
    // so an over-cap selection fails immediately without wasting phone storage.
    let estimated_staged_bytes: u64 = files
        .iter()
        .filter_map(|f| match &f.source {
            FileSource::File(file) => file.metadata().ok().map(|m| m.len()),
            FileSource::Path(_) | FileSource::Resolved(_) | FileSource::Uri(_) => None,
        })
        .fold(0u64, u64::saturating_add);
    let remaining_budget = shared.store.check_queue_capacity(queue_kind, estimated_staged_bytes)?;
    // Sent at once, an open file needs no copy. One that has to wait does: this app may
    // have ended by then. That can still turn out differently ([`copy_unless_sent`]).
    let open_files = files.iter().filter(|f| matches!(f.source, FileSource::File(_))).count();
    let send_open = (1..=MAX_OPEN_SOURCES).contains(&open_files)
        && shared.has_network_session(&peer)
        && !shared.store.has_active_files_for_peer(&peer, None)?;
    // One blocking task for the whole list: a hop per file added up for a
    // folder of thousands.
    let stage_dir = shared.queue_staging_dir().join(&id);
    let platform = shared.platform.clone();
    let prepared = tokio::task::spawn_blocking(move || {
        prepare_outgoing(files, &stage_dir, platform.as_ref(), Some(remaining_budget), send_open)
    })
    .await;
    let (specs, entries, open) = match prepared {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(Error::QueueFull(err))) => {
            cleanup_staging_id(shared, &id);
            return Err(crate::store::record_queue_full(queue_kind, err));
        }
        Ok(Err(e)) => {
            cleanup_staging_id(shared, &id);
            return Err(e);
        }
        Err(e) => {
            cleanup_staging_id(shared, &id);
            return Err(Error::Internal(e.to_string()));
        }
    };

    let open_on_arrival = arrival == Arrival::Open
        && !recording
        && entries.len() == 1
        && entries[0].folder.is_none()
        && crate::handoff::is_safe_handoff_document(&entries[0].name);

    let share_on_arrival = arrival == Arrival::Share;
    let offer = Envelope::new(
        files::OFFER,
        &FilesOffer {
            id: id.clone(),
            files: entries.clone(),
            recording,
            markers: markers.clone(),
            open_on_arrival,
            share_on_arrival,
        },
    )
    .map_err(|e| {
        cleanup_staging_id(shared, &id);
        Error::Protocol(e.to_string())
    })?;
    if offer.to_cbor().len() > nectarlink_protocol::MAX_FRAME_LEN {
        cleanup_staging_id(shared, &id);
        return Err(Error::TooLarge);
    }

    let payload = if recording {
        let spec =
            specs.into_iter().next().ok_or_else(|| Error::Protocol("missing recording file".into()))?;
        crate::QueuePayload::Recording { file: spec, markers: markers.clone() }
    } else if open_on_arrival {
        let spec = specs.into_iter().next().ok_or_else(|| Error::Protocol("missing handoff file".into()))?;
        crate::QueuePayload::HandoffDocument { file: spec, position_json: None }
    } else if specs.iter().any(|s| s.folder.is_some()) {
        let root_name = specs
            .iter()
            .find_map(|s| s.folder.as_deref().map(|f| f.split('/').next().unwrap_or(f).to_owned()))
            .unwrap_or_else(|| "Folder".into());
        crate::QueuePayload::Folder { root_name, files: specs, share_on_arrival }
    } else {
        crate::QueuePayload::Files { files: specs, share_on_arrival }
    };

    // Before the queue has it: its worker may take it at once.
    shared.open_sources.keep(&id, open);
    let (queued_item, inserted) =
        match shared.store.enqueue_send_item_or_existing(&id, &peer, &payload, None, crate::now_unix_ms()) {
            Ok(res) => res,
            Err(e) => {
                cleanup_staging_id(shared, &id);
                return Err(e);
            }
        };
    if !inserted {
        cleanup_staging_id(shared, &id);
        tracing::debug!(existing_id = %queued_item.id, "ignoring duplicate active outgoing file send");
        return Ok(queued_item.id);
    }

    let cancel = CancellationToken::new();
    let _ = shared.register_transfer_control(&id, peer, Direction::Outgoing, cancel.clone());

    let transfer = Transfer {
        id: id.clone(),
        device: peer,
        direction: Direction::Outgoing,
        names: items(&entries),
        files: entries.len(),
        total: entries.iter().map(|e| e.size).fold(0, u64::saturating_add),
        done: 0,
        reading: None,
        state: TransferState::Waiting,
        recording,
        markers,
        open_on_arrival,
        share_on_arrival,
    };
    if let Some(sending) = shared.open_sources.watch(&id) {
        let (shared, transfer, specs) = (shared.clone(), transfer.clone(), payload.files_vec());
        tokio::spawn(async move {
            let stopped = shared.cancel.clone();
            tokio::select! {
                () = stopped.cancelled() => {}
                () = copy_unless_sent(&shared, &transfer, &specs, &cancel, sending) => {}
            }
        });
    }
    shared.emit(NodeEvent::QueueChanged);
    shared.emit(NodeEvent::Transfer(transfer));
    shared.queue_notify.notify_waiters();
    Ok(id)
}

/// The failure behind `why`, for one that's found before the sending starts.
fn failure_of(why: &NotSent) -> TransferFailure {
    match why {
        NotSent::ShareAgain => TransferFailure::ShareAgain,
        why => TransferFailure::Other(why.to_string()),
    }
}

impl From<&TransferFailure> for NotSent {
    fn from(failure: &TransferFailure) -> Self {
        match failure {
            TransferFailure::Denied => NotSent::Refused,
            TransferFailure::Unreachable => NotSent::Unreachable,
            TransferFailure::NoSpace => NotSent::PeerFull,
            TransferFailure::Interrupted => NotSent::Interrupted,
            TransferFailure::Integrity => NotSent::Damaged,
            TransferFailure::ShareAgain => NotSent::ShareAgain,
            TransferFailure::NoSpaceToWait => NotSent::NoRoomToKeep,
            TransferFailure::Other(msg) => msg.as_str().into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BluetoothWait {
    NetworkReady,
    Disconnected,
    Cancelled,
    Shutdown,
    Expired,
    Paused,
    /// The waiting item's file list changed (e.g. one file was cancelled);
    /// re-read the item from the queue.
    Changed,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct BluetoothWaitConfig {
    pub(super) poll_every: Duration,
    pub(super) expires_at_ms: i64,
}

async fn token_cancelled(token: Option<&CancellationToken>) {
    match token {
        Some(t) => t.cancelled().await,
        None => std::future::pending().await,
    }
}

async fn pause_changed(pause_rx: Option<&mut tokio::sync::watch::Receiver<bool>>) -> bool {
    match pause_rx {
        Some(rx) => rx.changed().await.is_ok(),
        None => std::future::pending().await,
    }
}

/// Waits while a peer's active session is on Bluetooth (which carries no file
/// streams), waking immediately on disconnect, cancel, pause, shutdown, or
/// queue notifications, and polling at `cfg.poll_every` (capped by
/// `cfg.expires_at_ms`) for an in-place migration off Bluetooth (#1220).
///
/// A closed pause channel is not a cancel: the wait stops watching it and
/// goes on until one of the other wake-ups.
///
/// When the session is already off Bluetooth, returns `NetworkReady` right away
/// without invoking `stop_early`, so the caller's normal cancel/error cleanup
/// path always runs on Wi-Fi/cable links.
pub(super) async fn wait_for_network_path<F, S>(
    mut session_state: F,
    cfg: BluetoothWaitConfig,
    cancel: Option<&CancellationToken>,
    shutdown: &CancellationToken,
    notify: &tokio::sync::Notify,
    mut pause_rx: Option<&mut tokio::sync::watch::Receiver<bool>>,
    mut stop_early: S,
) -> BluetoothWait
where
    F: FnMut() -> Option<(bool, CancellationToken)>,
    S: FnMut() -> Option<BluetoothWait>,
{
    loop {
        // Register before inspecting the session so a reconnect, cancel, or
        // session replacement in between still wakes this task.
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let Some((on_bluetooth, session_cancel)) = session_state() else {
            return BluetoothWait::Disconnected;
        };
        if !on_bluetooth {
            return BluetoothWait::NetworkReady;
        }
        if shutdown.is_cancelled() {
            return BluetoothWait::Shutdown;
        }
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return BluetoothWait::Cancelled;
        }
        if let Some(early) = stop_early() {
            return early;
        }
        let sleep_for = if cfg.expires_at_ms > 0 {
            let now = crate::now_unix_ms();
            if now >= cfg.expires_at_ms {
                return BluetoothWait::Expired;
            }
            cfg.poll_every.min(Duration::from_millis((cfg.expires_at_ms - now) as u64))
        } else {
            cfg.poll_every
        };
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => return BluetoothWait::Shutdown,
            _ = token_cancelled(cancel) => return BluetoothWait::Cancelled,
            changed = pause_changed(pause_rx.as_deref_mut()) => {
                if changed {
                    return BluetoothWait::Paused;
                }
                // The pause sender is gone without a cancel (the transfer's
                // control was replaced or removed). Stop watching it, or
                // every pass would wake at once and spin.
                pause_rx = None;
            }
            _ = session_cancel.cancelled() => {}
            _ = &mut notified => {}
            _ = tokio::time::sleep(sleep_for) => {}
        }
    }
}

/// Whether the queued item is already failed or expired (or gone).
fn queue_item_over(shared: &Shared, id: &str) -> bool {
    matches!(
        shared.store.get_queue_item(id),
        Ok(None)
            | Ok(Some((
                crate::QueueItem {
                    status: crate::QueueStatus::Failed { .. } | crate::QueueStatus::Expired { .. },
                    ..
                },
                ..
            )))
    )
}

/// Marks a queued item expired once its Bluetooth wait ran past the
/// deadline. The deadline stands in for "now" when the clock reads earlier,
/// so a clock that steps back can't leave the item waiting. A busy database
/// is tried again a few times. Does nothing when the item is already over,
/// so an early stop never expires other items ahead of their deadline.
async fn expire_after_wait(shared: &Shared, id: &str, expires_at: i64) {
    if queue_item_over(shared, id) {
        return;
    }
    for _ in 0..20 {
        match shared.expire_queue(crate::now_unix_ms().max(expires_at)) {
            Ok(_) => return,
            Err(e) => {
                tracing::debug!(error = %e, "can't expire the queue item yet");
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
}

/// Whether the send went along to its device's new pairing while this worker had it, paused, for
/// the old one, which ended. It waits for the new one then, still paused.
fn moved_on(shared: &Shared, item: &crate::QueueItem) -> bool {
    if !matches!(shared.store.get_queue_item(&item.id), Ok(Some((now, ..))) if now.peer != item.peer) {
        return false;
    }
    let _ = shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, None);
    shared.emit(NodeEvent::QueueChanged);
    shared.tell_queued_send(&item.id);
    shared.queue_notify.notify_waiters();
    true
}

pub(crate) async fn deliver_queued_files(
    shared: &Arc<Shared>,
    item: &crate::QueueItem,
    payload: &crate::QueuePayload,
    turn: &mut crate::node::LaneTurn,
) {
    let (mut specs, recording, markers, open_on_arrival) = match payload {
        crate::QueuePayload::Files { files, .. } | crate::QueuePayload::Folder { files, .. } => {
            (files.clone(), false, Vec::new(), false)
        }
        crate::QueuePayload::HandoffDocument { file, .. } => (vec![file.clone()], false, Vec::new(), true),
        crate::QueuePayload::Recording { file, markers } => {
            (vec![file.clone()], true, markers.clone(), false)
        }
        _ => return,
    };
    let share_on_arrival = payload.share_on_arrival();
    let _sending = shared.open_sources.sending(&item.id);
    if item.started
        && let Ok(times) = shared.store.begun_anew(&item.id)
    {
        shared.note_begun_anew(&item.id, times);
    }

    let peer = item.peer;
    let prelim_entries: Vec<FileEntry> = specs
        .iter()
        .map(|s| FileEntry {
            name: safe_file_name(&s.name),
            size: s.size,
            folder: s.folder.clone(),
            blake3: None,
        })
        .collect();
    let mut file_sizes: Vec<u64> = specs.iter().map(|s| s.size).collect();
    let mut transfer = Transfer {
        id: item.id.clone(),
        device: peer,
        direction: Direction::Outgoing,
        names: items(&prelim_entries),
        files: prelim_entries.len(),
        total: file_sizes.iter().copied().fold(0, u64::saturating_add),
        done: item.bytes_done,
        reading: None,
        state: TransferState::Waiting,
        recording,
        markers,
        open_on_arrival,
        share_on_arrival,
    };

    let (cancel, mut pause_rx) = shared.ensure_transfer_control(&item.id, peer, Direction::Outgoing);
    // Keep the pause receiver alive before waiting on Bluetooth so Pause
    // clicked while waiting is retained and honored once Wi-Fi or a cable
    // returns (#1220).
    let mut pre_wait_paused = false;
    loop {
        if cancel.is_cancelled()
            || shared.is_transfer_cancelled(peer, &item.id)
            || !shared.store.has_queue_item(&item.id)
        {
            if moved_on(shared, item) {
                return;
            }
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
                shared.store.remove_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Cancelled;
            shared.emit(NodeEvent::Transfer(t));
            shared.unregister_transfer(&item.id);
            return;
        }
        let mut pause_closed = false;
        while *pause_rx.borrow_and_update() {
            if !pre_wait_paused {
                pre_wait_paused = true;
                let mut t = transfer.clone();
                t.state = TransferState::Paused;
                shared.emit(NodeEvent::Transfer(t));
            }
            turn.give(shared, &item.id);
            if shared.open_sources.has(&item.id) {
                let _ = copy_open_sources(shared, &item.id, &specs, &cancel, changed(&mut pause_rx)).await;
                if !*pause_rx.borrow() {
                    continue;
                }
            }
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = shared.cancel.cancelled() => {
                    shared.mark_transfer_idle(&item.id);
                    return;
                }
                res = pause_rx.changed() => {
                    if res.is_err() {
                        pause_closed = true;
                        break;
                    }
                }
            }
        }
        if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
            continue;
        }
        if pause_closed {
            shared.unregister_transfer(&item.id);
            return;
        }
        if pre_wait_paused {
            pre_wait_paused = false;
            shared.emit(NodeEvent::Transfer(transfer.clone()));
        }
        if !turn.wait(shared, &cancel, &mut pause_rx).await {
            if shared.cancel.is_cancelled() {
                shared.mark_transfer_idle(&item.id);
                return;
            }
            continue;
        }
        if !shared.carrier(&peer, &item.id).is_some_and(|s| !s.on_bluetooth())
            && let Kept::Lost(failure) = keep_for_later(shared, &item.id, &specs, &cancel, &peer).await
        {
            fail_waiting(shared, transfer, failure);
            return;
        }
        // A Bluetooth link carries no streams: leave the item `Waiting` in the
        // queue (without hashing or marking `Sending`) until Wi-Fi or a cable
        // returns (#1220).
        let pre_wait = wait_for_network_path(
            || shared.carrier(&peer, &item.id).map(|s| (s.on_bluetooth(), s.cancel.clone())),
            BluetoothWaitConfig {
                poll_every: crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY,
                expires_at_ms: item.expires_at,
            },
            Some(&cancel),
            &shared.cancel,
            &shared.queue_notify,
            Some(&mut pause_rx),
            || {
                if shared.is_transfer_cancelled(peer, &item.id) {
                    return Some(BluetoothWait::Cancelled);
                }
                match shared.store.get_queue_item(&item.id) {
                    Ok(None) => Some(BluetoothWait::Cancelled),
                    Ok(Some((q, ..)))
                        if matches!(
                            q.status,
                            crate::QueueStatus::Failed { .. } | crate::QueueStatus::Expired { .. }
                        ) =>
                    {
                        Some(BluetoothWait::Expired)
                    }
                    Ok(Some((q, ..))) if q.files.len() != specs.len() => Some(BluetoothWait::Changed),
                    _ => None,
                }
            },
        )
        .await;
        match pre_wait {
            BluetoothWait::NetworkReady => break,
            BluetoothWait::Paused | BluetoothWait::Cancelled => continue,
            BluetoothWait::Changed => {
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    continue;
                }
                shared.mark_transfer_idle(&item.id);
                return;
            }
            BluetoothWait::Shutdown => {
                shared.mark_transfer_idle(&item.id);
                return;
            }
            BluetoothWait::Disconnected => {
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    continue;
                }
                shared.mark_transfer_idle(&item.id);
                return;
            }
            BluetoothWait::Expired => {
                expire_after_wait(shared, &item.id, item.expires_at).await;
                shared.emit(NodeEvent::QueueChanged);
                let why = match shared.store.get_queue_item(&item.id) {
                    Ok(Some((q, ..))) => match q.status {
                        crate::QueueStatus::Failed { why } | crate::QueueStatus::Expired { why } => why,
                        _ => item.kind.expired(),
                    },
                    _ => item.kind.expired(),
                };
                let mut t = transfer;
                t.state = TransferState::Failed(TransferFailure::Other(why.to_string()));
                shared.emit(NodeEvent::Transfer(t));
                shared.unregister_transfer(&item.id);
                return;
            }
        }
    }

    let open = shared.open_sources.of(&item.id);
    let specs_to_verify = specs.clone();
    let open_to_verify = open.clone();
    let platform_for_verify = shared.platform.clone();
    let verified = tokio::task::spawn_blocking(move || {
        let mut changed = Vec::new();
        for (i, spec) in specs_to_verify.iter().enumerate() {
            if let Some(Some(file)) = open_to_verify.get(i) {
                match file.metadata() {
                    Ok(meta) if meta.len() == spec.size => continue,
                    Ok(_) => return Err(NotSent::FileChanged { name: spec.name.clone() }),
                    Err(_) => return Err(NotSent::FileUnreadable { name: spec.name.clone() }),
                }
            }
            if let Some(now) = spec.if_changed(platform_for_verify.as_ref())? {
                changed.push((i, now));
            }
        }
        Ok(changed)
    })
    .await
    .unwrap_or(Err(NotSent::Failed));
    if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
        let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
            shared.store.remove_queue_item(&item.id)
        })
        .await;
        cleanup_staging_id(shared, &item.id);
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Cancelled;
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }
    // One of its files was cancelled since it was read from the queue, and may be what's
    // missing now: the lane's worker reads it again and sends the others.
    let one_less = || matches!(shared.store.get_queue_item(&item.id), Ok(Some((now, ..))) if now.files.len() != specs.len());
    if verified.is_err() && one_less() {
        shared.unregister_transfer(&item.id);
        return;
    }
    // Part of it may be over there already, under this ID: what changed since needs another.
    let begins_again = item.started;
    // Or all of it, and only the answer got lost. Sent once more, each file would be there twice.
    if begins_again && verified.as_ref().is_ok_and(|changed| !changed.is_empty()) {
        match all_there(shared, &transfer, &specs, &cancel, &mut pause_rx).await {
            AllThere::No => {}
            AllThere::Yes => {
                transfer.done = transfer.total;
                transfer.state = TransferState::Done { saved: Vec::new() };
                let detail = timeline_detail(&transfer, &offered(&specs));
                note_delivered(shared, item, &transfer, detail, targets_of(&specs)).await;
                shared.emit(NodeEvent::Transfer(transfer));
                shared.unregister_transfer(&item.id);
                return;
            }
            // It goes on waiting, and is asked about again: by the lane's worker, or once the
            // device is back. A pause or a cancel meanwhile is seen to then, too.
            AllThere::Unknown => {
                shared.mark_transfer_idle(&item.id);
                return;
            }
            AllThere::Refused(failure) => {
                fail_waiting(shared, transfer, failure);
                return;
            }
        }
    }
    let verified = verified.and_then(|changed| match changed.first() {
        // Copies and files another app opened are kept by the ID too.
        Some((_, file))
            if begins_again
                && (shared.open_sources.has(&item.id) || specs.iter().any(|spec| spec.staged)) =>
        {
            Err(NotSent::FileChanged { name: file.name.clone() })
        }
        _ => Ok(changed),
    });
    let edited = match verified {
        Ok(changed) => changed,
        Err(why) => {
            let _ = shared.store.mark_queue_failed(&item.id, &why);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Failed(failure_of(&why));
            shared.emit(NodeEvent::Transfer(t));
            shared.unregister_transfer(&item.id);
            return;
        }
    };
    // The user asked for these files, so they go as they are now.
    let mut as_now = None;
    if !edited.is_empty() {
        let now = as_now.insert(payload.clone());
        for (i, file) in edited {
            if let (Some(spec), Some(noted)) = (specs.get_mut(i), now.files_mut().get_mut(i)) {
                noted.clone_from(&file);
                *spec = file;
            }
        }
        let noted = shared.store.note_changed_files(&item.id, now, begins_again);
        if begins_again || !matches!(noted, Ok(true)) {
            if matches!(noted, Ok(true)) {
                let old = shared.id_over_there(&item.id);
                shared.note_begun_anew(&item.id, shared.store.begun_anew(&item.id).unwrap_or(1));
                // The other device lets go of the part it has.
                shared.drop_over_there(peer, old);
                shared.emit(NodeEvent::QueueChanged);
            }
            // The lane's worker reads it again.
            shared.unregister_transfer(&item.id);
            return;
        }
        file_sizes = specs.iter().map(|s| s.size).collect();
        transfer.total = file_sizes.iter().copied().fold(0, u64::saturating_add);
    }
    let payload = as_now.as_ref().unwrap_or(payload);

    let toggle = if recording { RECORDINGS_TOGGLE } else { TOGGLE };
    if !shared.toggle_on(&peer, toggle) {
        let _ = shared.store.mark_queue_failed(&item.id, &NotSent::SharingOff);
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Failed(TransferFailure::Denied);
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }

    if !matches!(shared.store.mark_files_sending(&item.id, specs.len()), Ok(true)) {
        if cancel.is_cancelled()
            || shared.is_transfer_cancelled(peer, &item.id)
            || !shared.store.has_queue_item(&item.id)
        {
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
                shared.store.remove_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Cancelled;
            shared.emit(NodeEvent::Transfer(t));
        } else {
            // It can have run out while it was paused.
            shared.tell_queued_send(&item.id);
        }
        shared.unregister_transfer(&item.id);
        return;
    }
    shared.emit(NodeEvent::QueueChanged);
    // Surface the transfer immediately (including after a restart or reconnect)
    // instead of staying silent while hashing a large file.
    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let tl_target = targets_of(&specs);
    // Every digest goes in the offer, so it's all read before the first byte
    // moves: several files at once, and a large one on several threads.
    let shutdown = shared.cancel.clone();
    let to_hash = specs.clone();
    let open_to_hash = open.clone();
    let platform_for_hash = shared.platform.clone();
    let read = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let hash_stop = HashStop { cancel: cancel.clone(), shutdown: shutdown.clone(), read: read.clone() };
    let hashing = Instant::now();
    let reading = tokio::task::spawn_blocking(move || {
        hash_queued_cancellable(&to_hash, &open_to_hash, platform_for_hash.as_ref(), Some(&hash_stop))
    });
    let hashed =
        while_reading(shared, &transfer, &read, reading).await.unwrap_or(Err(NotSent::FilesUnreadable));
    if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
        let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
            shared.store.remove_queue_item(&item.id)
        })
        .await;
        cleanup_staging_id(shared, &item.id);
        shared.notify_transfer_cancelled(peer, item.id.clone());
        shared.emit(NodeEvent::QueueChanged);
        let mut t = transfer;
        t.state = TransferState::Cancelled;
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }
    if shutdown.is_cancelled() {
        let mut t = transfer;
        t.state = TransferState::Failed(TransferFailure::Interrupted);
        shared.emit(NodeEvent::Transfer(t));
        shared.unregister_transfer(&item.id);
        return;
    }
    let digests = match hashed {
        Ok(digests) => {
            tracing::info!(
                files = specs.len(),
                ms = hashing.elapsed().as_millis() as u64,
                "files read before sending"
            );
            // Kept for the next try, after a dropped connection say: reading it all again
            // for each one costs a phone minutes and battery.
            if specs.iter().any(|spec| !spec.has_lasting_digest()) {
                let mut noted = payload.clone();
                if noted.note_digests(&digests)
                    && let Err(e) = shared.store.note_queue_digests(&item.id, &noted)
                {
                    tracing::debug!(error = %e, "can't keep the digests of a queued send");
                }
            }
            digests
        }
        Err(why) => {
            let _ = shared.store.mark_queue_failed(&item.id, &why);
            shared.emit(NodeEvent::QueueChanged);
            let mut t = transfer;
            t.state = TransferState::Failed(TransferFailure::Other(why.to_string()));
            shared.emit(NodeEvent::Transfer(t));
            shared.unregister_transfer(&item.id);
            return;
        }
    };
    let mut opened: Vec<(FileEntry, OutgoingDataSource)> = specs
        .iter()
        .zip(digests)
        .enumerate()
        .map(|(i, (spec, (size, digest)))| {
            let entry = FileEntry {
                name: safe_file_name(&spec.name),
                size,
                folder: spec.folder.clone(),
                blake3: Some(digest),
            };
            let source = match (open.get(i), &spec.uri) {
                (Some(Some(file)), _) => OutgoingDataSource::Open(file.clone()),
                (_, Some(uri)) => OutgoingDataSource::Uri(uri.clone()),
                (_, None) if spec.resolved => OutgoingDataSource::Resolved(spec.path.clone()),
                (_, None) => OutgoingDataSource::Path(spec.path.clone()),
            };
            (entry, source)
        })
        .collect();
    drop(open);
    // The same with the digests that were just worked out, for copies made from here on.
    for (spec, (entry, _)) in specs.iter_mut().zip(&opened) {
        spec.blake3.clone_from(&entry.blake3);
    }

    let entries: Vec<FileEntry> = opened.iter().map(|(e, _)| e.clone()).collect();
    let tl_detail = timeline_detail(&transfer, &entries);

    let mut reporter = Reporter::with_queue(shared.clone(), transfer, &file_sizes);
    let mut attempts = item.attempts;
    let mut furthest = 0;
    const RETRY_BACKOFF_MS: [i64; 5] = [1_000, 2_000, 4_000, 8_000, 15_000];

    let mut store_errors = 0u32;
    let mut bt_waiting = false;
    let state = loop {
        if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
            break TransferState::Cancelled;
        }
        if shutdown.is_cancelled() {
            break TransferState::Failed(TransferFailure::Interrupted);
        }
        let current = match shared.store.get_queue_item(&item.id) {
            Ok(Some((current, _, _, _))) => current,
            // Removed from the queue: the user cancelled it.
            Ok(None) => break TransferState::Cancelled,
            // The database was busy for a moment; that's not a cancel.
            Err(e) if store_errors < 20 => {
                store_errors += 1;
                tracing::debug!(error = %e, "can't read the queue item yet");
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
            Err(e) => {
                break TransferState::Failed(TransferFailure::Other(format!(
                    "can't read the send queue: {e}"
                )));
            }
        };
        store_errors = 0;
        if let crate::QueueStatus::Failed { why } | crate::QueueStatus::Expired { why } = current.status {
            break TransferState::Failed(TransferFailure::Other(why.to_string()));
        }

        while *pause_rx.borrow_and_update() {
            if reporter.transfer.state != TransferState::Paused {
                reporter.pause();
            }
            turn.give(shared, &item.id);
            if shared.open_sources.has(&item.id) {
                if matches!(
                    copy_open_sources(shared, &item.id, &specs, &cancel, changed(&mut pause_rx)).await,
                    Kept::Copied
                ) {
                    read_copies(&mut opened, &specs);
                }
                if !*pause_rx.borrow() {
                    continue;
                }
            }
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = shutdown.cancelled() => break,
                res = pause_rx.changed() => {
                    if res.is_err() {
                        break;
                    }
                }
            }
        }
        if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
            break TransferState::Cancelled;
        }
        if shutdown.is_cancelled() {
            break TransferState::Failed(TransferFailure::Interrupted);
        }
        if !turn.take(shared) {
            // Goes on after the one that's being sent.
            if reporter.transfer.state == TransferState::Paused {
                reporter.take_received();
                reporter.set(TransferState::Waiting);
            }
            if !turn.wait(shared, &cancel, &mut pause_rx).await {
                continue;
            }
        }

        let Some(session) = shared.carrier(&peer, &item.id) else {
            if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                break TransferState::Cancelled;
            }
            return leave_waiting(shared, &item.id, &specs, &cancel, reporter).await;
        };

        if session.on_bluetooth() {
            drop(session);
            if !bt_waiting || current.status != crate::QueueStatus::Waiting || attempts != 0 {
                attempts = 0;
                // Only a stored wait counts; a failed write is tried again
                // next pass, so the row can't stay 'sending'.
                bt_waiting = matches!(shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, None), Ok(true));
                shared.emit(NodeEvent::QueueChanged);
            }
            if reporter.transfer.state != TransferState::Waiting {
                reporter.set(TransferState::Waiting);
            }
            match keep_for_later(shared, &item.id, &specs, &cancel, &peer).await {
                Kept::Copied => read_copies(&mut opened, &specs),
                Kept::Open => {}
                Kept::Lost(failure) => {
                    fail_waiting(shared, reporter.transfer, failure);
                    return;
                }
            }
            match wait_for_network_path(
                || shared.carrier(&peer, &item.id).map(|s| (s.on_bluetooth(), s.cancel.clone())),
                BluetoothWaitConfig {
                    poll_every: crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY,
                    expires_at_ms: current.expires_at,
                },
                Some(&cancel),
                &shutdown,
                &shared.queue_notify,
                Some(&mut pause_rx),
                || {
                    if shared.is_transfer_cancelled(peer, &item.id) {
                        return Some(BluetoothWait::Cancelled);
                    }
                    match shared.store.get_queue_item(&item.id) {
                        Ok(None) => Some(BluetoothWait::Cancelled),
                        Ok(Some((q, ..)))
                            if matches!(
                                q.status,
                                crate::QueueStatus::Failed { .. } | crate::QueueStatus::Expired { .. }
                            ) =>
                        {
                            Some(BluetoothWait::Expired)
                        }
                        _ => None,
                    }
                },
            )
            .await
            {
                BluetoothWait::NetworkReady => {
                    bt_waiting = false;
                    continue;
                }
                BluetoothWait::Paused | BluetoothWait::Changed => continue,
                BluetoothWait::Expired => {
                    expire_after_wait(shared, &item.id, current.expires_at).await;
                    shared.emit(NodeEvent::QueueChanged);
                    if !queue_item_over(shared, &item.id) {
                        // Still not marked (the row is 'sending' or the
                        // database is busy): wait a moment before the next pass.
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    continue;
                }
                BluetoothWait::Cancelled => break TransferState::Cancelled,
                BluetoothWait::Shutdown => break TransferState::Failed(TransferFailure::Interrupted),
                BluetoothWait::Disconnected => {
                    if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                        break TransferState::Cancelled;
                    }
                    if !bt_waiting {
                        // The wait was never stored: put the row back to
                        // 'waiting' so the reconnect picks it up.
                        let _ = shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, None);
                        shared.emit(NodeEvent::QueueChanged);
                    }
                    shared.mark_transfer_idle(&item.id);
                    return;
                }
            }
        }
        bt_waiting = false;

        // Resumed: show it now, not once the receiver answers, so a pause
        // from the receiver before then still reads as a change.
        if reporter.transfer.state == TransferState::Paused {
            reporter.take_received();
            reporter.set(TransferState::Running);
        }

        if current.status != crate::QueueStatus::Sending {
            let _ = shared.store.mark_queue_sending(&item.id);
            shared.emit(NodeEvent::QueueChanged);
        }

        match attempt(&mut reporter, &session, &mut opened, &cancel, &mut pause_rx).await {
            Attempt::Done => break TransferState::Done { saved: Vec::new() },
            Attempt::Cancelled => break TransferState::Cancelled,
            Attempt::Paused => {
                if shared.transfer_paused_by_attempt(&item.id)
                    && reporter.transfer.state != TransferState::Paused
                {
                    reporter.pause();
                }
            }
            Attempt::Fatal(failure) => break TransferState::Failed(failure),
            Attempt::Later => return leave_waiting(shared, &item.id, &specs, &cancel, reporter).await,
            Attempt::Retry => {
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    break TransferState::Cancelled;
                }
                if session.is_alive() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                if cancel.is_cancelled() || shared.is_transfer_cancelled(peer, &item.id) {
                    break TransferState::Cancelled;
                }
                let latest_session = shared.carrier(&peer, &item.id);
                let peer_disconnected = !session.is_alive() || latest_session.is_none();
                if peer_disconnected {
                    return leave_waiting(shared, &item.id, &specs, &cancel, reporter).await;
                } else if latest_session.as_ref().is_some_and(|s| s.on_bluetooth()) {
                    // The link fell back to Bluetooth mid-transfer: don't burn
                    // retry attempts; let the top of the loop wait for Wi-Fi/cable.
                    continue;
                } else {
                    // Only attempts that get nowhere count: on a poor link a big file
                    // can take many, each getting further.
                    if reporter.transfer.done > furthest {
                        furthest = reporter.transfer.done;
                        attempts = 0;
                    }
                    attempts += 1;
                    if attempts >= 5 {
                        break TransferState::Failed(TransferFailure::Other(NotSent::GaveUp.to_string()));
                    }
                    let delay_ms = RETRY_BACKOFF_MS[(attempts as usize - 1).min(RETRY_BACKOFF_MS.len() - 1)];
                    let next_retry = crate::now_unix_ms() + delay_ms;
                    let _ = shared.store.mark_queue_retry_or_wait(
                        &item.id,
                        attempts,
                        next_retry,
                        Some("Connection interrupted; retrying"),
                    );
                    shared.emit(NodeEvent::QueueChanged);
                    reporter.set(TransferState::Waiting);
                    let session_cancel = session.cancel.clone();
                    tokio::select! {
                        _ = cancel.cancelled() => break TransferState::Cancelled,
                        _ = shutdown.cancelled() => break TransferState::Failed(TransferFailure::Interrupted),
                        _ = session_cancel.cancelled() => {}
                        Ok(()) = pause_rx.changed() => {}
                        _ = tokio::time::sleep(Duration::from_millis(delay_ms as u64)) => {}
                    }
                }
            }
        }
    };

    match &state {
        TransferState::Done { .. } => {
            note_delivered(shared, item, &reporter.transfer, tl_detail, tl_target).await;
            reporter.set(state);
        }
        TransferState::Cancelled => {
            if moved_on(shared, item) {
                return;
            }
            if !shared.is_transfer_cancelled(peer, &item.id) {
                shared.record_transfer_cancelled(peer, &item.id, false);
            }
            let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "cancel_file", || {
                shared.store.remove_queue_item(&item.id)
            })
            .await;
            cleanup_staging_id(shared, &item.id);
            shared.notify_transfer_cancelled(peer, item.id.clone());
            shared.emit(NodeEvent::QueueChanged);
            reporter.set(state);
        }
        TransferState::Failed(TransferFailure::Interrupted) => {
            // Keep in SQLite so next Node::start recovers it.
            reporter.set(state);
        }
        TransferState::Failed(failure) => {
            let _ = shared.store.mark_queue_failed(&item.id, &NotSent::from(failure));
            shared.emit(NodeEvent::QueueChanged);
            reporter.set(state);
            // To try again, whenever that is.
            let _ = copy_open_sources(shared, &item.id, &specs, &cancel, std::future::pending()).await;
        }
        _ => {
            reporter.set(state);
        }
    }
    shared.unregister_transfer(&item.id);
}

/// Where the files of a send are on this device, for the timeline.
fn targets_of(specs: &[crate::QueuedFileSpec]) -> String {
    let mut targets: Vec<String> = Vec::new();
    for spec in specs.iter().filter(|spec| !spec.staged) {
        let target = if let Some(ref uri) = spec.uri {
            if spec.folder.is_none() { uri.clone() } else { String::new() }
        } else {
            outgoing_target_path(&spec.path, spec.folder.as_deref())
        };
        if !target.is_empty() && !targets.contains(&target) {
            targets.push(target);
        }
    }
    targets.join("\n")
}

fn timeline_detail(transfer: &Transfer, entries: &[FileEntry]) -> String {
    if transfer.open_on_arrival {
        "Handoff document".into()
    } else {
        transfer_timeline_detail(entries, transfer.recording, &transfer.markers)
    }
}

/// All of `item` is on the other device: into the timeline and out of the queue.
async fn note_delivered(
    shared: &Arc<Shared>,
    item: &crate::QueueItem,
    transfer: &Transfer,
    detail: String,
    target: String,
) {
    let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
        kind: if transfer.recording { crate::TimelineKind::Recording } else { crate::TimelineKind::File },
        device_id: item.peer,
        device_name: shared.peer_name(&item.peer),
        incoming: false,
        // Where the chat showed it while it waited, so it stays in its place.
        timestamp: (item.created_at / 1000).min(crate::now_unix()),
        title: transfer_timeline_title(&transfer.names),
        detail,
        target,
        size_bytes: transfer.total,
        duration_secs: 0,
        ref_id: Some(item.id.clone()),
    });
    let _ = crate::node::persist_queue_state(&shared.cancel, &item.id, "complete_file", || {
        shared.store.complete_queue_item(&item.id)
    })
    .await;
    cleanup_staging_id(shared, &item.id);
    shared.emit(NodeEvent::QueueChanged);
}

/// The files of a send as they were offered.
fn offered(specs: &[crate::QueuedFileSpec]) -> Vec<FileEntry> {
    let entry = |spec: &crate::QueuedFileSpec| FileEntry {
        name: safe_file_name(&spec.name),
        size: spec.size,
        folder: spec.folder.clone(),
        blake3: spec.blake3.clone(),
    };
    specs.iter().map(entry).collect()
}

/// What the other device says of a send that had begun ([`all_there`]).
enum AllThere {
    /// All of it is saved there.
    Yes,
    /// Some of it is missing there.
    No,
    /// It didn't say: the connection dropped, or a pause or a cancel came in between.
    Unknown,
    /// It doesn't take the send at all.
    Refused(TransferFailure),
}

/// Whether the other device has all of a send that had begun, with its files as they were then
/// (`specs`). It's offered them once more: one that saved them says at once that nothing is
/// missing. Only its own word counts as [`AllThere::No`], as the files are sent anew after that.
async fn all_there(
    shared: &Arc<Shared>,
    transfer: &Transfer,
    specs: &[crate::QueuedFileSpec],
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> AllThere {
    // Of empty files nothing is ever missing.
    if transfer.total == 0 {
        return AllThere::No;
    }
    let Some(session) = shared.carrier(&transfer.device, &transfer.id).filter(|s| !s.on_bluetooth()) else {
        return AllThere::Unknown;
    };
    let header = StreamHeader { svc: files::SERVICE.into(), op: files::OP_SEND.into(), v: files::VERSION };
    let offer = FilesOffer {
        id: shared.id_over_there(&transfer.id),
        files: offered(specs),
        recording: transfer.recording,
        markers: transfer.markers.clone(),
        open_on_arrival: transfer.open_on_arrival,
        share_on_arrival: transfer.share_on_arrival,
    };
    let (Ok(header), Ok(offer)) =
        (Envelope::new(types::STREAM, &header), Envelope::new(files::OFFER, &offer))
    else {
        return AllThere::Refused(TransferFailure::Other("can't encode the offer".into()));
    };
    let Ok((mut send, mut recv)) = session.open_bi().await else { return AllThere::Unknown };
    if write_frame(&mut send, &header.to_cbor()).await.is_err()
        || write_frame(&mut send, &offer.to_cbor()).await.is_err()
    {
        return AllThere::Unknown;
    }
    let have = match read_reply(&mut recv, &session, cancel, pause_rx).await {
        Reply::Envelope(env) if env.t == files::ACCEPT => match env.body::<FilesAccept>() {
            Ok(accept) if accept.have.len() == specs.len() => accept.have,
            _ => return AllThere::Refused(TransferFailure::Other("bad answer to the offer".into())),
        },
        reply => return no_answer(shared, transfer, reply, &mut send, &mut recv, cancel),
    };
    if !have.iter().eq(specs.iter().map(|spec| &spec.size)) {
        // Not as cancelled: it's told to let go of that part once the send has its new ID
        // ([`Shared::drop_over_there`]). Before, it would take this one for cancelled if it's
        // asked once more.
        let _ = send.reset(VarInt::from_u32(0));
        return AllThere::No;
    }
    if send.finish().is_err() {
        return AllThere::Unknown;
    }
    match read_reply(&mut recv, &session, cancel, pause_rx).await {
        Reply::Envelope(env) if env.t == files::DONE => AllThere::Yes,
        reply => no_answer(shared, transfer, reply, &mut send, &mut recv, cancel),
    }
}

/// What a `reply` to [`all_there`]'s question means that isn't the answer.
fn no_answer(
    shared: &Shared,
    transfer: &Transfer,
    reply: Reply,
    send: &mut SendStream,
    recv: &mut RecvStream,
    cancel: &CancellationToken,
) -> AllThere {
    match reply {
        // An iPhone that's only on a visit: there's no time for it now.
        Reply::Envelope(env) if is_for_later(&env) => AllThere::Unknown,
        Reply::Envelope(env) => match refusal(&env) {
            // One that has it all saved needs no room for it, and says so first.
            TransferFailure::NoSpace => AllThere::No,
            failure => AllThere::Refused(failure),
        },
        // Here or over there: the send ends as cancelled when it's looked at next.
        Reply::Cancelled => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            cancel.cancel();
            AllThere::Unknown
        }
        Reply::Paused => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            let _ = shared.transfer_paused_by_attempt(&transfer.id);
            AllThere::Unknown
        }
        Reply::Failed => AllThere::Unknown,
    }
}

/// Copies the files of transfer `id` that are read from what another app opened,
/// now that they have to wait, so they can be sent later. Stops when `until` says they
/// needn't wait after all. What isn't copied, for lack of space say, stays open and can
/// still be sent for as long as the app runs.
async fn copy_open_sources(
    shared: &Arc<Shared>,
    id: &str,
    specs: &[crate::QueuedFileSpec],
    cancel: &CancellationToken,
    until: impl Future<Output = ()>,
) -> Kept {
    let Some(one_at_a_time) = shared.open_sources.copying(id) else { return Kept::Open };
    let _copying = one_at_a_time.lock().await;
    let open = shared.open_sources.of(id);
    if open.iter().all(Option::is_none) {
        return Kept::Open;
    }
    let copying = Instant::now();
    let stop = CancellationToken::new();
    let _stop_when_dropped = stop.clone().drop_guard();
    let (to_copy, stop_copy) = (specs.to_vec(), stop.clone());
    let mut copy = tokio::task::spawn_blocking(move || copy_open(&open, &to_copy, &stop_copy));
    let copied = tokio::select! {
        copied = &mut copy => copied,
        () = async {
            tokio::select! {
                () = cancel.cancelled() => {}
                () = shared.cancel.cancelled() => {}
                () = until => {}
            }
        } => {
            stop.cancel();
            copy.await
        }
    };
    // Cancelled meanwhile: nobody else removes the copy.
    if !shared.open_sources.has(id) {
        cleanup_staging_id(shared, id);
        return Kept::Open;
    }
    match copied {
        Ok(Ok(())) => {
            shared.open_sources.close(id);
            tracing::info!(
                files = specs.len(),
                ms = copying.elapsed().as_millis() as u64,
                "shared files copied, to send them later"
            );
            Kept::Copied
        }
        Ok(Err(_)) if stop.is_cancelled() => Kept::Open,
        Ok(Err(e)) => {
            tracing::warn!(kind = %e.kind(), "can't copy a shared file that has to wait; it stays open");
            Kept::Lost(if is_full(&e) { TransferFailure::NoSpaceToWait } else { TransferFailure::ShareAgain })
        }
        Err(_) => Kept::Open,
    }
}

/// What became of files read from what another app opened, once they had to wait.
enum Kept {
    /// There's a copy now, to send at any time.
    Copied,
    /// As they were: nothing to copy, or no need to wait any more.
    Open,
    /// They can't be copied.
    Lost(TransferFailure),
}

/// How long files that can't be copied wait for a connection that dropped.
const WAIT_WITHOUT_COPY: Duration = Duration::from_secs(60);

/// [`copy_open_sources`] for a connection that dropped. Without a copy the files can only
/// be sent while this app runs, so that's given up when `peer` isn't back soon.
async fn keep_for_later(
    shared: &Arc<Shared>,
    id: &str,
    specs: &[crate::QueuedFileSpec],
    cancel: &CancellationToken,
    peer: &DeviceId,
) -> Kept {
    let kept = copy_open_sources(shared, id, specs, cancel, network_back(shared, peer)).await;
    if !matches!(kept, Kept::Lost(_)) {
        return kept;
    }
    tokio::select! {
        () = cancel.cancelled() => Kept::Open,
        () = shared.cancel.cancelled() => Kept::Open,
        () = network_back(shared, peer) => Kept::Open,
        // Cancelled or cleared meanwhile: there's nothing left to fail.
        () = tokio::time::sleep(WAIT_WITHOUT_COPY) => {
            if shared.open_sources.has(id) { kept } else { Kept::Open }
        }
    }
}

/// Puts the queued transfer back to waiting until its device is there again.
async fn leave_waiting(
    shared: &Arc<Shared>,
    id: &str,
    specs: &[crate::QueuedFileSpec],
    cancel: &CancellationToken,
    mut reporter: Reporter,
) {
    let peer = reporter.transfer.device;
    let _ = shared.store.mark_queue_retry_or_wait(id, 0, 0, None);
    let _ = shared.store.clear_send_queue_retry_delays(&peer);
    shared.emit(NodeEvent::QueueChanged);
    if reporter.transfer.state != TransferState::Waiting {
        reporter.set(TransferState::Waiting);
    }
    shared.mark_transfer_idle(id);
    if let Kept::Lost(failure) = keep_for_later(shared, id, specs, cancel, &peer).await {
        fail_waiting(shared, reporter.transfer, failure);
    }
}

/// How soon the queue takes an item that nothing goes before.
const TAKEN_WITHIN: Duration = Duration::from_secs(2);

/// Sees to it that `transfer`, which reads what another app opened, gets a copy of that
/// whenever it isn't the one being sent: another went into the queue just before it, the
/// connection dropped before its turn, or it's tried again later. The one being sent
/// does that itself ([`deliver_queued_files`]). Ends when nothing is open any more.
pub(crate) async fn copy_unless_sent(
    shared: &Arc<Shared>,
    transfer: &Transfer,
    specs: &[crate::QueuedFileSpec],
    cancel: &CancellationToken,
    mut sending: tokio::sync::watch::Receiver<bool>,
) {
    let (id, peer) = (transfer.id.as_str(), &transfer.device);
    let mut other = sending.clone();
    while sending.wait_for(|sending| !sending).await.is_ok() {
        // Once copied, it's closed with "not sending" as its last word, and that goes on
        // being the answer above.
        if cancel.is_cancelled() || !shared.open_sources.has(id) {
            return;
        }
        let changed = shared.queue_notify.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        let waits = shared.store.get_queue_item(id).is_ok_and(|row| {
            row.is_some_and(|(item, ..)| {
                matches!(item.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending)
            })
        });
        if !waits {
            // Failed, until it's tried again.
            tokio::select! {
                () = changed => {}
                sent = sending.changed() => if sent.is_err() { return },
            }
            continue;
        }
        let its_turn = shared.has_network_session(peer)
            && !shared.store.has_active_files_for_peer(peer, Some(id)).unwrap_or(true);
        if its_turn && tokio::time::timeout(TAKEN_WITHIN, sending.wait_for(|sending| *sending)).await.is_ok()
        {
            continue;
        }
        let taken = async {
            if other.wait_for(|sending| *sending).await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let Kept::Lost(failure) = copy_open_sources(shared, id, specs, cancel, taken).await else {
            continue;
        };
        // No copy: it can still go while this app runs, if there's a connection.
        // Meanwhile it isn't copied again every minute, only once the connection is gone: there
        // may be room by then, and the copy is what it needs.
        match wait_without_copy_with(
            || shared.has_network_session(peer),
            || shared.open_sources.has(id),
            cancel,
            &shared.cancel,
            &shared.queue_notify,
            &mut sending,
            crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY,
            WAIT_WITHOUT_COPY,
        )
        .await
        {
            WaitWithoutCopy::Stop => return,
            WaitWithoutCopy::Sent | WaitWithoutCopy::LinkDropped => {}
            WaitWithoutCopy::Fail => fail_waiting(shared, transfer.clone(), failure),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WaitWithoutCopy {
    /// No longer waiting (cancelled, shutting down, or open handles closed).
    Stop,
    /// The transfer started sending directly from its open handles.
    Sent,
    /// The connection it was waiting for went: worth another try at the copy.
    LinkDropped,
    /// Disconnected for `WAIT_WITHOUT_COPY` without a local copy: fail the item.
    Fail,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn wait_without_copy_with(
    mut has_network: impl FnMut() -> bool,
    mut has_open: impl FnMut() -> bool,
    cancel: &CancellationToken,
    shutdown: &CancellationToken,
    notify: &tokio::sync::Notify,
    sending: &mut tokio::sync::watch::Receiver<bool>,
    poll_every: Duration,
    wait_for: Duration,
) -> WaitWithoutCopy {
    loop {
        if cancel.is_cancelled() || shutdown.is_cancelled() || !has_open() {
            return WaitWithoutCopy::Stop;
        }
        if has_network() {
            let session_changed = notify.notified();
            tokio::pin!(session_changed);
            session_changed.as_mut().enable();
            if !has_network() {
                return WaitWithoutCopy::LinkDropped;
            }
            tokio::select! {
                biased;
                () = cancel.cancelled() => return WaitWithoutCopy::Stop,
                () = shutdown.cancelled() => return WaitWithoutCopy::Stop,
                sent = sending.wait_for(|sending| *sending) => {
                    return if sent.is_err() { WaitWithoutCopy::Stop } else { WaitWithoutCopy::Sent };
                }
                () = &mut session_changed => {}
                // A session moving to Bluetooth does not always notify `queue_notify`.
                () = tokio::time::sleep(poll_every) => {}
            }
            if !has_network() {
                return WaitWithoutCopy::LinkDropped;
            }
        } else {
            let deadline = tokio::time::sleep(wait_for);
            tokio::pin!(deadline);
            loop {
                if cancel.is_cancelled() || shutdown.is_cancelled() || !has_open() {
                    return WaitWithoutCopy::Stop;
                }
                let session_changed = notify.notified();
                tokio::pin!(session_changed);
                session_changed.as_mut().enable();
                if has_network() {
                    break;
                }
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return WaitWithoutCopy::Stop,
                    () = shutdown.cancelled() => return WaitWithoutCopy::Stop,
                    sent = sending.wait_for(|sending| *sending) => {
                        return if sent.is_err() { WaitWithoutCopy::Stop } else { WaitWithoutCopy::Sent };
                    }
                    () = &mut deadline => {
                        if cancel.is_cancelled() || shutdown.is_cancelled() || !has_open() {
                            return WaitWithoutCopy::Stop;
                        }
                        if !has_network() {
                            return WaitWithoutCopy::Fail;
                        }
                        break;
                    }
                    () = &mut session_changed => {}
                    () = tokio::time::sleep(poll_every) => {}
                }
            }
        }
    }
}

/// Ends a transfer that waits. Its files stay open, for "Try again".
fn fail_waiting(shared: &Shared, mut transfer: Transfer, failure: TransferFailure) {
    let _ = shared.store.mark_queue_failed(&transfer.id, &NotSent::from(&failure));
    shared.emit(NodeEvent::QueueChanged);
    let id = transfer.id.clone();
    transfer.state = TransferState::Failed(failure);
    shared.emit(NodeEvent::Transfer(transfer));
    shared.unregister_transfer(&id);
}

/// Fails the queued files that were to be sent from what another app opened, when that
/// went with this app's last run and no copy was made: they'd wait for nothing.
pub(crate) fn fail_lost_sends(shared: &Shared) -> Result<()> {
    for item in shared.store.list_send_queue(None)? {
        if !matches!(item.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending)
            || shared.open_sources.has(&item.id)
        {
            continue;
        }
        let Some((_, payload, ..)) = shared.store.get_queue_item(&item.id)? else { continue };
        let specs = payload.files_vec();
        if !specs.iter().any(|spec| spec.staged && !spec.path.exists()) {
            continue;
        }
        let entries: Vec<FileEntry> = specs
            .iter()
            .map(|spec| FileEntry {
                name: safe_file_name(&spec.name),
                size: spec.size,
                folder: spec.folder.clone(),
                blake3: None,
            })
            .collect();
        tracing::info!(files = entries.len(), "shared files are gone with the app's last run");
        // What was copied when it ended is no use without the rest.
        cleanup_staging_id(shared, &item.id);
        let transfer = Transfer {
            id: item.id,
            device: item.peer,
            direction: Direction::Outgoing,
            names: items(&entries),
            files: entries.len(),
            total: total_size(&entries),
            done: 0,
            reading: None,
            state: TransferState::Waiting,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        fail_waiting(shared, transfer, TransferFailure::ShareAgain);
    }
    Ok(())
}

/// Reads the copies [`copy_open_sources`] made from here on.
fn read_copies(files: &mut [(FileEntry, OutgoingDataSource)], specs: &[crate::QueuedFileSpec]) {
    for ((_, source), spec) in files.iter_mut().zip(specs) {
        if matches!(source, OutgoingDataSource::Open(_)) {
            *source = OutgoingDataSource::Path(spec.path.clone());
        }
    }
}

/// Resolves once a pause was asked for or taken back.
async fn changed(pause_rx: &mut tokio::sync::watch::Receiver<bool>) {
    if pause_rx.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Resolves once `peer` is there on a link that carries files.
async fn network_back(shared: &Arc<Shared>, peer: &DeviceId) {
    loop {
        let sessions = shared.queue_notify.notified();
        tokio::pin!(sessions);
        sessions.as_mut().enable();
        if shared.has_network_session(peer) {
            return;
        }
        // A session that moves off Bluetooth doesn't say so.
        tokio::select! {
            () = &mut sessions => {}
            () = tokio::time::sleep(crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY) => {}
        }
    }
}

enum OutgoingDataSource {
    Path(PathBuf),
    /// [`FileSource::Resolved`]
    Resolved(PathBuf),
    File(tokio::fs::File),
    /// One another app opened for this one ([`OpenSources`]).
    Open(Arc<std::fs::File>),
    Uri(String),
}

impl OutgoingDataSource {
    /// What it reads on a blocking thread, by itself.
    async fn reader(&self, shared: &Shared) -> std::io::Result<ReadSource> {
        Ok(match self {
            OutgoingDataSource::Path(path) => ReadSource::Path(path.clone()),
            OutgoingDataSource::Resolved(path) => ReadSource::Resolved(path.clone()),
            OutgoingDataSource::File(file) => ReadSource::File(file.try_clone().await?.into_std().await),
            OutgoingDataSource::Open(file) => ReadSource::File(file.try_clone()?),
            OutgoingDataSource::Uri(uri) => ReadSource::Uri(uri.clone(), shared.platform.clone()),
        })
    }

    async fn size(&self, shared: &Shared) -> std::io::Result<u64> {
        let reader = self.reader(shared).await?;
        tokio::task::spawn_blocking(move || Ok(reader.open()?.metadata()?.len()))
            .await
            .map_err(std::io::Error::other)?
    }

    async fn hash(&self, shared: &Shared, stop: HashStop) -> std::io::Result<(u64, String)> {
        let reader = self.reader(shared).await?;
        tokio::task::spawn_blocking(move || {
            let file = reader.open()?;
            let path = match &reader {
                ReadSource::Path(path) => Some(path.as_path()),
                // Not opened a second time by its path.
                ReadSource::Resolved(_) | ReadSource::File(_) | ReadSource::Uri(..) => None,
            };
            hash_file_with_stop(&file, path, hash_threads(), Some(&stop))
        })
        .await
        .map_err(std::io::Error::other)?
    }
}

pub(super) enum ReadSource {
    Path(PathBuf),
    /// [`FileSource::Resolved`]
    Resolved(PathBuf),
    File(std::fs::File),
    Uri(String, Arc<dyn crate::Platform>),
}

impl ReadSource {
    fn open(&self) -> std::io::Result<std::fs::File> {
        match self {
            ReadSource::Path(path) => std::fs::File::open(path),
            ReadSource::Resolved(path) => open_resolved(path),
            ReadSource::File(file) => file.try_clone(),
            ReadSource::Uri(uri, platform) => {
                platform.open_uri(uri).map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))
            }
        }
    }
}

enum Attempt {
    Done,
    Cancelled,
    Paused,
    Fatal(TransferFailure),
    /// The connection failed; try again once it's back.
    Retry,
    /// Too much for an iPhone that only came by ([`crate::node::LATER`]): it waits for its app.
    Later,
}

async fn send_until_done(
    reporter: &mut Reporter,
    mut files: Vec<(FileEntry, OutgoingDataSource)>,
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> TransferState {
    let peer = reporter.transfer.device;
    let shutdown = reporter.shared.cancel.clone();
    let mut give_up_at = Instant::now() + RETRY_FOR;
    loop {
        if cancel.is_cancelled() {
            return TransferState::Cancelled;
        }
        if shutdown.is_cancelled() {
            return TransferState::Failed(TransferFailure::Interrupted);
        }
        while *pause_rx.borrow_and_update() {
            if reporter.transfer.state != TransferState::Paused {
                reporter.pause();
            }
            tokio::select! {
                _ = cancel.cancelled() => return TransferState::Cancelled,
                _ = shutdown.cancelled() => return TransferState::Failed(TransferFailure::Interrupted),
                res = pause_rx.changed() => {
                    if res.is_err() {
                        return TransferState::Cancelled;
                    }
                }
            }
            give_up_at = Instant::now() + RETRY_FOR;
        }
        // Resumed: as in the queue's loop above.
        if reporter.transfer.state == TransferState::Paused {
            reporter.take_received();
            reporter.set(TransferState::Running);
        }
        // Woken when a session starts or ends instead of looking every second;
        // registered before the look, so a session that comes up in between
        // still wakes it.
        let sessions = reporter.shared.queue_notify.clone();
        let session_changed = sessions.notified();
        tokio::pin!(session_changed);
        session_changed.as_mut().enable();
        // A Bluetooth link carries no streams: files wait for a network path
        // as they do for a device that's offline (#1220). Moving off Bluetooth
        // starts no new session, so that's looked at again now and then.
        let session = reporter.shared.carrier(&peer, &reporter.transfer.id);
        let on_bluetooth = session.as_ref().is_some_and(|s| s.on_bluetooth());
        let Some(session) = session.filter(|_| !on_bluetooth) else {
            if Instant::now() >= give_up_at {
                return TransferState::Failed(TransferFailure::Unreachable);
            }
            if reporter.transfer.state != TransferState::Waiting {
                reporter.set(TransferState::Waiting);
            }
            tokio::select! {
                _ = cancel.cancelled() => return TransferState::Cancelled,
                _ = shutdown.cancelled() => return TransferState::Failed(TransferFailure::Interrupted),
                Ok(()) = pause_rx.changed() => continue,
                () = &mut session_changed => continue,
                () = tokio::time::sleep(crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY), if on_bluetooth => continue,
                () = tokio::time::sleep_until(give_up_at.into()) => continue,
            }
        };
        let sent_before = reporter.transfer.done;
        match attempt(reporter, &session, &mut files, cancel, pause_rx).await {
            Attempt::Done => return TransferState::Done { saved: Vec::new() },
            Attempt::Cancelled => return TransferState::Cancelled,
            Attempt::Paused => {
                give_up_at = Instant::now() + RETRY_FOR;
                if reporter.shared.transfer_paused_by_attempt(&reporter.transfer.id)
                    && reporter.transfer.state != TransferState::Paused
                {
                    reporter.pause();
                }
            }
            Attempt::Fatal(failure) => return TransferState::Failed(failure),
            Attempt::Retry | Attempt::Later => {
                // Got further: give the device a fresh window to come back. A
                // device that keeps reconnecting without taking any bytes
                // doesn't keep the transfer going forever.
                if reporter.transfer.done > sent_before {
                    give_up_at = Instant::now() + RETRY_FOR;
                } else if Instant::now() >= give_up_at {
                    return TransferState::Failed(TransferFailure::Unreachable);
                }
                tracing::debug!(id = %reporter.transfer.id, "transfer interrupted; will resume");
                reporter.set(TransferState::Waiting);
                tokio::select! {
                    _ = cancel.cancelled() => return TransferState::Cancelled,
                    _ = shutdown.cancelled() => return TransferState::Failed(TransferFailure::Interrupted),
                    Ok(()) = pause_rx.changed() => {}
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
            }
        }
    }
}

pub(super) async fn wait_paused(rx: &mut tokio::sync::watch::Receiver<bool>) {
    while !*rx.borrow_and_update() {
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

async fn attempt(
    reporter: &mut Reporter,
    session: &Session,
    files: &mut [(FileEntry, OutgoingDataSource)],
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> Attempt {
    let Ok((mut send, mut recv)) = session.open_bi().await else { return Attempt::Retry };
    let header = StreamHeader { svc: files::SERVICE.into(), op: files::OP_SEND.into(), v: files::VERSION };
    let offer = FilesOffer {
        id: reporter.shared.id_over_there(&reporter.transfer.id),
        files: files.iter().map(|(entry, _)| entry.clone()).collect(),
        recording: reporter.transfer.recording,
        markers: reporter.transfer.markers.clone(),
        open_on_arrival: reporter.transfer.open_on_arrival,
        share_on_arrival: reporter.transfer.share_on_arrival,
    };
    let (Ok(header), Ok(offer)) =
        (Envelope::new(types::STREAM, &header), Envelope::new(files::OFFER, &offer))
    else {
        return Attempt::Fatal(TransferFailure::Other("can't encode the offer".into()));
    };
    if let Err(e) = write_frame(&mut send, &header.to_cbor()).await {
        return write_stopped_code(&e).map_or(Attempt::Retry, stopped);
    }
    if let Err(e) = write_frame(&mut send, &offer.to_cbor()).await {
        return write_stopped_code(&e).map_or(Attempt::Retry, stopped);
    }
    let have = match read_reply(&mut recv, session, cancel, pause_rx).await {
        Reply::Envelope(env) if env.t == files::ACCEPT => match env.body::<FilesAccept>() {
            Ok(accept) if accept.have.len() == files.len() => accept.have,
            _ => return Attempt::Fatal(TransferFailure::Other("bad answer to the offer".into())),
        },
        Reply::Envelope(env) if is_for_later(&env) => return Attempt::Later,
        Reply::Envelope(env) => return Attempt::Fatal(refusal(&env)),
        Reply::Cancelled => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            return Attempt::Cancelled;
        }
        Reply::Paused => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            return Attempt::Paused;
        }
        Reply::Failed => return Attempt::Retry,
    };

    let mut done: u64 = files.iter().zip(&have).map(|((entry, _), have)| (*have).min(entry.size)).sum();
    // What the receiver said at an earlier pause is older than this.
    reporter.take_received();
    reporter.transfer.done = done;
    if reporter.update_queue && done > 0 {
        let files_done = reporter.files_completed(done);
        let _ = reporter.shared.store.update_queue_progress(&reporter.transfer.id, done, files_done);
        reporter.shared.emit(NodeEvent::QueueChanged);
    }
    reporter.set(TransferState::Running);
    let speed = super::speed::Speed::start(session, done);
    // What's left of each file, read on a thread of its own that keeps a
    // few blocks ready; it stops when this attempt ends and drops them.
    let mut plan = Vec::with_capacity(files.len());
    for ((entry, source), have) in files.iter().zip(&have) {
        let start = (*have).min(entry.size);
        let Ok(read_source) = source.reader(&reporter.shared).await else {
            return Attempt::Fatal(TransferFailure::Other("can't read a file".into()));
        };
        plan.push((read_source, start, entry.size - start));
    }
    let (blocks, mut ready) = tokio::sync::mpsc::channel(READ_AHEAD);
    tokio::task::spawn_blocking(move || read_ahead(plan, &blocks));
    loop {
        if *pause_rx.borrow_and_update() {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            return Attempt::Paused;
        }
        let block = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = send.reset(VarInt::from_u32(files::CANCELLED));
                return Attempt::Cancelled;
            }
            _ = wait_paused(pause_rx) => {
                let _ = send.reset(VarInt::from_u32(files::PAUSED));
                let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                return Attempt::Paused;
            }
            block = ready.recv() => block,
        };
        let block = match block {
            None => break,
            Some(Ok(block)) => block,
            Some(Err(failure)) => return Attempt::Fatal(failure),
        };
        let n = block.len() as u64;
        let written = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = send.reset(VarInt::from_u32(files::CANCELLED));
                return Attempt::Cancelled;
            }
            _ = wait_paused(pause_rx) => {
                let _ = send.reset(VarInt::from_u32(files::PAUSED));
                let _ = recv.stop(VarInt::from_u32(files::PAUSED));
                return Attempt::Paused;
            }
            written = send.write_chunk(block) => written,
        };
        if let Err(e) = written {
            return match e {
                WriteError::Stopped(code) => stopped(code),
                _ => Attempt::Retry,
            };
        }
        done += n;
        reporter.progress(done);
    }
    if *pause_rx.borrow_and_update() {
        let _ = send.reset(VarInt::from_u32(files::PAUSED));
        let _ = recv.stop(VarInt::from_u32(files::PAUSED));
        return Attempt::Paused;
    }
    if send.finish().is_err() {
        return Attempt::Retry;
    }
    // Written isn't sent: QUIC holds megabytes, which take minutes on a slow link.
    // The receiver's answer can only be due once it has them. A connection
    // that dies ends this wait, as does the receiver stopping the stream.
    let stopped_res = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = send.reset(VarInt::from_u32(files::CANCELLED));
            return Attempt::Cancelled;
        }
        _ = wait_paused(pause_rx) => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            return Attempt::Paused;
        }
        res = send.stopped() => res,
    };
    if let Ok(Some(code)) = stopped_res {
        let outcome = stopped(code);
        if !matches!(outcome, Attempt::Retry) {
            return outcome;
        }
    }
    match read_reply(&mut recv, session, cancel, pause_rx).await {
        Reply::Envelope(env) if env.t == files::DONE => {
            speed.log(session, true, done);
            Attempt::Done
        }
        Reply::Envelope(env) => Attempt::Fatal(refusal(&env)),
        Reply::Cancelled => Attempt::Cancelled,
        Reply::Paused => {
            let _ = send.reset(VarInt::from_u32(files::PAUSED));
            let _ = recv.stop(VarInt::from_u32(files::PAUSED));
            Attempt::Paused
        }
        Reply::Failed => Attempt::Retry,
    }
}

/// What a stream reset with `code` by the receiver means.
fn stopped(code: VarInt) -> Attempt {
    match u32::try_from(code.into_inner()).unwrap_or(u32::MAX) {
        files::CANCELLED => Attempt::Cancelled,
        files::PAUSED => Attempt::Paused,
        c if c == ErrorCode::Busy.close_code() => Attempt::Fatal(TransferFailure::NoSpace),
        c if c == ErrorCode::Denied.close_code() => Attempt::Fatal(TransferFailure::Denied),
        _ => Attempt::Retry,
    }
}

fn write_stopped_code(e: &nectarlink_protocol::ProtocolError) -> Option<VarInt> {
    let nectarlink_protocol::ProtocolError::Io(io_err) = e else { return None };
    match io_err.get_ref().and_then(|inner| inner.downcast_ref::<WriteError>()) {
        Some(WriteError::Stopped(code)) => Some(*code),
        _ => None,
    }
}

fn is_for_later(env: &Envelope) -> bool {
    matches!(env.body::<ErrorBody>(), Ok(ErrorBody { code: ErrorCode::Other(code), .. }) if code == crate::node::LATER)
}

fn refusal(env: &Envelope) -> TransferFailure {
    match env.body::<ErrorBody>() {
        Ok(ErrorBody { code: ErrorCode::Denied, .. }) => TransferFailure::Denied,
        Ok(ErrorBody { code: ErrorCode::Busy, .. }) => TransferFailure::NoSpace,
        Ok(ErrorBody { code: ErrorCode::BadMessage, msg: Some(m) })
            if m.to_ascii_lowercase().contains("integrity") =>
        {
            TransferFailure::Integrity
        }
        Ok(ErrorBody { code, .. }) => TransferFailure::Other(format!("refused: {code}")),
        Err(_) => TransferFailure::Other(format!("unexpected {}", env.t)),
    }
}

enum Reply {
    Envelope(Envelope),
    Cancelled,
    Paused,
    Failed,
}

/// The receiver's next message, for as long as it's there ([`ANSWER_TIMEOUT`] at most).
/// `None` when it's gone; one that came in just before that still counts.
async fn answer_frame(
    recv: &mut RecvStream,
    session: &Session,
) -> Option<std::result::Result<Option<Vec<u8>>, nectarlink_protocol::ProtocolError>> {
    tokio::select! {
        biased;
        frame = tokio::time::timeout(ANSWER_TIMEOUT, read_frame(recv)) => frame.ok(),
        _ = session.cancel.cancelled() => None,
    }
}

async fn read_reply(
    recv: &mut RecvStream,
    session: &Session,
    cancel: &CancellationToken,
    pause_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> Reply {
    if *pause_rx.borrow_and_update() {
        return Reply::Paused;
    }
    let frame = tokio::select! {
        _ = cancel.cancelled() => return Reply::Cancelled,
        _ = wait_paused(pause_rx) => return Reply::Paused,
        frame = answer_frame(recv, session) => frame,
    };
    match frame {
        Some(Ok(Some(bytes))) => Envelope::from_cbor(&bytes).map_or(Reply::Failed, Reply::Envelope),
        Some(Err(nectarlink_protocol::ProtocolError::Io(e))) if is_cancel(&e) => Reply::Cancelled,
        Some(Err(nectarlink_protocol::ProtocolError::Io(e))) if is_pause(&e) => Reply::Paused,
        _ => Reply::Failed,
    }
}

/// Whether an I/O error from a stream is the other side cancelling.
fn is_cancel(e: &std::io::Error) -> bool {
    e.get_ref().and_then(|inner| inner.downcast_ref::<ReadError>()).is_some_and(
        |r| matches!(r, ReadError::Reset(code) if code.into_inner() == u64::from(files::CANCELLED)),
    )
}

/// Whether an I/O error from a stream is the other side pausing.
fn is_pause(e: &std::io::Error) -> bool {
    e.get_ref()
        .and_then(|inner| inner.downcast_ref::<ReadError>())
        .is_some_and(|r| matches!(r, ReadError::Reset(code) if code.into_inner() == u64::from(files::PAUSED)))
}

/// Handles `files.resume`, `files.paused` and `files.cancel` control messages.
pub(crate) async fn handle_control(shared: &Arc<Shared>, peer: DeviceId, env: &Envelope) -> Result<bool> {
    match env.t.as_str() {
        types::FILES_RESUME => {
            let ctrl: FilesControl = env.body()?;
            if !ctrl.is_valid() {
                return Err(Error::Protocol("invalid files.resume".into()));
            }
            if let Some(id) = shared.id_here(&ctrl.id) {
                shared.resume_transfer_from_peer(id, peer);
            }
            Ok(true)
        }
        types::FILES_PAUSED => {
            let paused: FilesPaused = env.body()?;
            if !paused.is_valid() {
                return Err(Error::Protocol("invalid files.paused".into()));
            }
            if let Some(id) = shared.id_here(&paused.id) {
                shared.received_when_paused(id, peer, paused.have);
            }
            Ok(true)
        }
        types::FILES_CANCEL => {
            let ctrl: FilesControl = env.body()?;
            if !ctrl.is_valid() {
                return Err(Error::Protocol("invalid files.cancel".into()));
            }
            if let Some(id) = shared.id_here(&ctrl.id) {
                shared.cancel_transfer_from_peer(id, peer).await;
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}
