// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- PC-side client operations ----

pub(crate) fn new_upload_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..24).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}

pub(crate) async fn list(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
) -> Result<StorageFolder> {
    if !is_valid_storage_dir_path(&path) {
        return Err(Error::Protocol("invalid storage directory path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_READ)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    // Page by page: a folder of thousands of photos doesn't fit one answer.
    let mut all: Vec<StorageEntry> = Vec::new();
    let complete = loop {
        let offset = all.len() as u64;
        let req = Envelope::new(types::STORAGE_LIST, &StorageList { path: path.clone(), offset })?;
        let reply = session.request(req, REQUEST_TIMEOUT).await?;
        let body: StorageEntries = reply.expect_body(types::STORAGE_ENTRIES)?;
        let got = body.entries.len();
        all.extend(body.entries);
        if !body.more {
            break true;
        }
        if got == 0 || all.len() >= MAX_LISTED {
            break false;
        }
    };
    let entries = all.into_iter().filter_map(StorageEntry::sanitized).collect();
    Ok(StorageFolder { entries, complete })
}

pub(crate) async fn mkdir(shared: &Arc<Shared>, session: &Arc<Session>, path: String) -> Result<()> {
    if !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_MKDIR, &StorageMkdir { path })?;
    session.request(req, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

pub(crate) async fn rename(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    from: String,
    to: String,
    replace: bool,
) -> Result<()> {
    let body = StorageRename { from, to, replace };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid storage rename path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_RENAME, &body)?;
    session.request(req, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

pub(crate) async fn delete(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    confirmed: bool,
    only_empty: bool,
) -> Result<()> {
    let body = StorageDelete { path, confirmed, only_empty };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid storage delete path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_DELETE, &body)?;
    session.request(req, REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Fetches a small JPEG thumbnail (<= 32 KiB, ~256 px) for a photo or video at
/// `path` on `session` (`storage.thumb`).
pub(crate) async fn thumb(shared: &Arc<Shared>, session: &Arc<Session>, path: String) -> Result<Vec<u8>> {
    let body = StorageThumb { path };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid storage thumb path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_READ)?
        || !peer_offers(shared, &session.peer, STORAGE_THUMB)?
    {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let req = Envelope::new(types::STORAGE_THUMB, &body)?;
    let reply = session.request(req, REQUEST_TIMEOUT).await?;
    let thumb: StorageThumbData = reply.expect_body(types::STORAGE_THUMB_DATA)?;
    if !thumb.is_valid() {
        return Err(Error::Protocol("invalid storage thumbnail".into()));
    }
    Ok(thumb.data)
}

/// Opens a ranged read stream for `path` on `session`, returning the
/// [`StorageReadMeta`] and the raw QUIC [`RecvStream`].
pub(crate) async fn open_read_stream(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    offset: u64,
    length: Option<u64>,
) -> Result<(StorageReadMeta, RecvStream)> {
    let req = StorageRead { path, offset, length };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid storage read path".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_READ)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }

    let (mut send, mut recv) = session.open_bi().await?;
    let header =
        StreamHeader { svc: storage::SERVICE.into(), op: storage::OP_READ.into(), v: storage::VERSION };
    let header_env = Envelope::new(types::STREAM, &header)?;
    let req_env = Envelope::new(types::STORAGE_READ, &req)?.with_id(1);
    write_frame(&mut send, &header_env.to_cbor()).await?;
    write_frame(&mut send, &req_env.to_cbor()).await?;
    let _ = send.finish();

    let reply_bytes = match tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await {
        Ok(Ok(Some(b))) => b,
        Ok(Ok(None)) => return Err(Error::Offline),
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => return Err(Error::Timeout),
    };
    let reply = Envelope::from_cbor(&reply_bytes)?;
    let meta: StorageReadMeta = reply.expect_body(types::STORAGE_READ_META)?;
    Ok((meta, recv))
}

/// A `.nectarlink-part` file removed when dropped unless disarmed after a
/// successful save.
pub(super) struct PartFile {
    path: PathBuf,
    remove_on_drop: bool,
}

impl PartFile {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path, remove_on_drop: true }
    }

    pub(super) fn disarm(&mut self) {
        self.remove_on_drop = false;
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Holds the open part file before its [`PartFile`] cleanup guard so the file
/// handle is always closed before [`std::fs::remove_file`] runs on drop
/// (required on Windows).
pub(super) struct PartWriter {
    file: Option<tokio::fs::File>,
    /// What arrived and isn't written yet, up to [`WRITE_PIECE`].
    piece: Vec<u8>,
    pub(super) part: PartFile,
}

impl PartWriter {
    pub(super) fn new(file: tokio::fs::File, part: PartFile) -> Self {
        Self { file: Some(file), piece: Vec::new(), part }
    }

    pub(super) async fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        let Some(file) = self.file.as_mut() else {
            return Err(std::io::Error::other("part file already closed"));
        };
        self.piece.extend_from_slice(buf);
        if self.piece.len() >= WRITE_PIECE {
            file.write_all(&self.piece).await?;
            self.piece.clear();
        }
        Ok(())
    }

    pub(super) async fn flush_and_close(&mut self) -> std::io::Result<()> {
        if let Some(mut file) = self.file.take() {
            file.write_all(&self.piece).await?;
            file.flush().await?;
            // Android says that the phone is full only here (see `transfer::staging`).
            if cfg!(target_os = "android") {
                file.sync_all().await?;
            }
        }
        Ok(())
    }
}

/// How long after its last byte a phone may take to answer an upload. It
/// syncs the file, checks it, and may have to copy it to an SD card, so a big
/// one takes minutes. A lost connection ends the wait at once.
pub(super) fn answer_wait(size: u64) -> Duration {
    const SLOWEST_COPY: u64 = 4 * 1024 * 1024;
    Duration::from_secs(60 + size / SLOWEST_COPY)
}

/// The name of the part file a save is written to.
pub(super) fn save_part_name() -> String {
    format!(".{:016x}.nectarlink-part", rand::random::<u64>())
}

fn is_save_part_name(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|name| name.strip_suffix(".nectarlink-part"))
        .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Removes the part files of saves into `dir` that ended with the app's last run: they
/// can't go on. Only before any save starts, and where nothing else saves.
pub(crate) fn clear_save_parts(dir: &std::path::Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(is_save_part_name)
            && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

struct SaveTransferGuard {
    shared: Arc<Shared>,
    id: String,
}

impl Drop for SaveTransferGuard {
    fn drop(&mut self) {
        self.shared.unregister_transfer(&self.id);
    }
}

async fn wait_paused(pause_rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *pause_rx.borrow_and_update() {
        return;
    }
    while pause_rx.changed().await.is_ok() {
        if *pause_rx.borrow() {
            return;
        }
    }
    std::future::pending::<()>().await;
}

/// Updates a tracked save, or drops it when its peer is no longer paired.
/// Only this save is dropped: the same peer may have been paired again and
/// started a new one, and forget_peer already clears the rest.
pub(super) fn update_save_if_paired(state: &mut StorageState, transfer: Transfer, paired: bool) -> bool {
    if !paired {
        state.discard_save(&transfer.id);
        return false;
    }
    state.update_save(transfer)
}

fn emit_save(shared: &Shared, transfer: &Transfer) {
    let paired = shared.store.is_paired(&transfer.device);
    let mut state = shared.storage.lock().unwrap_or_else(|e| e.into_inner());
    let kept = match paired {
        Ok(paired) => update_save_if_paired(&mut state, transfer.clone(), paired),
        // A database error is not an unpair: keep the save.
        Err(_) => state.update_save(transfer.clone()),
    };
    drop(state);
    if kept {
        shared.emit(NodeEvent::Transfer(transfer.clone()));
    }
}

pub(super) fn save_resume_matches(
    meta: &StorageReadMeta,
    total: u64,
    initial_modified: i64,
    max_size: u64,
) -> bool {
    meta.size <= max_size && meta.size == total && meta.modified == initial_modified
}

/// Starts copying `path` from a connected phone's shared storage into
/// `save_dir` on a node-owned background task, reporting progress and completion
/// as an incoming [`NodeEvent::Transfer`].
pub(crate) async fn start_save(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    save_dir: PathBuf,
    max_size: u64,
) -> Result<StorageSaveStarted> {
    if !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage read path".into()));
    }
    let peer = session.peer;
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let (meta, mut recv) = open_read_stream(shared, session, path.clone(), 0, Some(max_size)).await?;
    if meta.size > max_size {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        return Err(Error::TooLarge);
    }
    let total = meta.size;
    if meta.length > total {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        return Err(Error::Protocol("phone sent more bytes than length".into()));
    }

    let save_dir = {
        let shared = shared.clone();
        tokio::task::spawn_blocking(move || shared.folder_to_save_in(save_dir))
            .await
            .map_err(std::io::Error::other)?
    };
    tokio::fs::create_dir_all(&save_dir).await.inspect_err(|_| {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
    })?;
    // A part file of its own, so two copies at once never share one, then
    // saved the way received files are.
    let partial = save_dir.join(save_part_name());
    let file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&partial).await.inspect_err(
        |_| {
            let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        },
    )?;
    let writer = PartWriter::new(file, PartFile::new(partial.clone()));

    let transfer_id = crate::transfer::new_id();
    let cancel = CancellationToken::new();
    let pause_rx =
        shared.register_local_transfer_control(&transfer_id, peer, Direction::Incoming, cancel.clone());
    let mut transfer = Transfer {
        id: transfer_id.clone(),
        device: peer,
        direction: Direction::Incoming,
        names: vec![name.clone()],
        files: 1,
        total,
        done: 0,
        reading: None,
        state: TransferState::Running,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };
    shared.storage.lock().unwrap_or_else(|e| e.into_inner()).begin_save(transfer.clone());
    let paired = shared.store.is_paired(&peer).inspect_err(|_| {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        shared.storage.lock().unwrap_or_else(|e| e.into_inner()).discard_save(&transfer_id);
        shared.unregister_transfer(&transfer_id);
    })?;
    if !paired || cancel.is_cancelled() {
        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
        shared.storage.lock().unwrap_or_else(|e| e.into_inner()).discard_save(&transfer_id);
        shared.unregister_transfer(&transfer_id);
        // Still paired means a storage toggle turned off and cancelled it.
        return Err(if paired { Error::Denied } else { Error::NotPaired });
    }
    // Through emit_save, so an unpair that lands just now drops the save
    // instead of showing a Running row nothing will finish.
    emit_save(shared, &transfer);

    let bg_shared = shared.clone();
    let bg_id = transfer_id.clone();
    let bg_name = name.clone();
    shared.runtime.spawn(async move {
        let _guard = SaveTransferGuard { shared: bg_shared.clone(), id: bg_id };
        run_save(
            bg_shared,
            peer,
            path,
            bg_name,
            save_dir,
            partial,
            max_size,
            writer,
            meta,
            recv,
            &mut transfer,
            cancel,
            pause_rx,
        )
        .await;
    });

    Ok(StorageSaveStarted { transfer_id, name, size: total })
}

#[allow(clippy::too_many_arguments)]
async fn run_save(
    shared: Arc<Shared>,
    peer: DeviceId,
    path: String,
    name: String,
    save_dir: PathBuf,
    partial: PathBuf,
    max_size: u64,
    mut writer: PartWriter,
    initial_meta: StorageReadMeta,
    initial_recv: RecvStream,
    transfer: &mut Transfer,
    cancel: CancellationToken,
    mut pause_rx: tokio::sync::watch::Receiver<bool>,
) {
    let total = transfer.total;
    let initial_modified = initial_meta.modified;
    let mut written = 0u64;
    let mut last_progress = Instant::now();
    let mut first = Some((initial_meta, initial_recv));

    let outcome: std::result::Result<(), TransferState> = async {
        loop {
            if cancel.is_cancelled() || shared.cancel.is_cancelled() {
                if let Some((_, mut recv)) = first.take() {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                }
                return Err(TransferState::Cancelled);
            }

            if *pause_rx.borrow_and_update() {
                if let Some((_, mut recv)) = first.take() {
                    let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                }
                transfer.done = written;
                transfer.state = TransferState::Paused;
                emit_save(&shared, transfer);
                loop {
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => return Err(TransferState::Cancelled),
                        () = shared.cancel.cancelled() => return Err(TransferState::Cancelled),
                        changed = pause_rx.changed() => {
                            if changed.is_err() {
                                return Err(TransferState::Cancelled);
                            }
                            if !*pause_rx.borrow() {
                                break;
                            }
                        }
                    }
                }
                transfer.done = written;
                transfer.state = TransferState::Running;
                emit_save(&shared, transfer);
                continue;
            }

            if written == total {
                drop(first.take());
                writer.flush_and_close().await.map_err(|e| {
                    TransferState::Failed(if crate::transfer::is_full(&e) {
                        TransferFailure::NoSpace
                    } else {
                        TransferFailure::Other(format!("can't flush: {}", e.kind()))
                    })
                })?;
                return Ok(());
            }

            let (meta, mut recv) = match first.take() {
                Some(stream) => stream,
                None => {
                    let remaining = total.saturating_sub(written);
                    let Some(session) = shared.session(&peer) else {
                        return Err(TransferState::Failed(TransferFailure::Unreachable));
                    };
                    let opened = tokio::select! {
                        biased;
                        () = cancel.cancelled() => return Err(TransferState::Cancelled),
                        () = shared.cancel.cancelled() => return Err(TransferState::Cancelled),
                        () = wait_paused(&mut pause_rx) => continue,
                        res = open_read_stream(&shared, &session, path.clone(), written, Some(remaining)) => res,
                    };
                    let (meta, mut recv) = match opened {
                        Ok(pair) => pair,
                        Err(Error::Denied) => return Err(TransferState::Failed(TransferFailure::Denied)),
                        Err(Error::Offline | Error::Timeout) => {
                            return Err(TransferState::Failed(TransferFailure::Unreachable));
                        }
                        Err(e) => return Err(TransferState::Failed(TransferFailure::Other(e.to_string()))),
                    };
                    if !save_resume_matches(&meta, total, initial_modified, max_size) {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        return Err(TransferState::Failed(TransferFailure::Other(
                            "file changed while copying".into(),
                        )));
                    }
                    (meta, recv)
                }
            };

            let remaining = total.saturating_sub(written);
            if meta.length > remaining {
                let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                return Err(TransferState::Failed(TransferFailure::Other(
                    "phone sent more bytes than length".into(),
                )));
            }

            let mut stream_written = 0u64;
            let mut paused_mid_stream = false;
            loop {
                let read = tokio::select! {
                    biased;
                    () = cancel.cancelled() => {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        return Err(TransferState::Cancelled);
                    }
                    () = shared.cancel.cancelled() => {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        return Err(TransferState::Cancelled);
                    }
                    () = wait_paused(&mut pause_rx) => {
                        let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                        paused_mid_stream = true;
                        break;
                    }
                    chunk = recv.read_chunk(CHUNK_SIZE) => chunk,
                };
                match read {
                    Ok(Some(chunk)) => {
                        let next = match stream_written.checked_add(chunk.len() as u64) {
                            Some(n) if n <= meta.length => n,
                            _ => {
                                let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                                return Err(TransferState::Failed(TransferFailure::Other(
                                    "phone sent more bytes than length".into(),
                                )));
                            }
                        };
                        if let Err(e) = writer.write_all(&chunk).await {
                            let _ = recv.stop(iroh::endpoint::VarInt::from_u32(0));
                            let failure = if crate::transfer::is_full(&e) {
                                TransferFailure::NoSpace
                            } else {
                                TransferFailure::Other(format!("can't write: {}", e.kind()))
                            };
                            return Err(TransferState::Failed(failure));
                        }
                        stream_written = next;
                        written += chunk.len() as u64;
                        if last_progress.elapsed() >= SAVE_PROGRESS_EVERY {
                            transfer.done = written;
                            transfer.state = TransferState::Running;
                            emit_save(&shared, transfer);
                            last_progress = Instant::now();
                        }
                    }
                    Ok(None) => break,
                    Err(_) => return Err(TransferState::Failed(TransferFailure::Unreachable)),
                }
            }
            if paused_mid_stream {
                continue;
            }
            if stream_written != meta.length {
                return Err(TransferState::Failed(TransferFailure::Unreachable));
            }
            if written < total && stream_written == 0 {
                return Err(TransferState::Failed(TransferFailure::Unreachable));
            }
        }
    }
    .await;

    match outcome {
        Ok(()) => {
            if cancel.is_cancelled()
                || shared.cancel.is_cancelled()
                || !shared.store.is_paired(&peer).unwrap_or(false)
            {
                drop(writer);
                transfer.done = written;
                transfer.state = TransferState::Cancelled;
                emit_save(&shared, transfer);
                return;
            }
            let saves = shared.clone();
            let saved = tokio::task::spawn_blocking(move || {
                crate::transfer::save_received(&saves.folder_to_save_in(save_dir), &name, &partial)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| format!("can't save: {}", e.kind())));
            match saved {
                Ok(target) => {
                    writer.part.disarm();
                    drop(writer);
                    transfer.done = total;
                    transfer.state = TransferState::Done { saved: vec![target] };
                    emit_save(&shared, transfer);
                }
                Err(msg) => {
                    drop(writer);
                    transfer.done = written;
                    transfer.state = TransferState::Failed(TransferFailure::Other(msg));
                    emit_save(&shared, transfer);
                }
            }
        }
        Err(state) => {
            drop(writer);
            transfer.done = written;
            transfer.state = state;
            emit_save(&shared, transfer);
        }
    }
}

/// Copies `path` from a connected device into the local file `dest`, in one
/// stream. `dest` is there only once the whole file is; a file that changed on
/// the other device meanwhile fails rather than being a bit of both versions.
pub(crate) async fn download(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    dest: PathBuf,
) -> Result<StorageReadMeta> {
    let (meta, mut recv) = open_read_stream(shared, session, path.clone(), 0, None).await?;
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut writer = PartWriter::new(tokio::fs::File::create(&dest).await?, PartFile::new(dest));
    let mut got = 0u64;
    while let Some(chunk) = recv.read_chunk(CHUNK_SIZE).await.map_err(|_| Error::Offline)? {
        got += chunk.len() as u64;
        if got > meta.length {
            return Err(Error::Protocol("phone sent more bytes than length".into()));
        }
        writer.write_all(&chunk).await?;
    }
    if got != meta.length || meta.length != meta.size {
        return Err(Error::Offline);
    }
    writer.flush_and_close().await?;
    // Reading nothing of it tells its size and date now.
    if let Ok((now, _)) = open_read_stream(shared, session, path, 0, Some(0)).await
        && (now.size, now.modified) != (meta.size, meta.modified)
    {
        return Err(Error::Protocol("the file changed while it was copied".into()));
    }
    writer.part.disarm();
    Ok(meta)
}

/// Compares the file `path` on the other device with the local file `source`,
/// byte for byte: its version there if they hold the same, `None` if not. It's
/// read across only when both are the same size.
pub(crate) async fn same_content(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    source: PathBuf,
) -> Result<Option<StorageVersion>> {
    let size = tokio::fs::metadata(&source).await?.len();
    let (meta, mut recv) = open_read_stream(shared, session, path, 0, None).await?;
    if meta.size != size {
        return Ok(None);
    }
    let mut hasher = blake3::Hasher::new();
    let mut got = 0u64;
    loop {
        let chunk = tokio::time::timeout(STREAM_TIMEOUT, recv.read_chunk(CHUNK_SIZE))
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|_| Error::Offline)?;
        let Some(chunk) = chunk else { break };
        got += chunk.len() as u64;
        hasher.update(&chunk);
    }
    if got != meta.size {
        return Err(Error::Offline);
    }
    let (here_size, here) = tokio::task::spawn_blocking(move || {
        crate::transfer::hash_whole_file(std::fs::File::open(source)?).map(|(_, size, hash)| (size, hash))
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))??;
    let same = here_size == got && hasher.finalize().to_hex().eq_ignore_ascii_case(&here);
    Ok(same.then_some(StorageVersion { size: meta.size, modified: meta.modified }))
}

/// Starts copying the file `source` to `path` on a connected phone on a
/// node-owned background task, as an outgoing [`NodeEvent::Transfer`] that can
/// be paused, resumed and cancelled like any other.
pub(crate) async fn start_upload(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    source: PathBuf,
    replace: bool,
) -> Result<StorageSaveStarted> {
    if !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage write path".into()));
    }
    let peer = session.peer;
    if !peer_offers(shared, &peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &peer)? {
        return Err(Error::Denied);
    }
    let meta = tokio::fs::metadata(&source).await?;
    if !meta.is_file() {
        return Err(Error::Protocol("storage write source must be a regular file".into()));
    }
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let total = meta.len();
    let id = crate::transfer::new_id();
    let cancel = CancellationToken::new();
    let pause_rx = shared.register_local_transfer_control(&id, peer, Direction::Outgoing, cancel.clone());
    let guard = SaveTransferGuard { shared: shared.clone(), id: id.clone() };
    let mut transfer = Transfer {
        id: id.clone(),
        device: peer,
        direction: Direction::Outgoing,
        names: vec![name.clone()],
        files: 1,
        total,
        done: 0,
        reading: None,
        state: TransferState::Running,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };
    shared.storage.lock().unwrap_or_else(|e| e.into_inner()).begin_save(transfer.clone());
    emit_save(shared, &transfer);

    let shared = shared.clone();
    let runtime = shared.runtime.clone();
    runtime.spawn(async move {
        let _guard = guard;
        let state = run_upload(&shared, peer, (path, replace), source, &mut transfer, cancel, pause_rx).await;
        if matches!(state, TransferState::Done { .. }) {
            transfer.done = total;
        }
        transfer.state = state;
        emit_save(&shared, &transfer);
    });
    Ok(StorageSaveStarted { transfer_id: id, name, size: total })
}

/// Sends one upload to its end, through pauses; returns how it ended.
async fn run_upload(
    shared: &Arc<Shared>,
    peer: DeviceId,
    (path, replace): (String, bool),
    source: PathBuf,
    transfer: &mut Transfer,
    cancel: CancellationToken,
    mut pause_rx: tokio::sync::watch::Receiver<bool>,
) -> TransferState {
    // One ID for every try, so the phone goes on from what it has.
    let upload = new_upload_id();
    let (progress, mut progressed) = tokio::sync::watch::channel(0u64);
    let mut last_progress = Instant::now();
    loop {
        if *pause_rx.borrow_and_update() {
            transfer.state = TransferState::Paused;
            emit_save(shared, transfer);
            while *pause_rx.borrow_and_update() {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return TransferState::Cancelled,
                    () = shared.cancel.cancelled() => return TransferState::Cancelled,
                    changed = pause_rx.changed() => if changed.is_err() {
                        return TransferState::Cancelled;
                    },
                }
            }
            transfer.state = TransferState::Running;
            emit_save(shared, transfer);
        }
        let Some(session) = shared.session(&peer) else {
            return TransferState::Failed(TransferFailure::Unreachable);
        };
        let write = write_with_id(
            shared,
            &session,
            upload.clone(),
            path.clone(),
            // Opened again for each try, maybe long after it was agreed to.
            FileSource::Resolved(source.clone()),
            None,
            (!replace).then(Vec::new),
            None,
            Some(&progress),
        );
        tokio::pin!(write);
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return TransferState::Cancelled,
                () = shared.cancel.cancelled() => return TransferState::Cancelled,
                () = wait_paused(&mut pause_rx) => break,
                result = &mut write => return match result {
                    Ok(_) => TransferState::Done { saved: Vec::new() },
                    Err(Error::Denied) => TransferState::Failed(TransferFailure::Denied),
                    Err(Error::Offline | Error::Timeout | Error::Network(_)) => {
                        TransferState::Failed(TransferFailure::Unreachable)
                    }
                    // Paused after the last byte, it may be this very file that's there.
                    Err(e) if e.is_another_version() && *progress.borrow() >= transfer.total => {
                        match same_content(shared, &session, path.clone(), source.clone()).await {
                            Ok(Some(_)) => TransferState::Done { saved: Vec::new() },
                            _ => TransferState::Failed(TransferFailure::Other(e.to_string())),
                        }
                    }
                    Err(e) => TransferState::Failed(TransferFailure::Other(e.to_string())),
                },
                Ok(()) = progressed.changed() => {
                    transfer.done = *progressed.borrow_and_update();
                    if last_progress.elapsed() >= SAVE_PROGRESS_EVERY {
                        emit_save(shared, transfer);
                        last_progress = Instant::now();
                    }
                }
            }
        }
    }
}

/// Uploads `source` to `path` on `session` with resumable upload ID `id`.
/// If `stop_after` is `Some(limit)`, stops sending after `limit` total bytes
/// (used by tests to simulate an interrupted upload before resuming).
/// `replaces`: see [`StorageWriteOffer::replaces`].
/// `progress` hears how much of the file has been handed to the connection.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn write_with_id(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    id: String,
    path: String,
    source: FileSource,
    modified: Option<i64>,
    replaces: Option<Vec<StorageVersion>>,
    stop_after: Option<u64>,
    progress: Option<&tokio::sync::watch::Sender<u64>>,
) -> Result<StorageWriteDone> {
    if !is_valid_storage_id(&id) || !is_valid_storage_path(&path) {
        return Err(Error::Protocol("invalid storage write offer".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }

    let platform = shared.platform.clone();
    let (std_file, size, file_mtime, digest) =
        tokio::task::spawn_blocking(move || -> Result<(std::fs::File, u64, Option<i64>, String)> {
            let f = match source {
                FileSource::Path(p) => std::fs::File::open(&p)?,
                FileSource::Resolved(p) => crate::transfer::own_file::open_resolved(&p)?,
                FileSource::File(f) => f,
                FileSource::Uri(uri) => platform
                    .open_uri(&uri)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?,
            };
            let meta = f.metadata()?;
            if !meta.is_file() {
                return Err(Error::Protocol("storage write source must be a regular file".into()));
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_millis()).ok());
            let (f, size, digest) = crate::transfer::hash_whole_file(f)?;
            Ok((f, size, mtime, digest))
        })
        .await
        .map_err(|e| Error::Internal(e.to_string()))??;

    let modified = modified.or(file_mtime);
    let offer = StorageWriteOffer { id, path, size, modified, blake3: Some(digest), replaces };
    if !offer.is_valid() {
        return Err(Error::Protocol("invalid storage write offer".into()));
    }

    let (mut send, recv, accept) = offer_write(session, &offer).await?;
    let start = accept.have.min(size);
    let target_end = stop_after.map_or(size, |limit| limit.min(size));

    if target_end > start {
        let to_read = target_end - start;
        let (tx, mut rx) = tokio::sync::mpsc::channel::<std::result::Result<Bytes, std::io::Error>>(8);
        tokio::task::spawn_blocking(move || {
            let mut f = std_file;
            if start > 0
                && let Err(e) = f.seek(SeekFrom::Start(start))
            {
                let _ = tx.blocking_send(Err(e));
                return;
            }
            let mut rem = to_read;
            while rem > 0 {
                let want = (rem as usize).min(CHUNK_SIZE);
                let mut buf = vec![0u8; want];
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.truncate(n);
                        rem -= n as u64;
                        if tx.blocking_send(Ok(Bytes::from(buf))).is_err() {
                            return;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        return;
                    }
                }
            }
        });

        let mut sent = start;
        while let Some(chunk) = rx.recv().await {
            let bytes = chunk?;
            sent += bytes.len() as u64;
            send.write_chunk(bytes).await.map_err(|_| Error::Offline)?;
            if let Some(progress) = progress {
                progress.send_replace(sent);
            }
        }
    }

    if stop_after.is_some_and(|limit| limit < size) {
        let _ = send.finish();
        return Err(Error::Offline);
    }

    end_write(send, recv, size).await
}

/// Whether an offer the phone turned down is worth making again right away. A
/// full phone answers BUSY as well, and stays full.
pub(super) fn clears_soon(refusal: &nectarlink_protocol::ProtocolError) -> bool {
    use nectarlink_protocol::ProtocolError::Remote;
    matches!(refusal, Remote { code: ErrorCode::Busy, msg } if msg != crate::error::NO_SPACE)
}

/// Offers a file to the phone on a stream of its own; returns the stream and
/// how much of it the phone has.
async fn offer_write(
    session: &Arc<Session>,
    offer: &StorageWriteOffer,
) -> Result<(SendStream, RecvStream, StorageWriteAccept)> {
    let header =
        StreamHeader { svc: storage::SERVICE.into(), op: storage::OP_WRITE.into(), v: storage::VERSION };
    let header_env = Envelope::new(types::STREAM, &header)?;
    let offer_env = Envelope::new(types::STORAGE_WRITE, offer)?.with_id(1);
    // A write resumed right after one was cut off can find the phone still
    // finishing the first with the file: it answers BUSY, and that clears in a
    // moment, so the offer is made again for a few seconds before giving up.
    let busy_until = tokio::time::Instant::now() + BUSY_RETRY_FOR;
    loop {
        let (mut send, mut recv) = session.open_bi().await?;
        write_frame(&mut send, &header_env.to_cbor()).await?;
        write_frame(&mut send, &offer_env.to_cbor()).await?;

        let accept_bytes = match tokio::time::timeout(STREAM_TIMEOUT, read_frame(&mut recv)).await {
            Ok(Ok(Some(b))) => b,
            Ok(Ok(None)) => return Err(Error::Offline),
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(Error::Timeout),
        };
        let accept_env = Envelope::from_cbor(&accept_bytes)?;
        match accept_env.expect_body::<StorageWriteAccept>(types::STORAGE_WRITE_ACCEPT) {
            Ok(accept) => return Ok((send, recv, accept)),
            Err(e) if clears_soon(&e) && tokio::time::Instant::now() < busy_until => {
                let _ = send.finish();
                tokio::time::sleep(BUSY_RETRY_EVERY).await;
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Ends an upload whose bytes are all sent: waits until the phone has put the
/// file of `size` bytes in its place.
async fn end_write(mut send: SendStream, mut recv: RecvStream, size: u64) -> Result<StorageWriteDone> {
    send.finish().map_err(|_| Error::Offline)?;
    let done_bytes = match tokio::time::timeout(answer_wait(size), read_frame(&mut recv)).await {
        Ok(Ok(Some(b))) => b,
        Ok(Ok(None)) => return Err(Error::Offline),
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => return Err(Error::Timeout),
    };
    let done_env = Envelope::from_cbor(&done_bytes)?;
    let done: StorageWriteDone = done_env.expect_body(types::STORAGE_WRITE_DONE)?;
    Ok(done)
}

/// Uploads `size` bytes to `path` on `session` as they come in on `pieces`,
/// without a file on this side. The phone puts the file in its place only once
/// all of them are there, so one that breaks off changes nothing.
pub(crate) async fn write_pieces(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    path: String,
    size: u64,
    mut pieces: tokio::sync::mpsc::Receiver<Vec<u8>>,
) -> Result<StorageWriteDone> {
    let offer =
        StorageWriteOffer { id: new_upload_id(), path, size, modified: None, blake3: None, replaces: None };
    if !offer.is_valid() {
        return Err(Error::Protocol("invalid storage write offer".into()));
    }
    if !peer_offers(shared, &session.peer, STORAGE_WRITE)? {
        return Err(Error::Unsupported);
    }
    if !pc_allows(shared, &session.peer)? {
        return Err(Error::Denied);
    }
    let (mut send, recv, _) = offer_write(session, &offer).await?;
    let mut sent = 0u64;
    while let Some(piece) = pieces.recv().await {
        sent += piece.len() as u64;
        if sent > size {
            return Err(Error::Protocol("more bytes than announced".into()));
        }
        send.write_chunk(Bytes::from(piece)).await.map_err(|_| Error::Offline)?;
    }
    if sent != size {
        return Err(Error::Io(std::io::ErrorKind::UnexpectedEof.into()));
    }
    end_write(send, recv, size).await
}
