// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_allowed_host(host: &str, port: u16) -> bool {
    let trimmed = host.trim();
    trimmed == format!("127.0.0.1:{port}") || trimmed.eq_ignore_ascii_case(&format!("localhost:{port}"))
}

enum AuthHostCheck {
    Ok,
    ForbiddenHost,
    Unauthorized,
}

fn check_request_auth_and_host(head: &RequestHead, port: u16, expected_auth: &str) -> AuthHostCheck {
    let Some(host) = head.headers.get("host") else {
        return AuthHostCheck::ForbiddenHost;
    };
    if !is_allowed_host(host, port) {
        return AuthHostCheck::ForbiddenHost;
    }
    let Some(auth) = head.headers.get("authorization") else {
        return AuthHostCheck::Unauthorized;
    };
    if !constant_time_eq(auth.trim().as_bytes(), expected_auth.as_bytes()) {
        return AuthHostCheck::Unauthorized;
    }
    AuthHostCheck::Ok
}

pub(super) fn wake_listener(port: u16) {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(200));
}

pub(super) fn serve_and_mount(listener: TcpListener, mounted: &Arc<MountedDevice>) {
    if mounted.stop.load(Ordering::Acquire) {
        return;
    }
    let port = mounted.port;
    let mount_path = mounted.mount_path.clone();
    let user = mounted.auth_user.clone();
    let pass = mounted.auth_pass.clone();
    let expected_auth = Arc::new(mounted.expected_auth.clone());
    let m_device = mounted.device;
    let m_stop = Arc::clone(&mounted.stop);
    let m_died = Arc::clone(mounted);
    let _ = std::thread::Builder::new().name(format!("storage-mount-{}", m_device.short())).spawn(move || {
        // Give the accept loop a moment to enter accept().
        std::thread::sleep(Duration::from_millis(25));
        if m_stop.load(Ordering::Acquire) {
            return;
        }
        match netfs_mount_webdav(port, &mount_path, &user, &pass) {
            // Quit or turned off while macOS was still at it: nobody else unmounts it.
            Ok(()) if m_stop.load(Ordering::Acquire) => unmount_path(&mount_path),
            Ok(()) => {
                *lock(&m_died.mounted_at) = Some(Instant::now());
                tracing::info!(device = %m_device.short(), port = m_died.port, "mounted phone storage in Finder via WebDAV");
            }
            Err(code) => {
                tracing::warn!(device = %m_device.short(), status = code, "NetFSMountURLSync failed; will retry later");
                *lock(&m_died.died_at) = Some(Instant::now());
            }
        }
    });

    let active_conns = Arc::new(AtomicUsize::new(0));
    let new_conns = Arc::new(AtomicUsize::new(0));
    for incoming in listener.incoming() {
        if mounted.stop.load(Ordering::Acquire) {
            break;
        }
        let Ok(stream) = incoming else {
            // Out of sockets or the like: don't spin while it lasts.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if mounted.stop.load(Ordering::Acquire) {
            break;
        }
        let Some(new_slot) = ConnSlot::try_take(&new_conns, MAX_NEW_CONNECTIONS) else {
            continue;
        };
        let active = Arc::clone(&active_conns);
        let dev = mounted.device;
        let cache = Arc::clone(&mounted.dir_cache);
        let stop = Arc::clone(&mounted.stop);
        let auth = Arc::clone(&expected_auth);
        let _ = std::thread::Builder::new().name(format!("webdav-conn-{}", dev.short())).spawn(move || {
            handle_connection(stream, dev, &cache, &stop, port, &auth, move || {
                let slot = ConnSlot::try_take(&active, MAX_CONNECTIONS);
                drop(new_slot);
                slot
            });
        });
    }
}

pub(super) struct ConnSlot(Arc<AtomicUsize>);

impl ConnSlot {
    pub(super) fn try_take(active: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        let mut current = active.load(Ordering::Acquire);
        loop {
            if current >= limit {
                return None;
            }
            match active.compare_exchange_weak(current, current + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(Self(Arc::clone(active))),
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for ConnSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub(super) fn handle_connection(
    mut stream: TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
    stop: &AtomicBool,
    port: u16,
    expected_auth: &str,
    log_in: impl FnOnce() -> Option<ConnSlot>,
) {
    let _ = stream.set_write_timeout(Some(CONN_IO_TIMEOUT));

    let Ok(read_stream) = stream.try_clone() else { return };
    let mut reader =
        BufReader::new(Incoming { stream: read_stream, login_by: Some(Instant::now() + LOGIN_TIMEOUT) });
    let mut log_in = Some(log_in);
    // The place among the connections that logged in, kept to the end.
    let mut _slot = None;

    while !stop.load(Ordering::Acquire) {
        let Some(head) = read_request_head(&mut reader) else {
            break;
        };
        // Check Host, login, and declared body size on the headers before
        // sending 100 Continue or reading any body bytes.
        match check_request_auth_and_host(&head, port, expected_auth) {
            AuthHostCheck::ForbiddenHost => {
                let _ = send_close_status(&mut stream, "403 Forbidden");
                break;
            }
            AuthHostCheck::Unauthorized => {
                let resp = "HTTP/1.1 401 Unauthorized\r\n\
                            WWW-Authenticate: Basic realm=\"Nectarlink\"\r\n\
                            Content-Length: 0\r\n\
                            Connection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
                break;
            }
            AuthHostCheck::Ok => {}
        }
        if let Some(log_in) = log_in.take() {
            let Some(slot) = log_in() else {
                let _ = send_close_status(&mut stream, "503 Service Unavailable");
                break;
            };
            _slot = Some(slot);
            reader.get_mut().login_by = None;
        }
        if exceeds_body_limit(&head) {
            let _ = send_close_status(&mut stream, "413 Payload Too Large");
            break;
        }
        if head.expect_continue
            && (stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() || stream.flush().is_err())
        {
            break;
        }
        if streams_to_phone(&head) {
            let (keep_alive, rel) = (head.keep_alive, head.rel_path);
            if !handle_put_stream(&mut reader, &mut stream, device, cache, &rel, head.content_length)
                || !keep_alive
            {
                break;
            }
            continue;
        }
        let body = match read_request_body(&mut reader, &head) {
            Ok(body) => body,
            Err(BodyReadError::TooLarge) => {
                let _ = send_close_status(&mut stream, "413 Payload Too Large");
                break;
            }
            Err(BodyReadError::Io) => break,
        };
        let keep_alive = head.keep_alive;
        let req = HttpRequest { method: head.method, rel_path: head.rel_path, headers: head.headers, body };
        if !dispatch_request(&req, &mut stream, device, cache) || !keep_alive {
            break;
        }
    }
}

/// What comes in on a connection. Until it has logged in, all of it together
/// has to come by `login_by`; after that each read has [`CONN_IO_TIMEOUT`].
pub(super) struct Incoming {
    pub(super) stream: TcpStream,
    pub(super) login_by: Option<Instant>,
}

impl Read for Incoming {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let limit = match self.login_by {
            Some(by) => by.saturating_duration_since(Instant::now()),
            None => CONN_IO_TIMEOUT,
        };
        if limit.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(limit))?;
        self.stream.read(buf)
    }
}

/// Whether a request's file goes to the phone as it comes in. One of unknown
/// length has to be here first, and Finder's own files go nowhere.
fn streams_to_phone(head: &RequestHead) -> bool {
    head.method == "PUT"
        && !head.is_chunked
        && head.content_length > 0
        && !head.rel_path.is_empty()
        && !is_finder_metadata(&head.rel_path)
}

pub(super) struct RequestHead {
    method: String,
    rel_path: String,
    pub(super) headers: HashMap<String, String>,
    is_chunked: bool,
    content_length: u64,
    expect_continue: bool,
    keep_alive: bool,
}

pub(super) struct HttpRequest {
    method: String,
    rel_path: String,
    pub(super) headers: HashMap<String, String>,
    pub(super) body: RequestBody,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum BodyReadError {
    TooLarge,
    Io,
}

fn max_body_bytes(method: &str) -> u64 {
    if method == "PUT" { MAX_PUT_BODY_BYTES } else { MAX_CONTROL_BODY_BYTES as u64 }
}

fn exceeds_body_limit(head: &RequestHead) -> bool {
    head.content_length > max_body_bytes(&head.method)
}

pub(super) enum RequestBody {
    Empty,
    Bytes(Vec<u8>),
    File(StageFile),
}

pub(super) struct StageFile {
    path: PathBuf,
    pub(super) file: fs::File,
}

impl StageFile {
    pub(super) fn create() -> std::io::Result<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let dir =
            core_host::try_data_dir().map(|d| d.join("webdav-stage")).unwrap_or_else(std::env::temp_dir);
        fs::create_dir_all(&dir)?;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("put-{}-{id}.tmp", std::process::id()));
        let file = fs::OpenOptions::new().create_new(true).read(true).write(true).open(&path)?;
        Ok(Self { path, file })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for StageFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Reads one line of at most `max_bytes` bytes (including its line ending),
/// returning `Ok(None)` if the line exceeds `max_bytes` or `Ok(Some(0))` on EOF.
fn read_bounded_line(
    reader: &mut BufReader<impl Read>,
    buf: &mut String,
    max_bytes: usize,
) -> std::io::Result<Option<usize>> {
    buf.clear();
    let limit = max_bytes.saturating_add(1) as u64;
    let n = reader.by_ref().take(limit).read_line(buf)?;
    if n > max_bytes {
        return Ok(None);
    }
    Ok(Some(n))
}

pub(super) fn read_request_head(reader: &mut BufReader<impl Read>) -> Option<RequestHead> {
    let mut request_line = String::new();
    let n = read_bounded_line(reader, &mut request_line, MAX_HEADER_BYTES).ok()??;
    if n == 0 {
        return None;
    }
    let request_line = request_line.trim_end_matches(['\r', '\n']);
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let raw_target = parts.next()?;
    let version = parts.next().unwrap_or("HTTP/1.1");

    let mut headers = HashMap::new();
    let mut header_bytes = n;
    loop {
        let mut line = String::new();
        let remaining = MAX_HEADER_BYTES.saturating_sub(header_bytes);
        let read = read_bounded_line(reader, &mut line, remaining).ok()??;
        if read == 0 {
            return None;
        }
        header_bytes += read;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, val)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), val.trim().to_owned());
        }
    }

    let is_chunked =
        headers.get("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let content_length = match headers.get("content-length") {
        Some(v) => v.trim().parse::<u64>().ok()?,
        None => 0,
    };
    let expect_continue = headers.get("expect").is_some_and(|v| v.eq_ignore_ascii_case("100-continue"));

    let conn_hdr = headers.get("connection").map(|s| s.to_ascii_lowercase());
    let keep_alive = if version == "HTTP/1.0" {
        conn_hdr.as_deref() == Some("keep-alive")
    } else {
        conn_hdr.as_deref() != Some("close")
    };

    let rel_path = normalize_uri_path(raw_target)?;
    Some(RequestHead { method, rel_path, headers, is_chunked, content_length, expect_continue, keep_alive })
}

fn read_request_body(
    reader: &mut BufReader<impl Read>,
    head: &RequestHead,
) -> Result<RequestBody, BodyReadError> {
    if head.method == "PUT" {
        if head.is_chunked {
            read_chunked_to_tempfile(reader, MAX_PUT_BODY_BYTES)
        } else if head.content_length > 0 {
            read_exact_to_tempfile(reader, head.content_length, MAX_PUT_BODY_BYTES)
        } else {
            Ok(RequestBody::Empty)
        }
    } else if head.is_chunked {
        let bytes = read_chunked_bytes(reader, MAX_CONTROL_BODY_BYTES)?;
        Ok(RequestBody::Bytes(bytes))
    } else if head.content_length > 0 {
        if head.content_length > MAX_CONTROL_BODY_BYTES as u64 {
            return Err(BodyReadError::TooLarge);
        }
        let len = usize::try_from(head.content_length).map_err(|_| BodyReadError::TooLarge)?;
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).map_err(|_| BodyReadError::Io)?;
        Ok(RequestBody::Bytes(buf))
    } else {
        Ok(RequestBody::Empty)
    }
}

fn read_exact_to_tempfile(
    reader: &mut BufReader<impl Read>,
    len: u64,
    max_len: u64,
) -> Result<RequestBody, BodyReadError> {
    if len > max_len {
        return Err(BodyReadError::TooLarge);
    }
    let mut tmp = StageFile::create().map_err(|_| BodyReadError::Io)?;
    let mut remaining = len;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = reader.read(&mut buf[..want]).map_err(|_| BodyReadError::Io)?;
        if n == 0 {
            return Err(BodyReadError::Io);
        }
        tmp.file.write_all(&buf[..n]).map_err(|_| BodyReadError::Io)?;
        remaining -= n as u64;
    }
    tmp.file.flush().map_err(|_| BodyReadError::Io)?;
    Ok(RequestBody::File(tmp))
}

pub(super) fn read_chunked_bytes(
    reader: &mut BufReader<impl Read>,
    max_len: usize,
) -> Result<Vec<u8>, BodyReadError> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let read = read_bounded_line(reader, &mut size_line, MAX_HEADER_BYTES)
            .map_err(|_| BodyReadError::Io)?
            .ok_or(BodyReadError::TooLarge)?;
        if read == 0 {
            return Err(BodyReadError::Io);
        }
        let hex = size_line.trim().split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex, 16).map_err(|_| BodyReadError::Io)?;
        if chunk_len == 0 {
            // Consume trailing headers/CRLF.
            let mut trailer_bytes = 0usize;
            loop {
                let mut trailer = String::new();
                let remaining = MAX_HEADER_BYTES.saturating_sub(trailer_bytes);
                let read = read_bounded_line(reader, &mut trailer, remaining)
                    .map_err(|_| BodyReadError::Io)?
                    .ok_or(BodyReadError::TooLarge)?;
                if read == 0 || trailer.trim().is_empty() {
                    break;
                }
                trailer_bytes += read;
            }
            break;
        }
        let new_len = out.len().checked_add(chunk_len).ok_or(BodyReadError::TooLarge)?;
        if new_len > max_len {
            return Err(BodyReadError::TooLarge);
        }
        let start = out.len();
        out.resize(new_len, 0);
        reader.read_exact(&mut out[start..]).map_err(|_| BodyReadError::Io)?;
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).map_err(|_| BodyReadError::Io)?;
    }
    Ok(out)
}

pub(super) fn read_chunked_to_tempfile(
    reader: &mut BufReader<impl Read>,
    max_len: u64,
) -> Result<RequestBody, BodyReadError> {
    let mut tmp: Option<StageFile> = None;
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let mut size_line = String::new();
        let read = read_bounded_line(reader, &mut size_line, MAX_HEADER_BYTES)
            .map_err(|_| BodyReadError::Io)?
            .ok_or(BodyReadError::TooLarge)?;
        if read == 0 {
            return Err(BodyReadError::Io);
        }
        let hex = size_line.trim().split(';').next().unwrap_or("").trim();
        let mut remaining = u64::from_str_radix(hex, 16).map_err(|_| BodyReadError::Io)?;
        if remaining == 0 {
            let mut trailer_bytes = 0usize;
            loop {
                let mut trailer = String::new();
                let left = MAX_HEADER_BYTES.saturating_sub(trailer_bytes);
                let read = read_bounded_line(reader, &mut trailer, left)
                    .map_err(|_| BodyReadError::Io)?
                    .ok_or(BodyReadError::TooLarge)?;
                if read == 0 || trailer.trim().is_empty() {
                    break;
                }
                trailer_bytes += read;
            }
            break;
        }
        total = total.checked_add(remaining).ok_or(BodyReadError::TooLarge)?;
        if total > max_len {
            return Err(BodyReadError::TooLarge);
        }
        let stage = match tmp.as_mut() {
            Some(f) => f,
            None => tmp.insert(StageFile::create().map_err(|_| BodyReadError::Io)?),
        };
        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            let n = reader.read(&mut buf[..want]).map_err(|_| BodyReadError::Io)?;
            if n == 0 {
                return Err(BodyReadError::Io);
            }
            stage.file.write_all(&buf[..n]).map_err(|_| BodyReadError::Io)?;
            remaining -= n as u64;
        }
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).map_err(|_| BodyReadError::Io)?;
    }
    match tmp {
        Some(mut stage) => {
            stage.file.flush().map_err(|_| BodyReadError::Io)?;
            Ok(RequestBody::File(stage))
        }
        None => Ok(RequestBody::Empty),
    }
}

fn dispatch_request(
    req: &HttpRequest,
    stream: &mut TcpStream,
    device: DeviceId,
    cache: &Mutex<DirCache>,
) -> bool {
    let rel = req.rel_path.as_str();
    match req.method.as_str() {
        "OPTIONS" => send_options(stream),
        "PROPFIND" => handle_propfind(req, stream, device, cache, rel),
        "GET" | "HEAD" => handle_get_or_head(req, stream, device, cache, rel, req.method == "HEAD"),
        "PUT" => handle_put(req, stream, device, cache, rel),
        "MKCOL" => handle_mkcol(stream, device, cache, rel),
        "DELETE" => handle_delete(stream, device, cache, rel),
        "MOVE" => handle_move(req, stream, device, cache, rel),
        "PROPPATCH" => handle_proppatch(stream, rel),
        "LOCK" => handle_lock(stream, rel),
        "UNLOCK" => send_empty_status(stream, "204 No Content"),
        _ => send_empty_status(stream, "405 Method Not Allowed"),
    }
}

fn send_options(stream: &mut TcpStream) -> bool {
    let resp = "HTTP/1.1 200 OK\r\n\
                DAV: 1, 2\r\n\
                MS-Author-Via: DAV\r\n\
                Allow: OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, MOVE, PROPFIND, PROPPATCH, LOCK, UNLOCK\r\n\
                Content-Length: 0\r\n\r\n";
    stream.write_all(resp.as_bytes()).is_ok()
}

pub(super) fn send_empty_status(stream: &mut TcpStream, status: &str) -> bool {
    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n");
    stream.write_all(resp.as_bytes()).is_ok()
}

fn send_close_status(stream: &mut TcpStream, status: &str) -> bool {
    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(resp.as_bytes()).is_ok()
}

pub(super) fn send_xml_status(
    stream: &mut TcpStream,
    status: &str,
    body: &str,
    extra_headers: &[(&str, &str)],
) -> bool {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).is_ok() && stream.write_all(body.as_bytes()).is_ok()
}
