// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Server ----

enum ServerStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::server::TlsStream<TcpStream>>),
}

impl AsyncRead for ServerStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ServerStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_flush(cx),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

pub(super) async fn handle_incoming_connection(
    shared: Arc<Shared>,
    tcp: TcpStream,
    remote_addr: SocketAddr,
    cancel: CancellationToken,
) {
    let mut first = [0u8; 1];
    let peeked = tokio::time::timeout(Duration::from_secs(5), tcp.peek(&mut first)).await;
    let Ok(Ok(1)) = peeked else { return };

    let mut stream = if first[0] == 0x16 {
        let acceptor = TlsAcceptor::from(shared.localsend.server_tls.clone());
        let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(8), acceptor.accept(tcp)).await else {
            return;
        };
        ServerStream::Tls(Box::new(tls))
    } else {
        ServerStream::Plain(tcp)
    };

    let Ok(Ok(head)) = tokio::time::timeout(REQUEST_DEADLINE, read_http_head(&mut stream)).await else {
        return;
    };
    if head.from_browser {
        let _ = write_http_response(&mut stream, 403, "Forbidden", None, &[]).await;
        return;
    }
    let (path, query) = match head.target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (head.target.as_str(), ""),
    };

    match (head.method.as_str(), path) {
        ("GET", "/api/localsend/v2/info" | "/api/localsend/v1/info") => {
            let info = build_our_info_dto(&shared);
            let body = serde_json::to_vec(&info).unwrap_or_default();
            let _ = write_http_response(&mut stream, 200, "OK", Some("application/json"), &body).await;
        }
        ("POST", "/api/localsend/v2/register" | "/api/localsend/v1/register") => {
            let Ok(body) = read_request_body(&mut stream, &head).await else { return };
            if let Ok(dto) = serde_json::from_slice::<MulticastDto>(&body)
                && dto.fingerprint != shared.localsend.identity.fingerprint
                && !dto.alias.trim().is_empty()
            {
                let ip = remote_addr.ip().to_string();
                let port = if dto.port == 0 { LOCALSEND_DEFAULT_PORT } else { dto.port };
                let protocol = if dto.protocol.eq_ignore_ascii_case("http") {
                    "http".to_owned()
                } else {
                    "https".to_owned()
                };
                let peer = LocalSendPeer {
                    id: peer_device_id(&dto.fingerprint, &ip, port),
                    alias: dto.alias,
                    device_model: dto.device_model,
                    device_type: dto.device_type.unwrap_or_else(|| "desktop".into()),
                    fingerprint: dto.fingerprint,
                    ip,
                    port,
                    protocol,
                };
                shared.localsend.upsert_peer(&shared, peer);
            }
            let info = build_our_info_dto(&shared);
            let resp_body = serde_json::to_vec(&info).unwrap_or_default();
            let _ = write_http_response(&mut stream, 200, "OK", Some("application/json"), &resp_body).await;
        }
        ("POST", "/api/localsend/v2/prepare-upload" | "/api/localsend/v1/prepare-upload") => {
            handle_prepare_upload(&shared, &mut stream, &head, remote_addr, &cancel).await;
        }
        ("POST", "/api/localsend/v2/upload" | "/api/localsend/v1/upload") => {
            handle_upload(&shared, &mut stream, &head, query, remote_addr).await;
        }
        ("POST", "/api/localsend/v2/cancel" | "/api/localsend/v1/cancel") => {
            handle_cancel(&shared, &mut stream, query, remote_addr).await;
        }
        _ => {
            let _ = write_http_response(&mut stream, 404, "Not Found", None, &[]).await;
        }
    }
}

async fn handle_prepare_upload(
    shared: &Arc<Shared>,
    stream: &mut ServerStream,
    head: &HttpHead,
    remote_addr: SocketAddr,
    conn_cancel: &CancellationToken,
) {
    let Ok(body) = read_request_body(stream, head).await else { return };
    let Ok(req) = serde_json::from_slice::<PrepareUploadRequestDto>(&body) else {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    };
    if req.files.is_empty() || req.files.len() > files::MAX_FILES {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    }
    // Each file is uploaded by its id, so two with one id could never both arrive.
    let mut ids = std::collections::HashSet::with_capacity(req.files.len());
    if !req.files.values().all(|f| ids.insert(f.id.as_str())) {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    }
    shared.localsend.sweep_idle_sessions(shared);
    // Prompts from one address, and in all, are limited: they'd otherwise
    // stack up and each hold a connection for a minute. So is how often one
    // address asks after its requests came to nothing.
    if !shared.localsend.turned_down.may_ask(remote_addr.ip(), Instant::now()) {
        let _ = write_http_response(stream, 429, "Too Many Requests", None, &[]).await;
        return;
    }
    let Some(_waiting) = shared.localsend.approval_sources.try_take(
        remote_addr.ip(),
        MAX_PENDING_APPROVALS_PER_SOURCE,
        MAX_PENDING_APPROVALS,
    ) else {
        let _ = write_http_response(stream, 429, "Too Many Requests", None, &[]).await;
        return;
    };

    let ip = remote_addr.ip().to_string();
    let port = req.info.port.unwrap_or(LOCALSEND_DEFAULT_PORT);
    let protocol = req
        .info
        .protocol
        .as_deref()
        .map(|p| if p.eq_ignore_ascii_case("http") { "http" } else { "https" })
        .unwrap_or("https")
        .to_owned();
    let alias = if req.info.alias.trim().is_empty() { ip.clone() } else { req.info.alias.trim().to_owned() };
    let peer_id = peer_device_id(&req.info.fingerprint, &ip, port);
    let peer = LocalSendPeer {
        id: peer_id,
        alias: alias.clone(),
        device_model: req.info.device_model,
        device_type: req.info.device_type.unwrap_or_else(|| "desktop".into()),
        fingerprint: req.info.fingerprint,
        ip,
        port,
        protocol,
    };
    shared.localsend.upsert_peer(shared, peer);

    let session_id = format!("lss_{}", random_token());
    let transfer_id = format!("ls_{}", random_token());
    // Read once: the files go where they started even if the folder changes meanwhile.
    let downloads_dir = shared.downloads_dir();
    let placeholder_staging_dir =
        downloads_dir.join(crate::transfer::INCOMING_STAGING_DIR).join("localsend").join(&session_id);

    let mut sorted_files: Vec<FileDto> = req.files.into_values().collect();
    sorted_files.sort_by(|a, b| a.file_name.cmp(&b.file_name).then_with(|| a.id.cmp(&b.id)));

    let mut specs = Vec::with_capacity(sorted_files.len());
    let mut tokens = HashMap::with_capacity(sorted_files.len());
    let mut names: Vec<String> = Vec::new();
    let mut total_bytes: u64 = 0;

    for (idx, dto) in sorted_files.into_iter().enumerate() {
        let (folder, safe_name) = split_localsend_file_name(&dto.file_name);
        if let Some(ref f) = folder {
            let top = f.split('/').next().unwrap_or(f);
            if !names.iter().any(|n| n == top) {
                names.push(top.to_owned());
            }
        } else {
            names.push(safe_name.clone());
        }
        total_bytes = total_bytes.saturating_add(dto.size);
        let token = format!("tok_{}", random_token());
        tokens.insert(dto.id.clone(), token.clone());
        specs.push(IncomingFileSpec {
            file_id: dto.id,
            token,
            safe_name,
            folder,
            size: dto.size,
            sha256: dto
                .sha256
                .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(|h| h.to_ascii_lowercase()),
            part_path: placeholder_staging_dir.join(format!("{idx}.part")),
            uploaded: false,
            uploading: false,
            failed: false,
        });
    }

    // Before approval (no disk writes yet): verify the destination drive has room.
    let dest_free = {
        let dir = downloads_dir.clone();
        tokio::task::spawn_blocking(move || crate::transfer::free_space(&dir)).await.ok().flatten()
    };
    if !crate::transfer::has_space_for_incoming(dest_free, dest_free, true, total_bytes) {
        let _ = write_http_response(stream, 507, "Insufficient Storage", None, &[]).await;
        return;
    }

    let transfer = Transfer {
        id: transfer_id.clone(),
        device: peer_id,
        direction: Direction::Incoming,
        names,
        files: specs.len(),
        total: total_bytes,
        done: 0,
        reading: None,
        state: TransferState::Requested,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };

    let cancel = CancellationToken::new();
    shared.register_transfer(&transfer_id, cancel.clone());
    let (approval_tx, approval_rx) = oneshot::channel::<bool>();
    shared
        .localsend
        .pending_approvals
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(transfer_id.clone(), approval_tx);

    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let accepted = tokio::select! {
        _ = conn_cancel.cancelled() => false,
        _ = cancel.cancelled() => false,
        _ = tokio::time::sleep(APPROVAL_TIMEOUT) => false,
        res = approval_rx => res.unwrap_or(false),
        // The sender gave up: LocalSend closes the connection, as there's no session to
        // cancel yet. It sends nothing more before the answer either.
        _ = async { let _ = stream.read(&mut [0u8; 1]).await; } => false,
    };

    shared.localsend.pending_approvals.lock().unwrap_or_else(|e| e.into_inner()).remove(&transfer_id);

    if accepted {
        shared.localsend.turned_down.forget(remote_addr.ip());
    } else {
        shared.localsend.turned_down.note(remote_addr.ip(), Instant::now());
        shared.unregister_transfer(&transfer_id);
        let mut cancelled = transfer;
        cancelled.state = TransferState::Cancelled;
        shared.emit(NodeEvent::Transfer(cancelled));
        let _ = write_http_response(stream, 403, "Forbidden", None, &[]).await;
        return;
    }

    let staging = {
        let save_to = downloads_dir.clone();
        let fallback = shared.incoming_dir();
        let sid = session_id.clone();
        let saves = shared.clone();
        tokio::task::spawn_blocking(move || {
            let save_to = saves.folder_to_save_in(save_to);
            crate::transfer::choose_incoming_staging(&save_to, &fallback, "localsend", &sid)
                .map(|staging| (save_to, staging))
        })
        .await
        .ok()
        .and_then(std::result::Result::ok)
    };
    let Some((downloads_dir, staging)) = staging else {
        shared.unregister_transfer(&transfer_id);
        let mut failed = transfer;
        failed.state = upload_failed("cannot create staging directory");
        shared.emit(NodeEvent::Transfer(failed));
        let _ = write_http_response(stream, 500, "Internal Server Error", None, &[]).await;
        return;
    };
    let staging_dir = staging.dir;
    if !staging.on_destination {
        let staging_free = {
            let dir = staging_dir.clone();
            tokio::task::spawn_blocking(move || crate::transfer::free_space(&dir)).await.ok().flatten()
        };
        if !crate::transfer::has_space_for_incoming(staging_free, dest_free, false, total_bytes) {
            let dir = staging_dir.clone();
            let _ = tokio::task::spawn_blocking(move || crate::transfer::remove_incoming_staging(&dir)).await;
            shared.unregister_transfer(&transfer_id);
            let mut failed = transfer;
            failed.state = TransferState::Failed(TransferFailure::NoSpace);
            shared.emit(NodeEvent::Transfer(failed));
            let _ = write_http_response(stream, 507, "Insufficient Storage", None, &[]).await;
            return;
        }
    }
    for (idx, spec) in specs.iter_mut().enumerate() {
        spec.part_path = staging_dir.join(format!("{idx}.part"));
    }

    let mut running_transfer = transfer;
    running_transfer.state = TransferState::Running;
    shared.emit(NodeEvent::Transfer(running_transfer.clone()));

    let session = Arc::new(Mutex::new(UploadSession {
        transfer: running_transfer,
        peer_name: alias,
        staging_dir,
        downloads_dir,
        files: specs,
        folder_roots: HashMap::new(),
        saved_items: Vec::new(),
        cancel: cancel.clone(),
        last_progress: Instant::now() - PROGRESS_EVERY,
        last_activity: Instant::now(),
        failure: None,
        peer_ip: remote_addr.ip().to_canonical(),
    }));
    shared
        .localsend
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(session_id.clone(), session.clone());
    watch_session(shared, session_id.clone(), session);

    let resp = PrepareUploadResponseDto { session_id: session_id.clone(), files: tokens };
    let resp_body = serde_json::to_vec(&resp).unwrap_or_default();
    if write_http_response(stream, 200, "OK", Some("application/json"), &resp_body).await.is_err() {
        // It never heard of the session, so nothing will come.
        take_and_end_session(shared, &session_id, TransferState::Cancelled).await;
    }
}

/// Turns an upload away, reading what is still being sent for a moment: closed with
/// unread bytes, the connection is reset and the sender may never see the answer.
async fn refuse_upload(stream: &mut ServerStream, status: u16, reason: &str) {
    let _ = write_http_response(stream, status, reason, None, &[]).await;
    crate::web_share::drop_unread(stream).await;
}

async fn handle_upload(
    shared: &Arc<Shared>,
    stream: &mut ServerStream,
    head: &HttpHead,
    query: &str,
    remote_addr: SocketAddr,
) {
    let params = parse_query(query);
    let (Some(session_id), Some(file_id), Some(token)) =
        (params.get("sessionId").cloned(), params.get("fileId").cloned(), params.get("token").cloned())
    else {
        refuse_upload(stream, 400, "Bad Request").await;
        return;
    };

    shared.localsend.sweep_idle_sessions(shared);
    let Some(session_arc) =
        shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner()).get(&session_id).cloned()
    else {
        refuse_upload(stream, 404, "Not Found").await;
        return;
    };

    let lookup = session_arc.lock().unwrap_or_else(|e| e.into_inner()).claim_upload(
        remote_addr.ip(),
        &file_id,
        &token,
    );

    let (spec_idx, part_path, expected_size, expected_sha256, cancel, transfer_id) = match lookup {
        UploadLookup::NotFound => {
            refuse_upload(stream, 404, "Not Found").await;
            return;
        }
        UploadLookup::Forbidden => {
            refuse_upload(stream, 403, "Forbidden").await;
            return;
        }
        UploadLookup::Found(idx, p, sz, sha, c, tid) => (idx, p, sz, sha, c, tid),
    };

    let part_for_open = part_path.clone();
    let Ok(Ok(std_out)) =
        tokio::task::spawn_blocking(move || crate::transfer::open_safe_part_file(&part_for_open, true)).await
    else {
        session_arc.lock().unwrap_or_else(|e| e.into_inner()).files[spec_idx].uploading = false;
        refuse_upload(stream, 500, "Internal Server Error").await;
        return;
    };
    let mut out = tokio::fs::File::from_std(std_out);

    let mut received = 0u64;
    let stream_res = stream_body_to_file(stream, head, &mut out, expected_size, &cancel, |delta| {
        received += delta;
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_activity = Instant::now();
        guard.transfer.done = guard.transfer.done.saturating_add(delta);
        if guard.last_progress.elapsed() >= PROGRESS_EVERY {
            guard.last_progress = Instant::now();
            shared.emit(NodeEvent::Transfer(guard.transfer.clone()));
        }
    })
    .await;

    // A write that fails late shows up here, before the sender hears it arrived.
    let stream_res = match stream_res {
        Ok(()) => match out.flush().await {
            Ok(()) => Ok(()),
            Err(e) => Err(upload_failed(&format!("can't write: {}", e.kind()))),
        },
        Err(state) => Err(state),
    };
    drop(out);

    let stream_res = match (stream_res, expected_sha256) {
        (Ok(()), Some(expected)) => {
            let path = part_path.clone();
            let actual = tokio::task::spawn_blocking(move || sha256_file_hex(&path)).await;
            if matches!(actual, Ok(Ok(ref h)) if *h == expected) {
                Ok(())
            } else {
                Err(TransferState::Failed(TransferFailure::Integrity))
            }
        }
        (res, _) => res,
    };

    if let Err(TransferState::Cancelled) = stream_res {
        take_and_end_session(shared, &session_id, TransferState::Cancelled).await;
        let _ = write_http_response(stream, 500, "Upload Interrupted", None, &[]).await;
        return;
    }

    // Move completed part file into downloads_dir.
    let saved = match stream_res {
        Ok(()) => finalize_uploaded_file(shared, &session_arc, spec_idx)
            .await
            .map_err(|e| upload_failed(&format!("can't save: {}", e.kind()))),
        Err(state) => Err(state),
    };
    if let Err(state) = saved {
        // Remove the failed regular part file so a retry can create a fresh one safely.
        let part_to_remove = part_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(meta) = std::fs::symlink_metadata(&part_to_remove)
                && meta.is_file()
                && !crate::transfer::is_symlink_or_redirect_path(&part_to_remove, &meta)
            {
                let _ = std::fs::remove_file(&part_to_remove);
            }
        })
        .await;
        // Only this file: the others go on, and it may come again until they're done.
        let over = session_arc.lock().unwrap_or_else(|e| e.into_inner()).file_failed(
            spec_idx,
            received,
            state.clone(),
        );
        if over {
            take_and_end_session(shared, &session_id, state).await;
        }
        let _ = write_http_response(stream, 500, "Internal Server Error", None, &[]).await;
        return;
    }

    // Check if all files in this session are complete. Taking it out of the
    // session map claims its end: a cancel that got there first stays a cancel.
    let (finished, failed) = {
        let mut sessions = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let all_uploaded =
            session_arc.lock().unwrap_or_else(|e| e.into_inner()).files.iter().all(|f| f.uploaded);
        let claimed = all_uploaded && sessions.remove(&session_id).is_some();
        drop(sessions);
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        // The last one that was still to come, with others that failed before it.
        let failed = guard.settled_failure();
        if claimed {
            let saved = guard.saved_items.clone();
            guard.transfer.done = guard.transfer.total;
            guard.transfer.state = TransferState::Done { saved: saved.clone() };
            let done = Some((
                guard.transfer.clone(),
                guard.peer_name.clone(),
                guard.staging_dir.clone(),
                saved,
                guard.files.len(),
                guard.files.iter().any(|f| f.folder.is_some()),
            ));
            (done, None)
        } else {
            (None, failed)
        }
    };
    if let Some(state) = failed {
        take_and_end_session(shared, &session_id, state).await;
    }

    if let Some((done_transfer, peer_name, staging_dir, saved, file_count, has_folder)) = finished {
        shared.unregister_transfer(&transfer_id);
        // Lets the session's watcher go; the session is no longer in the map.
        cancel.cancel();
        let dir = staging_dir.clone();
        let _ = tokio::task::spawn_blocking(move || crate::transfer::remove_incoming_staging(&dir)).await;
        let detail = if has_folder {
            match file_count {
                1 => "Folder · 1 file (LocalSend)".into(),
                n => format!("Folder · {n} files (LocalSend)"),
            }
        } else {
            match file_count {
                1 => "File (LocalSend)".into(),
                n => format!("{n} files (LocalSend)"),
            }
        };
        let target = saved.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
        let _ = shared.record_timeline(NewTimelineEntry {
            kind: TimelineKind::File,
            device_id: done_transfer.device,
            device_name: peer_name,
            incoming: true,
            timestamp: crate::now_unix(),
            title: transfer_timeline_title(&done_transfer.names),
            detail,
            target,
            size_bytes: done_transfer.total,
            duration_secs: 0,
            ref_id: Some(done_transfer.id.clone()),
        });
        shared.emit(NodeEvent::Transfer(done_transfer));
    }

    let _ = write_http_response(stream, 200, "OK", None, &[]).await;
}

/// Ends the session `session_id` as `state`, unless something else ended it already:
/// whoever takes it out of the map does.
async fn take_and_end_session(shared: &Arc<Shared>, session_id: &str, state: TransferState) {
    let taken = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(session_id);
    if let Some(session) = taken {
        let shared = shared.clone();
        let _ = tokio::task::spawn_blocking(move || end_session(&shared, &session, state)).await;
    }
}

async fn finalize_uploaded_file(
    shared: &Arc<Shared>,
    session_arc: &Arc<Mutex<UploadSession>>,
    spec_idx: usize,
) -> std::io::Result<()> {
    let session_arc = session_arc.clone();
    let shared = shared.clone();
    tokio::task::spawn_blocking(move || {
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        let downloads_dir = shared.folder_to_save_in(guard.downloads_dir.clone());
        if downloads_dir != guard.downloads_dir {
            // The folder the user picked is gone, with what this session saved in it.
            let gone = std::mem::replace(&mut guard.downloads_dir, downloads_dir.clone());
            guard.folder_roots.clear();
            guard.saved_items.retain(|saved| !saved.starts_with(&gone));
        }
        fs::create_dir_all(&downloads_dir)?;
        // Cancelled meanwhile: nothing more is saved. Looked at again once the file is
        // in place, under the same lock that ending the session takes.
        if guard.cancel.is_cancelled() {
            return Err(std::io::Error::new(ErrorKind::Interrupted, "the transfer was cancelled"));
        }
        let folder = guard.files[spec_idx].folder.clone();
        let safe_name = guard.files[spec_idx].safe_name.clone();
        let part_path = guard.files[spec_idx].part_path.clone();

        let target_dir = match folder.as_deref() {
            None => downloads_dir.clone(),
            Some(f) => {
                let mut segments = f.split('/').map(storable_name);
                let top = segments.next().unwrap_or_else(|| "Folder".into());
                let mut at = match guard.folder_roots.get(&top) {
                    Some(existing) => existing.clone(),
                    None => {
                        // Saves finishing at once could pick the same free name.
                        let _saving = crate::transfer::saving();
                        let (root, ()) = at_free_name(&downloads_dir, &top, |root| {
                            fs::create_dir(root)?;
                            Ok(())
                        })?;
                        guard.folder_roots.insert(top, root.clone());
                        guard.saved_items.push(root.clone());
                        root
                    }
                };
                at.extend(segments);
                fs::create_dir_all(&at)?;
                at
            }
        };

        // Not while this session is locked: a copy to another volume takes a while.
        drop(guard);
        // Android says that the phone is full only here (see `transfer::staging`).
        if cfg!(target_os = "android") {
            fs::File::open(&part_path)?.sync_all()?;
        }
        let dest = crate::transfer::put_under_free_name(&target_dir, &storable_name(&safe_name), &part_path)?;
        crate::transfer::mark_from_elsewhere(&dest);
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        if guard.cancel.is_cancelled() {
            let _ = fs::remove_file(&dest);
            return Err(std::io::Error::new(ErrorKind::Interrupted, "the transfer was cancelled"));
        }
        if folder.is_none() {
            guard.saved_items.push(dest);
        }
        guard.files[spec_idx].uploaded = true;
        guard.files[spec_idx].uploading = false;
        Ok(())
    })
    .await
    .map_err(std::io::Error::other)?
}

async fn handle_cancel(
    shared: &Arc<Shared>,
    stream: &mut ServerStream,
    query: &str,
    remote_addr: SocketAddr,
) {
    let params = parse_query(query);
    let removed = params.get("sessionId").and_then(|session_id| {
        let mut sessions = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner());
        // Only the sender cancels its session. Anyone else gets the same
        // answer, so it doesn't learn which sessions exist.
        let from_sender = sessions
            .get(session_id)
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).is_from_sender(remote_addr.ip()));
        if from_sender { sessions.remove(session_id) } else { None }
    });
    if let Some(session_arc) = removed {
        let shared_ref = shared.clone();
        let _ = tokio::task::spawn_blocking(move || {
            end_session(&shared_ref, &session_arc, TransferState::Cancelled)
        })
        .await;
    }
    let _ = write_http_response(stream, 200, "OK", None, &[]).await;
}
