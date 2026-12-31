// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Takes connections on one of the share's addresses until the link ends;
/// the listener closes when it returns. `slots` is shared by all of them.
pub(super) async fn accept_loop(inner: Arc<Inner>, listener: TcpListener, slots: Arc<Semaphore>) {
    loop {
        let permit = tokio::select! {
            _ = inner.closed.cancelled() => return,
            permit = slots.clone().acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => return,
            },
        };
        let accepted = tokio::select! {
            _ = inner.closed.cancelled() => return,
            accepted = listener.accept() => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(_) => {
                // Out of sockets or the like: don't spin while it lasts.
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if !inner.admits(peer.ip()) {
            continue;
        }
        // One device can't take every place, whether or not it has the link.
        let source = inner.sources.try_take(peer.ip(), MAX_CONNECTIONS_PER_SOURCE, MAX_CONNECTIONS);
        let Some(source) = source else { continue };
        let _ = stream.set_nodelay(true);
        let inner = inner.clone();
        tokio::spawn(async move {
            serve_until_stopped(inner, stream, peer.ip()).await;
            drop((permit, source));
        });
    }
}

/// Serves one connection, cut off when the share is stopped. Dropping the
/// transfer halfway removes a partial upload ([`Partial`]).
pub(super) async fn serve_until_stopped(inner: Arc<Inner>, stream: TcpStream, peer: IpAddr) {
    let stop = inner.stop.clone();
    tokio::select! {
        _ = stop.cancelled() => {}
        _ = serve(&inner, stream, peer) => {}
    }
}

/// A request's line and headers, and any body bytes read with them.
#[derive(Debug)]
pub(super) struct Head {
    pub(super) method: String,
    pub(super) target: String,
    pub(super) headers: HashMap<String, String>,
    pub(super) rest: Vec<u8>,
}

pub(super) async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> std::io::Result<Option<Head>> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return Ok(None);
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let text = String::from_utf8_lossy(&buf[..end]);
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split_whitespace();
    let method = first.next().unwrap_or_default().to_owned();
    let target = first.next().unwrap_or_default().to_owned();
    if method.is_empty() || !target.starts_with('/') {
        return Ok(None);
    }
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    Ok(Some(Head { method, target, headers, rest: buf[end + 4..].to_vec() }))
}

/// What a request asks for.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Route {
    Page,
    /// The link without its last slash: the page's relative links need it.
    AddSlash,
    List,
    File(u32),
    Upload(String),
    NotFound,
    BadMethod,
}

pub(super) fn route(token: &str, method: &str, target: &str) -> Route {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let Some(rest) = path.strip_prefix('/') else { return Route::NotFound };
    let (given, rest) = rest.split_once('/').map_or((rest, None), |(t, r)| (t, Some(r)));
    if !same_token(given, token) {
        return Route::NotFound;
    }
    let read = matches!(method, "GET" | "HEAD");
    let found = match rest {
        None => Route::AddSlash,
        Some("") => Route::Page,
        Some("list") => Route::List,
        Some("upload") => {
            let name = url::form_urlencoded::parse(query.as_bytes())
                .find(|(k, _)| k == "name")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            return if method == "PUT" { Route::Upload(name) } else { Route::BadMethod };
        }
        Some(file) => match file.strip_prefix("f/").and_then(|id| id.parse::<u32>().ok()) {
            Some(id) => Route::File(id),
            None => return Route::NotFound,
        },
    };
    if read { found } else { Route::BadMethod }
}

/// Compares the token in constant time, so timing doesn't give it away.
fn same_token(given: &str, token: &str) -> bool {
    let (a, b) = (given.as_bytes(), token.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub(super) async fn serve(inner: &Inner, mut stream: TcpStream, peer: IpAddr) {
    let Ok(Ok(Some(head))) = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut stream)).await else {
        return;
    };
    let head_only = head.method == "HEAD";
    let _ = match route(&inner.token, &head.method, &head.target) {
        Route::Page => {
            let page = PAGE.as_bytes();
            respond(
                &mut stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                &[("Content-Security-Policy", CSP.as_str())],
                page,
                head_only,
            )
            .await
        }
        Route::AddSlash => {
            let location = format!("/{}/", inner.token);
            respond(
                &mut stream,
                301,
                "Moved Permanently",
                "text/plain",
                &[("Location", location.as_str())],
                b"",
                head_only,
            )
            .await
        }
        Route::List => {
            let body = list_json(inner).to_string();
            respond(&mut stream, 200, "OK", "application/json", &[], body.as_bytes(), head_only).await
        }
        Route::File(id) => match inner.file(id) {
            Some(file) if file.kind == OfferedKind::File => {
                send_file(inner, &mut stream, peer, &file, &head, head_only).await
            }
            Some(folder) if matches!(folder.kind, OfferedKind::Folder { .. }) => {
                send_folder(inner, &mut stream, peer, &folder, head_only).await
            }
            // Text is on the page itself.
            _ => respond(&mut stream, 404, "Not Found", "text/plain", &[], b"", head_only).await,
        },
        Route::Upload(name) => receive_file(inner, &mut stream, peer, &head, &name).await,
        Route::NotFound => respond(&mut stream, 404, "Not Found", "text/plain", &[], b"", head_only).await,
        Route::BadMethod => {
            respond(&mut stream, 405, "Method Not Allowed", "text/plain", &[], b"", head_only).await
        }
    };
    let _ = tokio::time::timeout(STALL_TIMEOUT, stream.shutdown()).await;
}

/// The page runs only its own inline script, named by its hash, and talks
/// only to this device.
pub(super) static CSP: LazyLock<String> = LazyLock::new(|| {
    format!(
        "default-src 'none'; script-src 'sha256-{}'; style-src 'unsafe-inline'; connect-src 'self'; \
         img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        script_hash(PAGE)
    )
});

/// The base64 SHA-256 of the page's one inline script, as CSP wants it: the
/// exact text between `<script>` and `</script>`.
pub(super) fn script_hash(page: &str) -> String {
    use sha2::Digest;
    let script = page
        .split_once("<script>")
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map_or("", |(script, _)| script);
    data_encoding::BASE64.encode(&sha2::Sha256::digest(script.as_bytes()))
}

fn list_json(inner: &Inner) -> serde_json::Value {
    let state = inner.lock();
    let mut files = Vec::new();
    let mut texts = Vec::new();
    for f in &state.files {
        match &f.kind {
            OfferedKind::File | OfferedKind::Folder { .. } => files.push(json!({
                "id": f.id,
                "name": f.name,
                "size": f.size,
                "folder": f.kind != OfferedKind::File,
            })),
            OfferedKind::Text(text) => texts.push(json!({ "id": f.id, "text": text })),
        }
    }
    json!({
        "text": inner.text,
        "files": files,
        "texts": texts,
        "upload": inner.receive_dir.is_some(),
    })
}

async fn respond<S: AsyncWrite + Unpin>(
    stream: &mut S,
    code: u16,
    reason: &str,
    content_type: &str,
    extra: &[(&str, &str)],
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let head = response_head(code, reason, content_type, body.len() as u64, extra);
    tokio::time::timeout(STALL_TIMEOUT, async {
        stream.write_all(head.as_bytes()).await?;
        if !head_only {
            stream.write_all(body).await?;
        }
        stream.flush().await
    })
    .await
    .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))?
}

fn response_head(code: u16, reason: &str, content_type: &str, length: u64, extra: &[(&str, &str)]) -> String {
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         X-Frame-Options: DENY\r\nConnection: close\r\n"
    );
    for (name, value) in extra {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head
}

/// `attachment` with the name for every browser: an ASCII stand-in, and the
/// real name encoded as RFC 6266 / 5987 says.
pub(super) fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| if (c.is_ascii_graphic() && c != '"' && c != '\\') || c == ' ' { c } else { '_' })
        .collect();
    let mut encoded = String::with_capacity(name.len() * 3);
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

async fn send_file(
    inner: &Inner,
    stream: &mut TcpStream,
    peer: IpAddr,
    file: &OfferedFile,
    request: &Head,
    head_only: bool,
) -> std::io::Result<()> {
    let opened = File::open(&file.path).await;
    let meta = match &opened {
        Ok(f) => f.metadata().await.ok(),
        Err(_) => None,
    };
    let (Ok(mut source), Some(meta)) = (opened, meta) else {
        return respond(stream, 410, "Gone", "text/plain", &[], b"", head_only).await;
    };
    let whole = meta.len();
    let disposition = content_disposition(&file.name);
    // What a browser needs to go on with a download that was cut off.
    let etag = etag(&meta);
    let from = resume_at(&request.headers, whole, &etag).unwrap_or(0);
    let size = whole - from;
    let range = format!("bytes {from}-{}/{whole}", whole.saturating_sub(1));
    let mut extra = vec![
        ("Content-Disposition", disposition.as_str()),
        ("Accept-Ranges", "bytes"),
        ("ETag", etag.as_str()),
    ];
    let (code, reason) = if from > 0 {
        extra.push(("Content-Range", range.as_str()));
        tokio::io::AsyncSeekExt::seek(&mut source, std::io::SeekFrom::Start(from)).await?;
        (206, "Partial Content")
    } else {
        (200, "OK")
    };
    let head = response_head(code, reason, "application/octet-stream", size, &extra);
    tokio::time::timeout(STALL_TIMEOUT, stream.write_all(head.as_bytes()))
        .await
        .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
    if head_only {
        return Ok(());
    }
    let id = inner.begin(Way::ToBrowser, &file.name, peer, size);
    let sent = copy_counted(&mut source, stream, size, |done| inner.progress(id, done)).await;
    let ok = sent.is_ok();
    inner.finish(id, ok, None);
    sent
}

/// What tells this version of a file from another: its size and when it was changed.
fn etag(meta: &std::fs::Metadata) -> String {
    let changed = meta.modified().ok().and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
    format!("\"{:x}-{:x}\"", meta.len(), changed.unwrap_or_default().as_nanos())
}

/// Where a download goes on (`Range: bytes=<from>-`), if the browser has the first part of
/// this very version of the file. Any other range gets the whole file, as HTTP allows.
pub(super) fn resume_at(headers: &HashMap<String, String>, size: u64, etag: &str) -> Option<u64> {
    let from = headers.get("range")?.strip_prefix("bytes=")?.strip_suffix('-')?.trim().parse::<u64>().ok()?;
    let same = headers.get("if-range").is_none_or(|had| had == etag);
    (same && from > 0 && from < size).then_some(from)
}

/// Sends a folder as one ZIP file, laid out first so its length is known.
async fn send_folder(
    inner: &Inner,
    stream: &mut TcpStream,
    peer: IpAddr,
    folder: &OfferedFile,
    head_only: bool,
) -> std::io::Result<()> {
    let plan = match inner.zip_plan(&folder.path, zip_top(&folder.name)).await {
        Ok(plan) => plan,
        Err(zip::PlanError::Gone) => {
            return respond(stream, 410, "Gone", "text/plain", &[], b"", head_only).await;
        }
        Err(zip::PlanError::TooMany) => {
            return respond(stream, 413, "Content Too Large", "text/plain", &[], b"", head_only).await;
        }
    };
    let disposition = content_disposition(&folder.name);
    let head = response_head(
        200,
        "OK",
        "application/zip",
        plan.len,
        &[("Content-Disposition", disposition.as_str())],
    );
    tokio::time::timeout(STALL_TIMEOUT, stream.write_all(head.as_bytes()))
        .await
        .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
    if head_only {
        return Ok(());
    }
    let id = inner.begin(Way::ToBrowser, &folder.name, peer, plan.len);
    let mut out = tokio::io::BufWriter::with_capacity(64 * 1024, &mut *stream);
    let sent = zip::send(&plan, &mut out, |done| inner.progress(id, done)).await;
    inner.finish(id, sent.is_ok(), None);
    sent
}

/// Copies exactly `len` bytes, giving up if either side stalls; reports the
/// running count after every chunk.
pub(super) async fn copy_counted<R, W>(
    from: &mut R,
    to: &mut W,
    len: u64,
    on_progress: impl FnMut(u64),
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    copy_inspected(from, to, len, |_| {}, on_progress).await
}

/// [`copy_counted`], showing `inspect` each chunk on its way.
pub(super) async fn copy_inspected<R, W>(
    from: &mut R,
    to: &mut W,
    len: u64,
    mut inspect: impl FnMut(&[u8]),
    mut on_progress: impl FnMut(u64),
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    while done < len {
        let want = (len - done).min(CHUNK as u64) as usize;
        let n = tokio::time::timeout(STALL_TIMEOUT, from.read(&mut buf[..want]))
            .await
            .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        inspect(&buf[..n]);
        tokio::time::timeout(STALL_TIMEOUT, to.write_all(&buf[..n]))
            .await
            .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))??;
        done += n as u64;
        on_progress(done);
    }
    tokio::time::timeout(STALL_TIMEOUT, to.flush())
        .await
        .map_err(|_| std::io::Error::from(ErrorKind::TimedOut))?
}

/// Whether a request's `Origin`, when it has one, is the page itself: other
/// sites a visitor has open can't send files here.
pub(super) fn same_origin(headers: &HashMap<String, String>) -> bool {
    match (headers.get("origin"), headers.get("host")) {
        (None, _) => true,
        (Some(origin), Some(host)) => origin.strip_prefix("http://") == Some(host.as_str()),
        (Some(_), None) => false,
    }
}

/// Turns an upload away. Its body is read and dropped for a moment: closed with unread
/// bytes, the system resets the connection, and the browser reports a network error
/// instead of this answer.
async fn refuse(stream: &mut TcpStream, code: u16, reason: &str) -> std::io::Result<()> {
    respond(stream, code, reason, "text/plain", &[], b"", false).await?;
    drop_unread(stream).await;
    Ok(())
}

/// Ends the sending side, then reads what the other side still sends, for up to a second
/// or [`DROPPED_BYTES`].
pub(crate) async fn drop_unread<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) {
    let _ = stream.shutdown().await;
    let _ = tokio::time::timeout(Duration::from_secs(1), async {
        let mut buf = vec![0u8; 64 * 1024];
        let mut left = DROPPED_BYTES;
        while left > 0 {
            match stream.read(&mut buf).await {
                Ok(n) if n > 0 => left = left.saturating_sub(n),
                _ => return,
            }
        }
    })
    .await;
}

/// The most [`drop_unread`] reads.
const DROPPED_BYTES: usize = 16 * 1024 * 1024;

async fn receive_file(
    inner: &Inner,
    stream: &mut TcpStream,
    peer: IpAddr,
    head: &Head,
    name: &str,
) -> std::io::Result<()> {
    let Some(dir) = inner.receive_dir.clone() else {
        return refuse(stream, 403, "Forbidden").await;
    };
    if !same_origin(&head.headers) {
        return refuse(stream, 403, "Forbidden").await;
    }
    if head.headers.contains_key("transfer-encoding") {
        return refuse(stream, 411, "Length Required").await;
    }
    let Some(len) = head.headers.get("content-length").and_then(|v| v.parse::<u64>().ok()) else {
        return refuse(stream, 411, "Length Required").await;
    };
    let reservation = match inner.reserve(&dir, len).await {
        Ok(reservation) => reservation,
        Err(Refused::TooBig) => {
            return refuse(stream, 413, "Content Too Large").await;
        }
        Err(Refused::NoRoom) => {
            return refuse(stream, 507, "Insufficient Storage").await;
        }
    };
    let name = storable_name(&safe_file_name(name));
    let id = inner.begin(Way::FromBrowser, &name, peer, len);
    let saved = receive_into(inner, stream, &head.rest, len, &dir, &name, id).await;
    let ok = saved.is_ok();
    match &saved {
        Ok(_) => reservation.keep(),
        Err(e) => tracing::info!(error = %e, "a file sent through the QR code link didn't arrive"),
    }
    inner.finish(id, ok, saved.ok());
    if ok {
        respond(stream, 200, "OK", "application/json", &[], b"{\"ok\":true}", false).await
    } else {
        respond(stream, 500, "Internal Server Error", "application/json", &[], b"{\"ok\":false}", false).await
    }
}

/// Writes the body to a file in the staging folder, then saves it under its
/// own name the way received files are (a free name, marked as from
/// elsewhere). The partial file is removed if anything goes wrong.
async fn receive_into(
    inner: &Inner,
    stream: &mut TcpStream,
    already: &[u8],
    len: u64,
    dir: &Path,
    name: &str,
    id: u64,
) -> std::io::Result<PathBuf> {
    let staging_dir = inner.staging_dir.clone();
    let file_name = format!("{}.part", data_encoding::HEXLOWER.encode(&rand::random::<[u8; 8]>()));
    let (part_path, std_out) =
        tokio::task::spawn_blocking(move || create_web_share_part(&staging_dir, &file_name))
            .await
            .map_err(|e| std::io::Error::other(e.to_string()))??;
    let mut partial = Partial(Some(part_path));
    let mut out = File::from_std(std_out);
    let write_res: std::io::Result<()> = async {
        let first = &already[..already.len().min(usize::try_from(len).unwrap_or(usize::MAX))];
        out.write_all(first).await?;
        let done = first.len() as u64;
        inner.progress(id, done);
        copy_counted(stream, &mut out, len - done, |more| inner.progress(id, done + more)).await?;
        out.sync_all().await
    }
    .await;
    drop(out);
    if let Err(e) = write_res {
        if let Some(path) = partial.0.take() {
            let _ = tokio::task::spawn_blocking(move || cleanup_partial_blocking(&path)).await;
        }
        return Err(e);
    }
    let from = partial.0.take().unwrap_or_default();
    let (dir, name) = (dir.to_path_buf(), name.to_owned());
    tokio::task::spawn_blocking(move || {
        let res = save_received(&dir, &name, &from);
        if res.is_err() {
            let _ = std::fs::remove_file(&from);
        }
        if let Some(parent) = from.parent() {
            remove_empty_staging_sub_dir(parent);
        }
        res
    })
    .await
    .map_err(|e| std::io::Error::other(e.to_string()))?
}

fn cleanup_partial_blocking(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(parent) = path.parent() {
        remove_empty_staging_sub_dir(parent);
    }
}

/// A file being received, removed if the upload task is cancelled mid-flight.
/// Normal completion and I/O errors take ownership and clean up on a blocking
/// thread so Tokio worker threads never block on staging locks.
struct Partial(Option<PathBuf>);

impl Drop for Partial {
    fn drop(&mut self) {
        let Some(path) = self.0.take() else { return };
        let _ = std::fs::remove_file(&path);
        if let Some(parent) = path.parent().map(Path::to_path_buf) {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn_blocking(move || remove_empty_staging_sub_dir(&parent));
            } else {
                crate::threads::spawn("share-cleanup", move || remove_empty_staging_sub_dir(&parent));
            }
        }
    }
}
