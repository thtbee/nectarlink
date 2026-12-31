// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Client (Outgoing file transfer to a LocalSendPeer) ----

enum OutgoingLocalSendSource {
    Path(PathBuf),
    File(tokio::fs::File),
    Uri(String),
}

struct OutgoingLocalSendFile {
    file_id: String,
    file_name: String,
    folder: Option<String>,
    size: u64,
    source: OutgoingLocalSendSource,
}

pub(crate) async fn send_files(
    shared: &Arc<Shared>,
    peer_id: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    let Some(peer) = shared.localsend.peer(&peer_id) else {
        return Err(Error::NotPaired);
    };
    if !shared.localsend.may_send_to(&peer) {
        return Err(Error::Unencrypted);
    }
    let mut opened = Vec::with_capacity(files.len());
    let mut source_targets: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut total_bytes: u64 = 0;

    for (idx, file) in files.into_iter().enumerate() {
        let (size, source) = match file.source {
            FileSource::Path(path) => {
                let target = outgoing_target_path(&path, file.folder.as_deref());
                if !source_targets.contains(&target) {
                    source_targets.push(target);
                }
                let path_for_meta = path.clone();
                let size = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
                    let f = std::fs::File::open(&path_for_meta)?;
                    Ok(f.metadata()?.len())
                })
                .await
                .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::Path(path))
            }
            FileSource::Resolved(path) => {
                let (handle, size) =
                    tokio::task::spawn_blocking(move || -> std::io::Result<(std::fs::File, u64)> {
                        let file = crate::transfer::own_file::open_resolved(&path)?;
                        let len = file.metadata()?.len();
                        Ok((file, len))
                    })
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::File(tokio::fs::File::from_std(handle)))
            }
            FileSource::File(handle) => {
                let (handle, size) =
                    tokio::task::spawn_blocking(move || -> std::io::Result<(std::fs::File, u64)> {
                        let len = handle.metadata()?.len();
                        Ok((handle, len))
                    })
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::File(tokio::fs::File::from_std(handle)))
            }
            FileSource::Uri(uri) => {
                if file.folder.is_none() && !source_targets.contains(&uri) {
                    source_targets.push(uri.clone());
                }
                let platform = shared.platform.clone();
                let uri_for_meta = uri.clone();
                let size = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
                    let f = platform
                        .open_uri(&uri_for_meta)
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
                    Ok(f.metadata()?.len())
                })
                .await
                .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::Uri(uri))
            }
        };
        let clean_name = safe_file_name(&file.name);
        let wire_name = match file.folder.as_deref() {
            Some(folder) => {
                let top = folder.split('/').next().unwrap_or(folder);
                if !names.iter().any(|n| n == top) {
                    names.push(top.to_owned());
                }
                format!("{folder}/{clean_name}")
            }
            None => {
                names.push(clean_name.clone());
                clean_name.clone()
            }
        };
        total_bytes = total_bytes.saturating_add(size);
        opened.push(OutgoingLocalSendFile {
            file_id: format!("f_{idx}"),
            file_name: wire_name,
            folder: file.folder,
            size,
            source,
        });
    }

    let transfer_id = format!("ls_{}", random_token());
    let transfer = Transfer {
        id: transfer_id.clone(),
        device: peer_id,
        direction: Direction::Outgoing,
        names,
        files: opened.len(),
        total: total_bytes,
        done: 0,
        reading: None,
        state: TransferState::Waiting,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };

    let cancel = CancellationToken::new();
    shared.register_transfer(&transfer_id, cancel.clone());
    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let shared_clone = shared.clone();
    tokio::spawn(async move {
        let has_folder = opened.iter().any(|f| f.folder.is_some());
        let file_count = opened.len();
        let tl_target = source_targets.join("\n");
        let outcome = run_outgoing_transfer(&shared_clone, &peer, opened, &transfer, &cancel).await;
        let mut final_transfer = transfer;
        match outcome {
            Ok(sent) => {
                // The receiver may take only some of the files.
                final_transfer.total = sent.bytes;
                final_transfer.done = sent.bytes;
                final_transfer.state = TransferState::Done { saved: Vec::new() };
                let detail = if sent.files < file_count {
                    format!("Partly sent · {} of {file_count} files (LocalSend)", sent.files)
                } else if has_folder {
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
                let _ = shared_clone.record_timeline(NewTimelineEntry {
                    kind: TimelineKind::File,
                    device_id: peer.id,
                    device_name: peer.alias.clone(),
                    incoming: false,
                    timestamp: crate::now_unix(),
                    title: transfer_timeline_title(&final_transfer.names),
                    detail,
                    target: tl_target,
                    size_bytes: final_transfer.total,
                    duration_secs: 0,
                    ref_id: Some(final_transfer.id.clone()),
                });
            }
            Err(state) => {
                // It may have gone (its LocalSend app closed): if it doesn't
                // answer now either, it drops off the list.
                if state == TransferState::Failed(TransferFailure::Unreachable) {
                    shared_clone.localsend.recheck_peer(&shared_clone, peer.id);
                }
                final_transfer.state = state;
            }
        }
        shared_clone.emit(NodeEvent::Transfer(final_transfer.clone()));
        shared_clone.unregister_transfer(&final_transfer.id);
    });

    Ok(transfer_id)
}

async fn run_outgoing_transfer(
    shared: &Arc<Shared>,
    peer: &LocalSendPeer,
    files: Vec<OutgoingLocalSendFile>,
    initial_transfer: &Transfer,
    cancel: &CancellationToken,
) -> std::result::Result<Sent, TransferState> {
    let use_tls = !peer.protocol.eq_ignore_ascii_case("http");
    let mut files_map = HashMap::with_capacity(files.len());
    for f in &files {
        files_map.insert(
            f.file_id.clone(),
            FileDto {
                id: f.file_id.clone(),
                file_name: f.file_name.clone(),
                size: f.size,
                file_type: guess_mime(&f.file_name).into(),
                sha256: None,
                preview: None,
            },
        );
    }
    let prepare_req = PrepareUploadRequestDto { info: build_our_info_dto(shared), files: files_map };
    let prepare_body = serde_json::to_vec(&prepare_req)
        .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;

    let mut prep_stream = tokio::select! {
        _ = cancel.cancelled() => return Err(TransferState::Cancelled),
        res = connect_peer_stream(shared, &peer.ip, peer.port, use_tls, Some(&peer.fingerprint)) => {
            res.map_err(|_| TransferState::Failed(TransferFailure::Unreachable))?
        }
    };

    let host_header = format!("{}:{}", peer.ip, peer.port);
    if write_http_request(
        &mut prep_stream,
        "POST",
        "/api/localsend/v2/prepare-upload",
        &host_header,
        Some("application/json"),
        &prepare_body,
    )
    .await
    .is_err()
    {
        return Err(TransferState::Failed(TransferFailure::Unreachable));
    }

    let prep_resp = tokio::select! {
        _ = cancel.cancelled() => return Err(TransferState::Cancelled),
        res = tokio::time::timeout(APPROVAL_TIMEOUT, read_http_response(&mut prep_stream)) => {
            match res {
                Ok(Ok(r)) => r,
                _ => return Err(TransferState::Failed(TransferFailure::Denied)),
            }
        }
    };
    drop(prep_stream);

    if prep_resp.status == 204 {
        // It has all of it already.
        return Ok(Sent { files: files.len(), bytes: initial_transfer.total });
    }
    if prep_resp.status == 403 || prep_resp.status == 401 {
        return Err(TransferState::Failed(TransferFailure::Denied));
    }
    if !(200..300).contains(&prep_resp.status) {
        return Err(TransferState::Failed(TransferFailure::Other(format!(
            "LocalSend prepare-upload status {}",
            prep_resp.status
        ))));
    }

    let prep: PrepareUploadResponseDto = serde_json::from_slice(&prep_resp.body).map_err(|_| {
        TransferState::Failed(TransferFailure::Other("invalid prepare-upload response".into()))
    })?;

    if prep.files.is_empty() {
        return Err(TransferState::Failed(TransferFailure::Denied));
    }
    let result = tokio::select! {
        _ = cancel.cancelled() => Err(TransferState::Cancelled),
        res = upload_files(shared, peer, use_tls, files, &prep, initial_transfer) => res,
    };
    if result.is_err() {
        // Its LocalSend would go on "receiving", and refuse everyone else until then.
        let told = send_cancel_request(shared, peer, use_tls, &prep.session_id);
        let _ = tokio::time::timeout(CONNECT_TIMEOUT, told).await;
    }
    result
}

/// What went out in a transfer that ended well.
struct Sent {
    files: usize,
    bytes: u64,
}

/// Uploads each of `files` the receiver took (`prep`), one after another.
async fn upload_files(
    shared: &Arc<Shared>,
    peer: &LocalSendPeer,
    use_tls: bool,
    mut files: Vec<OutgoingLocalSendFile>,
    prep: &PrepareUploadResponseDto,
    initial_transfer: &Transfer,
) -> std::result::Result<Sent, TransferState> {
    let host_header = format!("{}:{}", peer.ip, peer.port);
    let stalled = |what: &str| TransferState::Failed(TransferFailure::Other(what.to_owned()));
    let mut sent = Sent { files: 0, bytes: 0 };
    let mut progress_transfer = initial_transfer.clone();
    progress_transfer.state = TransferState::Running;
    shared.emit(NodeEvent::Transfer(progress_transfer.clone()));
    let mut last_emit = Instant::now();

    for f in &mut files {
        let Some(token) = prep.files.get(&f.file_id) else {
            continue;
        };
        let mut up_stream =
            connect_peer_stream(shared, &peer.ip, peer.port, use_tls, Some(&peer.fingerprint))
                .await
                .map_err(|_| TransferState::Failed(TransferFailure::Unreachable))?;

        let path = format!(
            "/api/localsend/v2/upload?sessionId={}&fileId={}&token={}",
            crate::percent_encode(&prep.session_id),
            crate::percent_encode(&f.file_id),
            crate::percent_encode(token),
        );
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            f.size
        );
        // Each write has a limit too: a receiver that left the network takes nothing more,
        // and TCP gives up on it only after many minutes.
        tokio::time::timeout(IO_TIMEOUT, up_stream.write_all(head.as_bytes()))
            .await
            .map_err(|_| stalled("upload stalled"))?
            .map_err(|_| stalled("upload header write failed"))?;

        let mut opened_path_file;
        let reader: &mut tokio::fs::File = match &mut f.source {
            OutgoingLocalSendSource::Path(path) => {
                opened_path_file = tokio::fs::File::open(path)
                    .await
                    .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
                &mut opened_path_file
            }
            OutgoingLocalSendSource::File(file) => file,
            OutgoingLocalSendSource::Uri(uri) => {
                let platform = shared.platform.clone();
                let uri_owned = uri.clone();
                let std_file = tokio::task::spawn_blocking(move || platform.open_uri(&uri_owned))
                    .await
                    .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?
                    .map_err(|e| TransferState::Failed(TransferFailure::Other(e)))?;
                opened_path_file = tokio::fs::File::from_std(std_file);
                &mut opened_path_file
            }
        };
        let mut remaining = f.size;
        let mut buf = vec![0u8; UPLOAD_CHUNK];
        while remaining > 0 {
            let to_read = UPLOAD_CHUNK.min(remaining as usize);
            let n = reader.read(&mut buf[..to_read]).await.map_err(|e| stalled(&e.to_string()))?;
            if n == 0 {
                return Err(TransferState::Failed(TransferFailure::Other("file ended early".into())));
            }
            tokio::time::timeout(IO_TIMEOUT, up_stream.write_all(&buf[..n]))
                .await
                .map_err(|_| stalled("upload stalled"))?
                .map_err(|_| stalled("upload write failed"))?;
            remaining -= n as u64;
            progress_transfer.done = progress_transfer.done.saturating_add(n as u64);
            if last_emit.elapsed() >= PROGRESS_EVERY {
                last_emit = Instant::now();
                shared.emit(NodeEvent::Transfer(progress_transfer.clone()));
            }
        }
        let _ = tokio::time::timeout(IO_TIMEOUT, up_stream.flush()).await;
        let up_resp = match tokio::time::timeout(IO_TIMEOUT, read_http_response(&mut up_stream)).await {
            Ok(Ok(resp)) => resp,
            _ => return Err(stalled("upload response timed out")),
        };
        if !(200..300).contains(&up_resp.status) {
            return Err(TransferState::Failed(TransferFailure::Other(format!(
                "upload failed with HTTP {}",
                up_resp.status
            ))));
        }
        sent.files += 1;
        sent.bytes = sent.bytes.saturating_add(f.size);
    }

    Ok(sent)
}

async fn send_cancel_request(shared: &Arc<Shared>, peer: &LocalSendPeer, use_tls: bool, session_id: &str) {
    let Ok(mut stream) =
        connect_peer_stream(shared, &peer.ip, peer.port, use_tls, Some(&peer.fingerprint)).await
    else {
        return;
    };
    let path = format!("/api/localsend/v2/cancel?sessionId={}", crate::percent_encode(session_id));
    let _ = write_http_request(&mut stream, "POST", &path, &format!("{}:{}", peer.ip, peer.port), None, &[])
        .await;
}

pub(super) enum ClientStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl ClientStream {
    /// Whether the peer's TLS certificate has this LocalSend fingerprint.
    pub(super) fn has_fingerprint(&self, expected: &str) -> bool {
        self.peer_fingerprint().is_some_and(|fp| fp.eq_ignore_ascii_case(expected.trim()))
    }

    /// The hex SHA-256 of the peer's TLS certificate (its LocalSend fingerprint).
    pub(super) fn peer_fingerprint(&self) -> Option<String> {
        match self {
            ClientStream::Plain(_) => None,
            ClientStream::Tls(s) => {
                s.get_ref().1.peer_certificates()?.first().map(|cert| cert_fingerprint(cert.as_ref()))
            }
        }
    }
}

/// A LocalSend fingerprint: the lowercase hex SHA-256 of a certificate's DER bytes.
pub(super) fn cert_fingerprint(der: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(der))
}

impl AsyncRead for ClientStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ClientStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_flush(cx),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

/// Connects to a LocalSend peer. Over HTTPS, with `expected_fingerprint`, the
/// peer's certificate must have that fingerprint: anyone on the network can
/// announce a known device's fingerprint with their own address.
pub(super) async fn connect_peer_stream(
    shared: &Shared,
    host: &str,
    port: u16,
    use_tls: bool,
    expected_fingerprint: Option<&str>,
) -> Result<ClientStream> {
    let addr = format!("{host}:{port}");
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
        .await
        .map_err(|_| Error::Offline)?
        .map_err(|_| Error::Offline)?;
    if use_tls {
        let connector = TlsConnector::from(shared.localsend.client_tls.clone());
        let Ok(server_name) = ServerName::try_from("localsend.org") else {
            return Err(Error::Internal("invalid server name".into()));
        };
        let tls = tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
            .await
            .map_err(|_| Error::Offline)?
            .map_err(|_| Error::Offline)?;
        let stream = ClientStream::Tls(Box::new(tls));
        if let Some(expected) = expected_fingerprint
            && !stream.has_fingerprint(expected)
        {
            tracing::warn!(%host, port, "LocalSend peer's certificate doesn't match its fingerprint");
            return Err(Error::Offline);
        }
        Ok(stream)
    } else {
        Ok(ClientStream::Plain(tcp))
    }
}
