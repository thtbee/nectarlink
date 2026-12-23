// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Minimal HTTP/1.1 reader/writer ----

pub(super) struct HttpHead {
    pub(super) method: String,
    pub(super) target: String,
    pub(super) content_length: Option<u64>,
    pub(super) chunked: bool,
    pub(super) prefetched_body: Vec<u8>,
    /// Whether a web page made the request, or one for a name that isn't this device's
    /// address: no LocalSend app does either.
    pub(super) from_browser: bool,
}

pub(super) struct HttpResponse {
    pub(super) status: u16,
    pub(super) body: Vec<u8>,
}

pub(super) async fn read_http_head<S: AsyncRead + Unpin>(stream: &mut S) -> std::io::Result<HttpHead> {
    let mut buf = Vec::with_capacity(2048);
    let mut temp = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "HTTP header too large"));
        }
        let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut temp))
            .await
            .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "HTTP header read timed out"))??;
        if n == 0 {
            return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "EOF reading HTTP header"));
        }
        buf.extend_from_slice(&temp[..n]);
    };

    let prefetched_body = buf.split_off(header_end + 4);
    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_str.split("\r\n");
    let first_line = lines.next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_uppercase();
    let target = parts.next().unwrap_or("/").to_owned();

    let mut content_length = None;
    let mut chunked = false;
    let mut from_browser = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k_lower = k.trim().to_ascii_lowercase();
            let v_trim = v.trim();
            if k_lower == "content-length" {
                content_length = v_trim.parse::<u64>().ok();
            } else if k_lower == "transfer-encoding" && v_trim.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if k_lower == "origin" || (k_lower == "host" && !is_address(v_trim)) {
                from_browser = true;
            }
        }
    }

    Ok(HttpHead { method, target, content_length, chunked, prefetched_body, from_browser })
}

/// Whether a `Host` is an IP address or `localhost`, with or without a port.
pub(super) fn is_address(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None if host.parse::<std::net::Ipv6Addr>().is_ok() => host,
        None => host.split(':').next().unwrap_or_default(),
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok()
}

pub(super) async fn read_http_body<S: AsyncRead + Unpin>(
    stream: &mut S,
    head: &HttpHead,
) -> std::io::Result<Vec<u8>> {
    if head.chunked {
        return read_chunked_vec(stream, &head.prefetched_body, MAX_JSON_BODY_BYTES).await;
    }
    let expected_u64 = head.content_length.unwrap_or(0);
    if expected_u64 > MAX_JSON_BODY_BYTES as u64 {
        return Err(std::io::Error::new(ErrorKind::InvalidData, "HTTP JSON body too large"));
    }
    let expected = expected_u64 as usize;
    let mut out = Vec::with_capacity(expected.min(16 * 1024));
    let take_pre = head.prefetched_body.len().min(expected);
    out.extend_from_slice(&head.prefetched_body[..take_pre]);
    while out.len() < expected {
        let mut chunk = vec![0u8; (expected - out.len()).min(16 * 1024)];
        let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "HTTP body read timed out"))??;
        if n == 0 {
            return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF"));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

/// A request's JSON body, which must arrive within [`REQUEST_DEADLINE`].
pub(super) async fn read_request_body<S: AsyncRead + Unpin>(
    stream: &mut S,
    head: &HttpHead,
) -> std::io::Result<Vec<u8>> {
    tokio::time::timeout(REQUEST_DEADLINE, read_http_body(stream, head))
        .await
        .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "HTTP request took too long"))?
}

pub(super) async fn read_chunked_vec<S: AsyncRead + Unpin>(
    stream: &mut S,
    prefetched: &[u8],
    max_bytes: usize,
) -> std::io::Result<Vec<u8>> {
    let mut buf = prefetched.to_vec();
    let mut out = Vec::new();
    loop {
        while find_crlf(&buf).is_none() {
            let mut tmp = [0u8; 4096];
            let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp))
                .await
                .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "chunk header timeout"))??;
            if n == 0 {
                return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF"));
            }
            buf.extend_from_slice(&tmp[..n]);
            if find_crlf(&buf).is_none() && buf.len() > MAX_CHUNK_LINE {
                return Err(std::io::Error::new(ErrorKind::InvalidData, "chunk size line too long"));
            }
        }
        let Some(line_end) = find_crlf(&buf) else {
            break;
        };
        let size_line = String::from_utf8_lossy(&buf[..line_end]);
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let chunk_size = usize::from_str_radix(hex_part, 16)
            .map_err(|_| std::io::Error::new(ErrorKind::InvalidData, "invalid chunk size"))?;
        buf.drain(..line_end + 2);
        if chunk_size == 0 {
            // The empty line that ends the body can come a little later. Left unread, it
            // looks like the sender hanging up to whoever reads next.
            if buf.len() < 2 {
                let mut tmp = [0u8; 2];
                let rest = 2 - buf.len();
                let _ = tokio::time::timeout(BODY_END_WAIT, stream.read_exact(&mut tmp[..rest])).await;
            }
            break;
        }
        if out.len().saturating_add(chunk_size) > max_bytes {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "chunked body too large"));
        }
        while buf.len() < chunk_size + 2 {
            let mut tmp = [0u8; 8192];
            let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp))
                .await
                .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "chunk data timeout"))??;
            if n == 0 {
                return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF"));
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        if &buf[chunk_size..chunk_size + 2] != b"\r\n" {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "invalid chunk trailer"));
        }
        out.extend_from_slice(&buf[..chunk_size]);
        buf.drain(..chunk_size + 2);
    }
    Ok(out)
}

pub(super) fn upload_failed(reason: &str) -> TransferState {
    TransferState::Failed(TransferFailure::Other(reason.into()))
}

/// The lowercase hex SHA-256 of a file.
pub(super) fn sha256_file_hex(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(data_encoding::HEXLOWER.encode(&hasher.finalize()))
}

pub(super) async fn stream_body_to_file<S, F>(
    stream: &mut S,
    head: &HttpHead,
    out: &mut tokio::fs::File,
    expected_size: u64,
    cancel: &CancellationToken,
    mut on_progress: F,
) -> std::result::Result<(), TransferState>
where
    S: AsyncRead + Unpin,
    F: FnMut(u64),
{
    // The body must be exactly the size the sender offered and the user
    // accepted: more could fill the disk, less is a broken file.
    if head.chunked {
        let mut buf = head.prefetched_body.clone();
        let mut scratch = Vec::new();
        let mut written: u64 = 0;
        loop {
            while find_crlf(&buf).is_none() {
                let mut tmp = [0u8; 8192];
                let n = tokio::select! {
                    _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                    r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp)) => {
                        match r {
                            Ok(Ok(n)) => n,
                            _ => return Err(TransferState::Failed(TransferFailure::Other("upload read error".into()))),
                        }
                    }
                };
                if n == 0 {
                    return Err(upload_failed("upload stream ended early"));
                }
                buf.extend_from_slice(&tmp[..n]);
                if find_crlf(&buf).is_none() && buf.len() > MAX_CHUNK_LINE {
                    return Err(upload_failed("chunk size line too long"));
                }
            }
            let Some(line_end) = find_crlf(&buf) else {
                return Err(upload_failed("upload stream ended early"));
            };
            let size_line = String::from_utf8_lossy(&buf[..line_end]).into_owned();
            let hex_part = size_line.split(';').next().unwrap_or("").trim();
            let Ok(chunk_size) = usize::from_str_radix(hex_part, 16) else {
                return Err(TransferState::Failed(TransferFailure::Other("invalid chunk size".into())));
            };
            buf.drain(..line_end + 2);
            if chunk_size == 0 {
                return if written == expected_size {
                    Ok(())
                } else {
                    Err(upload_failed("upload is shorter than offered"))
                };
            }
            if written.saturating_add(chunk_size as u64) > expected_size {
                return Err(upload_failed("upload is larger than offered"));
            }
            written += chunk_size as u64;
            let mut left_in_chunk = chunk_size;
            while left_in_chunk > 0 {
                if !buf.is_empty() {
                    let take = buf.len().min(left_in_chunk);
                    out.write_all(&buf[..take])
                        .await
                        .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
                    buf.drain(..take);
                    left_in_chunk -= take;
                    on_progress(take as u64);
                } else {
                    let want = UPLOAD_CHUNK.min(left_in_chunk);
                    if scratch.len() < want {
                        scratch.resize(want, 0u8);
                    }
                    let n = tokio::select! {
                        _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                        r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut scratch[..want])) => {
                            match r {
                                Ok(Ok(n)) => n,
                                _ => return Err(TransferState::Failed(TransferFailure::Other("upload read error".into()))),
                            }
                        }
                    };
                    if n == 0 {
                        return Err(TransferState::Failed(TransferFailure::Other("unexpected EOF".into())));
                    }
                    out.write_all(&scratch[..n])
                        .await
                        .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
                    left_in_chunk -= n;
                    on_progress(n as u64);
                }
            }
            // Consume trailing \r\n after chunk data.
            while buf.len() < 2 {
                let mut tmp = [0u8; 16];
                let n = tokio::select! {
                    _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                    r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp)) => {
                        match r {
                            Ok(Ok(n)) => n,
                            _ => return Err(TransferState::Failed(TransferFailure::Other("upload read error".into()))),
                        }
                    }
                };
                if n == 0 {
                    return Err(TransferState::Failed(TransferFailure::Other("unexpected EOF".into())));
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            if &buf[..2] != b"\r\n" {
                return Err(TransferState::Failed(TransferFailure::Other("invalid chunk trailer".into())));
            }
            buf.drain(..2);
        }
    } else {
        if head.content_length.is_some_and(|len| len != expected_size) {
            return Err(upload_failed("upload size doesn't match the offer"));
        }
        let mut remaining = expected_size;
        if !head.prefetched_body.is_empty() {
            let take = (head.prefetched_body.len() as u64).min(remaining) as usize;
            out.write_all(&head.prefetched_body[..take])
                .await
                .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
            remaining -= take as u64;
            on_progress(take as u64);
        }
        let mut buf = vec![0u8; UPLOAD_CHUNK];
        while remaining > 0 {
            let max_read = UPLOAD_CHUNK.min(remaining as usize);
            let n = tokio::select! {
                _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut buf[..max_read])) => {
                    match r {
                        Ok(Ok(n)) => n,
                        _ => return Err(TransferState::Failed(TransferFailure::Other("upload stream interrupted".into()))),
                    }
                }
            };
            if n == 0 {
                return Err(TransferState::Failed(TransferFailure::Other(
                    "upload stream ended early".into(),
                )));
            }
            out.write_all(&buf[..n])
                .await
                .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
            remaining -= n as u64;
            on_progress(n as u64);
        }
        Ok(())
    }
}

pub(super) async fn write_http_request<S: AsyncWrite + Unpin>(
    stream: &mut S,
    method: &str,
    path: &str,
    host: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<()> {
    let ct_header = content_type.map(|ct| format!("Content-Type: {ct}\r\n")).unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Nectarlink/0.1\r\n{ct_header}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.map_err(|_| Error::Offline)?;
    if !body.is_empty() {
        stream.write_all(body).await.map_err(|_| Error::Offline)?;
    }
    stream.flush().await.map_err(|_| Error::Offline)?;
    Ok(())
}

pub(super) async fn write_http_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    reason: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> std::io::Result<()> {
    let ct_header = content_type.map(|ct| format!("Content-Type: {ct}\r\n")).unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n{ct_header}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

pub(super) async fn read_http_response<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> std::io::Result<HttpResponse> {
    let head = read_http_head(stream).await?;
    // For HTTP responses, `head.target` holds the status code (e.g. "200" in "HTTP/1.1 200 OK").
    let status = head.target.parse::<u16>().unwrap_or(500);
    let body = read_http_body(stream, &head).await?;
    Ok(HttpResponse { status, body })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Longest chunk-size line accepted (a size in hex, maybe extensions): before an
/// unauthenticated sender could grow it without end, one CRLF-less byte at a time.
const MAX_CHUNK_LINE: usize = 1024;

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

pub(super) fn parse_query(query: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(query.as_bytes()).into_owned().collect()
}

pub(super) fn split_localsend_file_name(raw: &str) -> (Option<String>, String) {
    let normalized = raw.replace('\\', "/");
    let parts: Vec<&str> =
        normalized.split('/').map(str::trim).filter(|s| !s.is_empty() && *s != "." && *s != "..").collect();
    match parts.as_slice() {
        [] => (None, "file".into()),
        [single] => (None, safe_file_name(single)),
        [folders @ .., last] => {
            // As deep and as long as the protocol allows (files::MAX_FOLDER_DEPTH).
            let folder = folders
                .iter()
                .take(files::MAX_FOLDER_DEPTH)
                .map(|s| storable_name(&safe_file_name(s)))
                .collect::<Vec<_>>()
                .join("/");
            (Some(folder), safe_file_name(last))
        }
    }
}

pub(super) fn guess_mime(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".txt") || lower.ends_with(".md") {
        "text/plain"
    } else if lower.ends_with(".mp4") {
        "video/mp4"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else {
        "application/octet-stream"
    }
}

pub(super) fn random_token() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..16).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}
