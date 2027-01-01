// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! HTTPS client for Linux (`win::http` equivalent), used by the auto-updater
//! and metadata checks. Uses `curl` (with `wget` fallback) so system CA
//! certificates and proxy settings are respected without pulling in an extra
//! TLS stack.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use nectarlink_update::download_tries::Tries;

/// Tries in a row without progress before a download gives up.
const ATTEMPTS: u32 = 6;
/// Tries at our own place as long as nothing at all has come from it.
const OWN_SILENT: u32 = 1;

/// Waits between tries; the last one repeats.
const BACKOFF: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
];

/// How long a download waits for an answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);
/// The same for one from GitHub that our own place has too, until something has
/// come: where GitHub is blocked, nothing ever does.
const FIRST_ANSWERS_WITHIN: Duration = Duration::from_secs(20);

fn user_agent() -> String {
    format!("Nectarlink/{} (Linux)", env!("CARGO_PKG_VERSION"))
}

fn validate_https(url: &str) -> Result<(), String> {
    if !url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        return Err("only https".into());
    }
    Ok(())
}

/// Builds the `curl` argument list for fetching `url` with HTTPS-only redirect enforcement.
fn curl_get_args(max_size: &str, ua: &str, url: &str) -> Vec<String> {
    vec![
        "-sSL".into(),
        "-D".into(),
        "/dev/stderr".into(),
        "--proto".into(),
        "=https".into(),
        "--proto-redir".into(),
        "=https".into(),
        "--connect-timeout".into(),
        "30".into(),
        "--max-time".into(),
        "60".into(),
        "--max-filesize".into(),
        max_size.into(),
        "-H".into(),
        "Accept: application/vnd.github+json, application/octet-stream".into(),
        "-A".into(),
        ua.into(),
        "--".into(),
        url.into(),
    ]
}

/// Builds the `wget` argument list for fetching `url` with HTTPS-only redirect enforcement.
/// Once, not the 20 times it tries by itself.
fn wget_get_args(ua: &str, url: &str) -> Vec<String> {
    vec![
        "-qSO-".into(),
        "--https-only".into(),
        "--timeout=30".into(),
        "--tries=1".into(),
        "--header=Accept: application/vnd.github+json, application/octet-stream".into(),
        format!("--user-agent={ua}"),
        "--".into(),
        url.into(),
    ]
}

/// [`curl_get_args`] for our own place: a redirect isn't followed, so its
/// status is the answer, and it gives up soon.
fn curl_direct_args(max_size: &str, ua: &str, url: &str) -> Vec<String> {
    let mut args = curl_get_args(max_size, ua, url);
    args[0] = "-sS".into();
    // The last of an option given twice counts.
    let at = args.len() - 2;
    args.splice(at..at, ["--connect-timeout", "8", "--max-time", "20"].map(String::from));
    args
}

/// [`wget_get_args`] for our own place.
fn wget_direct_args(ua: &str, url: &str) -> Vec<String> {
    let mut args = wget_get_args(ua, url);
    let at = args.len() - 2;
    args.splice(at..at, ["--max-redirect=0", "--timeout=8"].map(String::from));
    args
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct ResponseHeaders {
    status: u32,
    content_length: Option<u64>,
    range_total: Option<u64>,
}

/// Parses an HTTP status line (`HTTP/1.1 200 OK` or `HTTP/2 404`).
fn parse_status_line(line: &str) -> Option<u32> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("HTTP/")?;
    let (_, after_ver) = rest.split_once(char::is_whitespace)?;
    let code_str = after_ver.split_whitespace().next()?;
    code_str.parse::<u32>().ok()
}

/// The full size from a `Content-Range` header (`bytes 100-199/200`).
fn range_total(header: &str) -> Option<u64> {
    header.rsplit_once('/')?.1.trim().parse().ok().filter(|&n| n > 0)
}

/// Extracts the final HTTP status code from raw header output (`curl -D` or `wget -S`).
fn parse_last_http_status(stderr_text: &str) -> Option<u32> {
    stderr_text.lines().filter_map(parse_status_line).next_back()
}

/// Reads response header blocks from `stderr` until the final non-1xx, non-3xx
/// response header block completes, then returns its parsed headers and drains
/// the remainder of `stderr`.
///
/// curl ends a block with a blank line. `wget -qS` doesn't: it prints each
/// response's headers in one go and then nothing until it exits, which for a
/// large download is only after the body, and the body can't flow while no one
/// reads stdout. So a final block also counts as complete once stderr has been
/// quiet for [`HEADERS_QUIET`].
fn spawn_header_reader(stderr: std::process::ChildStderr) -> mpsc::Receiver<ResponseHeaders> {
    let (lines_tx, lines_rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if lines_tx.send(line).is_err() {
                        // Nobody listens any more: keep draining so the downloader never blocks.
                        let _ = std::io::copy(&mut reader, &mut std::io::sink());
                        break;
                    }
                }
            }
        }
    });
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut headers = HeaderBlocks::default();
        loop {
            match lines_rx.recv_timeout(HEADERS_QUIET) {
                Ok(line) => headers.line(&line),
                Err(mpsc::RecvTimeoutError::Timeout) => headers.quiet(),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    headers.end();
                    break;
                }
            }
            if let Some(done) = headers.take_final() {
                let _ = tx.send(done);
                break;
            }
        }
        if let Some(done) = headers.take_final() {
            let _ = tx.send(done);
        }
    });
    rx
}

/// How long stderr stays quiet after a final header block before that block
/// counts as complete (see [`spawn_header_reader`]).
const HEADERS_QUIET: Duration = Duration::from_millis(400);

/// Header blocks as they come, line by line.
#[derive(Default)]
struct HeaderBlocks {
    current: Option<ResponseHeaders>,
    done: Option<ResponseHeaders>,
    sent: bool,
}

impl HeaderBlocks {
    fn line(&mut self, line: &str) {
        if self.sent {
            return;
        }
        let trimmed = line.trim();
        if let Some(code) = parse_status_line(trimmed) {
            self.current = Some(ResponseHeaders { status: code, content_length: None, range_total: None });
            return;
        }
        let Some(hdrs) = self.current.as_mut() else { return };
        if trimmed.is_empty() {
            self.finish_block();
        } else if let Some((name, val)) = trimmed.split_once(':') {
            let (name, val) = (name.trim(), val.trim());
            if name.eq_ignore_ascii_case("content-length") {
                hdrs.content_length = val.parse::<u64>().ok();
            } else if name.eq_ignore_ascii_case("content-range") {
                hdrs.range_total = range_total(val);
            }
        }
    }

    /// Nothing more for a while: a final block is complete.
    fn quiet(&mut self) {
        if self.current.as_ref().is_some_and(|h| is_final(h.status)) {
            self.finish_block();
        }
    }

    /// stderr ended: whatever block is open is the last one.
    fn end(&mut self) {
        if !self.sent && self.done.is_none() {
            self.done = self.current.take();
        }
    }

    fn finish_block(&mut self) {
        if let Some(hdrs) = self.current.take()
            && is_final(hdrs.status)
        {
            self.done = Some(hdrs);
        }
    }

    fn take_final(&mut self) -> Option<ResponseHeaders> {
        if self.sent {
            return None;
        }
        let done = self.done.take()?;
        self.sent = true;
        Some(done)
    }
}

/// A response that isn't followed by another: not 1xx, not a redirect.
fn is_final(status: u32) -> bool {
    !(100..200).contains(&status) && !(300..400).contains(&status)
}

/// Maximum bytes `curl -w "\n%{http_code}"` appends after the response body.
const STATUS_SUFFIX_MAX: usize = 16;

/// Maximum header/error bytes retained from `stderr` (excess is still drained).
const MAX_STDERR_BYTES: usize = 256 * 1024;

/// Owns a spawned child process and ensures it is killed and reaped on any
/// early return or error path unless [`ChildGuard::wait`] already reaped it.
struct ChildGuard(Option<std::process::Child>);

impl ChildGuard {
    fn new(child: std::process::Child) -> Self {
        Self(Some(child))
    }

    fn stdin_take(&mut self) -> Option<std::process::ChildStdin> {
        self.0.as_mut().and_then(|c| c.stdin.take())
    }

    fn stdout_take(&mut self) -> Option<std::process::ChildStdout> {
        self.0.as_mut().and_then(|c| c.stdout.take())
    }

    fn stderr_take(&mut self) -> Option<std::process::ChildStderr> {
        self.0.as_mut().and_then(|c| c.stderr.take())
    }

    fn kill_and_wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            child.wait()
        } else {
            Err(std::io::Error::other("child already reaped"))
        }
    }

    fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        if let Some(mut child) = self.0.take() {
            child.wait()
        } else {
            Err(std::io::Error::other("child already reaped"))
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Retains up to `cap` bytes from `reader` and drains any remainder to `sink`
/// so a child process writing to the pipe never blocks.
fn drain_bounded(mut reader: impl Read, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = (&mut reader).take(cap as u64).read_to_end(&mut out);
    let _ = std::io::copy(&mut reader, &mut std::io::sink());
    out
}

fn parse_status_output(out: Vec<u8>, limit: usize) -> Result<(u16, Vec<u8>), String> {
    let split = out.iter().rposition(|&b| b == b'\n').ok_or("no status")?;
    let status = std::str::from_utf8(&out[split + 1..])
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .ok_or("no status")?;
    let body = out[..split].to_vec();
    if body.len() > limit {
        return Err("too large".into());
    }
    Ok((status, body))
}

fn run_bounded_status_cmd(mut cmd: Command, stdin: &[u8], limit: usize) -> Result<(u16, Vec<u8>), String> {
    let mut child = ChildGuard::new(
        cmd.stdin(if stdin.is_empty() { Stdio::null() } else { Stdio::piped() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("curl isn't available: {e}"))?,
    );
    let mut stdout = child.stdout_take().ok_or_else(|| "missing curl stdout".to_owned())?;
    let stderr = child.stderr_take().ok_or_else(|| "missing curl stderr".to_owned())?;
    let stderr_handle = std::thread::spawn(move || drain_bounded(stderr, MAX_STDERR_BYTES));
    let stdin_handle = if !stdin.is_empty() {
        let mut input = child.stdin_take().ok_or_else(|| "missing curl stdin".to_owned())?;
        let payload = stdin.to_vec();
        Some(std::thread::spawn(move || input.write_all(&payload)))
    } else {
        None
    };

    let max_out = limit.saturating_add(STATUS_SUFFIX_MAX);
    let mut out = Vec::new();
    let read_res = (&mut stdout).take((max_out as u64).saturating_add(1)).read_to_end(&mut out);
    drop(stdout);
    if out.len() > max_out {
        let _ = child.kill_and_wait();
        let _ = stderr_handle.join();
        if let Some(handle) = stdin_handle {
            let _ = handle.join();
        }
        return Err("too large".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = stderr_handle.join();
    let write_res = stdin_handle
        .map(|h| h.join().unwrap_or_else(|_| Err(std::io::Error::other("stdin writer panicked"))));
    read_res.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("curl failed with status {status}"));
    }
    if let Some(Err(e)) = write_res {
        return Err(e.to_string());
    }
    parse_status_output(out, limit)
}

/// Fetches `url` over HTTPS, returning at most `limit` bytes.
pub fn get(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let (ua, max_size) = (user_agent(), (limit.saturating_add(1)).to_string());
    get_by(&curl_get_args(&max_size, &ua, url), &wget_get_args(&ua, url), url, limit)
}

/// [`get`] for a check somebody waits for. Only Windows' update task has those.
pub fn get_soon(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    get(url, limit)
}

/// Fetches an `https://` URL from our own place: a redirect is an error like
/// any answer but 200, and it gives up soon.
pub fn get_direct(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let (ua, max_size) = (user_agent(), (limit.saturating_add(1)).to_string());
    get_by(&curl_direct_args(&max_size, &ua, url), &wget_direct_args(&ua, url), url, limit)
}

fn get_by(curl_args: &[String], wget_args: &[String], url: &str, limit: usize) -> Result<Vec<u8>, String> {
    validate_https(url)?;

    if let Ok(spawned) = Command::new("curl")
        .args(curl_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        let mut child = ChildGuard::new(spawned);
        let mut stdout = child.stdout_take().ok_or_else(|| "missing curl stdout".to_owned())?;
        let stderr = child.stderr_take().ok_or_else(|| "missing curl stderr".to_owned())?;
        let stderr_handle = std::thread::spawn(move || drain_bounded(stderr, MAX_STDERR_BYTES));
        let mut body = Vec::new();
        let read_res = (&mut stdout).take((limit as u64).saturating_add(1)).read_to_end(&mut body);
        drop(stdout);
        if body.len() > limit {
            let _ = child.kill_and_wait();
            let _ = stderr_handle.join();
            return Err("too large".into());
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let stderr_bytes = stderr_handle.join().unwrap_or_default();
        let stderr_text = String::from_utf8_lossy(&stderr_bytes);
        read_res.map_err(|e| e.to_string())?;

        if status.code() == Some(63) {
            return Err("too large".into());
        }
        if let Some(http_code) = parse_last_http_status(&stderr_text)
            && http_code != 200
        {
            return Err(format!("HTTP {http_code}"));
        }
        if !status.success() {
            let msg = stderr_text.lines().last().unwrap_or("").trim();
            return Err(if msg.is_empty() {
                format!("curl failed with status {status}")
            } else {
                msg.to_owned()
            });
        }
        return Ok(body);
    }

    // Fallback to `wget` with bounded stdout read.
    let mut child = ChildGuard::new(
        Command::new("wget")
            .args(wget_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("neither curl nor wget is available: {e}"))?,
    );

    let mut stdout = child.stdout_take().ok_or_else(|| "missing wget stdout".to_owned())?;
    let stderr = child.stderr_take().ok_or_else(|| "missing wget stderr".to_owned())?;
    let stderr_handle = std::thread::spawn(move || drain_bounded(stderr, MAX_STDERR_BYTES));
    let mut body = Vec::new();
    let read_res = (&mut stdout).take((limit as u64).saturating_add(1)).read_to_end(&mut body);
    drop(stdout);
    if body.len() > limit {
        let _ = child.kill_and_wait();
        let _ = stderr_handle.join();
        return Err("too large".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let stderr_bytes = stderr_handle.join().unwrap_or_default();
    let stderr_text = String::from_utf8_lossy(&stderr_bytes);
    read_res.map_err(|e| e.to_string())?;

    if let Some(http_code) = parse_last_http_status(&stderr_text)
        && http_code != 200
    {
        return Err(format!("HTTP {http_code}"));
    }
    if !status.success() {
        return Err(format!("wget failed with status {status}"));
    }
    if left_https(&stderr_text) {
        return Err("only https".into());
    }
    Ok(body)
}

/// Whether a redirect in `wget -S` output led off https. wget has no option against that:
/// `--https-only` is for the links in pages. What came over such a way isn't taken.
fn left_https(headers: &str) -> bool {
    headers.lines().filter_map(|line| line.trim().split_once(':')).any(|(name, to)| {
        let to = to.trim().to_ascii_lowercase();
        name.eq_ignore_ascii_case("location") && to.contains("://") && !to.starts_with("https://")
    })
}

/// Sends `body` as JSON to an `https://` URL with `headers` (name, value)
/// and returns the status and up to `limit` bytes of the answer.
pub fn post_json(
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    limit: usize,
) -> Result<(u16, Vec<u8>), String> {
    let mut args: Vec<String> = vec!["-X".into(), "POST".into(), "--data-binary".into(), "@-".into()];
    for (name, value) in [("Content-Type", "application/json")].iter().chain(headers) {
        if name.contains([':', '\r', '\n']) || value.contains(['\r', '\n']) {
            return Err("bad header".into());
        }
        args.push("-H".into());
        args.push(format!("{name}: {value}"));
    }
    curl_status(url, &args, body, limit)
}

/// A GET that returns any status with its body, for small JSON answers.
pub fn get_status(url: &str, limit: usize) -> Result<(u16, Vec<u8>), String> {
    curl_status(url, &[], &[], limit)
}

/// A GET for something that's no use late: it gives up soon, answers a
/// redirect as it is and goes by the name `agent`.
pub fn get_quick(url: &str, agent: &str, limit: usize) -> Result<(u16, Vec<u8>), String> {
    // The last of an option given twice counts.
    let extra = ["-A", agent, "--connect-timeout", "4", "--max-time", "12"].map(str::to_owned);
    curl_status(url, &extra, &[], limit)
}

/// Runs curl for `url` with `extra` arguments, `stdin` as its input, and
/// returns the final status and the answer.
fn curl_status(url: &str, extra: &[String], stdin: &[u8], limit: usize) -> Result<(u16, Vec<u8>), String> {
    validate_https(url)?;
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "--proto", "=https", "--connect-timeout", "8", "--max-time", "20"])
        .args(["-H", "Accept: application/json", "-w", "\n%{http_code}"])
        .args(extra)
        .args(["--", url]);
    run_bounded_status_cmd(cmd, stdin, limit)
}

pub use nectarlink_update::http::Fresh;

/// The requests an update needs (`nectarlink_update`).
#[allow(clippy::redundant_closure)] // Each takes a `progress` of any lifetime, the functions of one.
pub const HTTP: nectarlink_update::http::Http = nectarlink_update::http::Http {
    get_fresh,
    get_soon,
    get_direct,
    download: |url, file, limit, go_on, progress| download(url, file, limit, go_on, progress),
    download_first: |url, file, limit, silent, go_on, progress| {
        download_first(url, file, limit, silent, go_on, progress)
    },
    download_direct: |url, file, limit, go_on, progress| download_direct(url, file, limit, go_on, progress),
};

/// The `ETag` of the last response in `curl -D` output.
fn last_etag(headers: &str) -> Option<String> {
    let mut etag = None;
    for line in headers.lines() {
        if parse_status_line(line).is_some() {
            etag = None;
        } else if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("etag")
        {
            etag = Some(value.trim().to_owned()).filter(|v| !v.is_empty());
        }
    }
    etag
}

/// Fetches `url` unless it's unchanged since `etag`: the server then answers
/// 304, a few hundred bytes with no body. Without `curl` it's a plain fetch.
pub fn get_fresh(url: &str, limit: usize, etag: Option<&str>) -> Result<Fresh, String> {
    validate_https(url)?;
    // An ETag is a short quoted token; anything else isn't sent.
    let etag = etag.filter(|e| e.len() <= 200 && !e.contains(['\r', '\n']));
    let mut args = curl_get_args(&(limit.saturating_add(1)).to_string(), &user_agent(), url);
    if let Some(etag) = etag {
        let at = args.len() - 2;
        args.insert(at, "-H".into());
        args.insert(at + 1, format!("If-None-Match: {etag}"));
    }
    let Ok(spawned) = Command::new("curl")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return get(url, limit).map(|body| Fresh::Changed { body, etag: None });
    };
    let mut child = ChildGuard::new(spawned);
    let mut stdout = child.stdout_take().ok_or_else(|| "missing curl stdout".to_owned())?;
    let stderr = child.stderr_take().ok_or_else(|| "missing curl stderr".to_owned())?;
    let stderr_handle = std::thread::spawn(move || drain_bounded(stderr, MAX_STDERR_BYTES));
    let mut body = Vec::new();
    let read_res = (&mut stdout).take((limit as u64).saturating_add(1)).read_to_end(&mut body);
    drop(stdout);
    if body.len() > limit {
        let _ = child.kill_and_wait();
        let _ = stderr_handle.join();
        return Err("too large".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let stderr_bytes = stderr_handle.join().unwrap_or_default();
    read_res.map_err(|e| e.to_string())?;
    if status.code() == Some(63) {
        return Err("too large".into());
    }
    let headers = String::from_utf8_lossy(&stderr_bytes);
    match parse_last_http_status(&headers) {
        Some(304) if etag.is_some() => Ok(Fresh::NotModified),
        Some(200) if status.success() => Ok(Fresh::Changed { body, etag: last_etag(&headers) }),
        Some(code) => Err(format!("HTTP {code}")),
        None => Err(headers.lines().last().unwrap_or("curl failed").trim().to_owned()),
    }
}

/// Network trouble or a server hiccup, worth another try. Not missing
/// files, refusals, a body that's too large, or a full disk.
fn retryable(error: &str) -> bool {
    match error.strip_prefix("HTTP ").and_then(|code| code.parse::<u32>().ok()) {
        Some(code) => code >= 500 || code == 408 || code == 429,
        None => {
            let full =
                [libc::ENOSPC, libc::EDQUOT].iter().any(|n| error.ends_with(&format!("(os error {n})")));
            !full && !matches!(error, "too large" | "only https") && !error.contains("exceeds")
        }
    }
}

/// Fetches `url` retrying transient network errors a few times.
pub fn get_retrying(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    validate_https(url)?;
    let mut attempt = 0;
    loop {
        match get(url, limit) {
            Ok(body) => return Ok(body),
            Err(e) if attempt + 1 < ATTEMPTS && retryable(&e) => {
                tracing::info!(error = e, attempt, "retrying");
                std::thread::sleep(BACKOFF[(attempt as usize).min(BACKOFF.len() - 1)]);
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Downloads `url` into `file`, continuing from what `file` already holds
/// (a download cut short earlier, even by a restart). Retries network
/// errors, giving up after [`ATTEMPTS`] tries in a row that got nowhere.
/// `progress(done, total)` reports as it goes (`total` is 0 when unknown). After an
/// error it only tries again while `go_on` says so.
pub fn download(
    url: &str,
    file: &Path,
    limit: u64,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    download_by(false, None, url, file, limit, go_on, progress)
}

/// [`download`] of a file that's at our own place too. As long as nothing has
/// come, each try hears sooner that the place can't be reached, and it's `silent`
/// tries at most.
pub fn download_first(
    url: &str,
    file: &Path,
    limit: u64,
    silent: u32,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    download_by(false, Some(silent), url, file, limit, go_on, progress)
}

/// [`download`] from our own place: never through a redirect, and with one try as
/// long as nothing comes, as GitHub has the file too.
pub fn download_direct(
    url: &str,
    file: &Path,
    limit: u64,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    download_by(true, Some(OWN_SILENT), url, file, limit, go_on, progress)
}

fn download_by(
    direct: bool,
    silent: Option<u32>,
    url: &str,
    file: &Path,
    limit: u64,
    go_on: &dyn Fn() -> bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    validate_https(url)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let started = Instant::now();
    let mut tries = Tries::new(ATTEMPTS, silent);
    loop {
        let before = file.metadata().map(|m| m.len()).unwrap_or(0);
        let answers_within = if tries.soon() { FIRST_ANSWERS_WITHIN } else { ANSWERS_WITHIN };
        match download_once(direct, answers_within, url, file, limit, &mut progress) {
            Ok(()) => return Ok(()),
            Err(e) if retryable(&e) => {
                let after = file.metadata().map(|m| m.len()).unwrap_or(0);
                let failed = tries.failed(&e, before, after, started.elapsed());
                let Some(failures) = failed.filter(|_| go_on()) else { return Err(e) };
                tracing::info!(error = e, done = after, "download interrupted; resuming");
                std::thread::sleep(BACKOFF[(failures as usize - 1).min(BACKOFF.len() - 1)]);
            }
            Err(e) => return Err(e),
        }
    }
}

/// `curl` arguments that download `url` from byte `have` on.
fn curl_download_args(direct: bool, ua: &str, have: u64, url: &str) -> Vec<String> {
    let mut args = vec![
        if direct { "-sS" } else { "-sSL" }.to_owned(),
        "-D".to_owned(),
        "/dev/stderr".to_owned(),
        "--proto".to_owned(),
        "=https".to_owned(),
        "--proto-redir".to_owned(),
        "=https".to_owned(),
        "--connect-timeout".to_owned(),
        if direct { "8" } else { "30" }.to_owned(),
        "--speed-time".to_owned(),
        "60".to_owned(),
        "--speed-limit".to_owned(),
        "1".to_owned(),
        "-H".to_owned(),
        "Accept: application/vnd.github+json, application/octet-stream".to_owned(),
        "-A".to_owned(),
        ua.to_owned(),
    ];
    if have > 0 {
        args.push("-H".to_owned());
        args.push(format!("Range: bytes={have}-"));
    }
    args.push("--".to_owned());
    args.push(url.to_owned());
    args
}

fn download_once(
    direct: bool,
    answers_within: Duration,
    url: &str,
    file: &Path,
    limit: u64,
    progress: &mut impl FnMut(u64, u64),
) -> Result<(), String> {
    let have = file.metadata().map(|m| m.len()).unwrap_or(0);
    let ua = user_agent();

    let mut child = ChildGuard::new(
        Command::new("curl")
            .args(curl_download_args(direct, &ua, have, url))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .or_else(|_| {
                let mut wget_args = vec![
                    "-qSO-".to_owned(),
                    "--https-only".to_owned(),
                    "--timeout=60".to_owned(),
                    "--header=Accept: application/vnd.github+json, application/octet-stream".to_owned(),
                    format!("--user-agent={ua}"),
                ];
                if direct {
                    wget_args.push("--max-redirect=0".to_owned());
                }
                if have > 0 {
                    wget_args.push(format!("--header=Range: bytes={have}-"));
                }
                wget_args.push("--".to_owned());
                wget_args.push(url.to_owned());
                Command::new("wget")
                    .args(&wget_args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
            })
            .map_err(|e| format!("neither curl nor wget is available: {e}"))?,
    );

    let mut stdout = child.stdout_take().ok_or_else(|| "missing downloader stdout".to_owned())?;
    let stderr = child.stderr_take().ok_or_else(|| "missing downloader stderr".to_owned())?;
    let hdr_rx = spawn_header_reader(stderr);

    let hdrs = match hdr_rx.recv_timeout(answers_within) {
        Ok(h) => h,
        Err(_) => {
            let status = child.kill_and_wait().map_err(|e| e.to_string())?;
            return Err(format!("download failed before response headers ({status})"));
        }
    };

    let (append, total) = match hdrs.status {
        206 => (true, hdrs.range_total.or_else(|| hdrs.content_length.map(|l| have + l)).unwrap_or(0)),
        200 => (false, hdrs.content_length.unwrap_or(0)),
        416 if have > 0 => {
            let _ = child.kill_and_wait();
            return Ok(());
        }
        status => {
            let _ = child.kill_and_wait();
            return Err(format!("HTTP {status}"));
        }
    };

    if total > limit {
        let _ = child.kill_and_wait();
        return Err("too large".into());
    }

    let mut out = {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(file)
            .map_err(|e| format!("write: {e}"))?
    };

    let mut done = if append { have } else { 0 };
    progress(done, total);
    let mut buf = vec![0u8; 256 * 1024];
    let mut reported = Instant::now();
    loop {
        let n = stdout.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > limit {
            drop(stdout);
            let _ = child.kill_and_wait();
            let _ = fs::remove_file(file);
            return Err("too large".into());
        }
        out.write_all(&buf[..n]).map_err(|e| format!("write: {e}"))?;
        if reported.elapsed() >= Duration::from_millis(200) {
            reported = Instant::now();
            progress(done, total);
        }
    }
    drop(stdout);
    out.sync_all().map_err(|e| format!("write: {e}"))?;
    let status = child.wait().map_err(|e| e.to_string())?;
    progress(done, total);
    if total > 0 && done < total {
        return Err("the download ended early".into());
    }
    if !status.success() {
        return Err(format!("download failed with status {status}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(lines: &[&str]) -> HeaderBlocks {
        let mut blocks = HeaderBlocks::default();
        for line in lines {
            blocks.line(line);
        }
        blocks
    }

    #[test]
    fn wget_headers_count_once_stderr_goes_quiet() {
        // wget -qS: indented, no blank line after a block, a redirect first.
        let mut blocks = feed(&[
            "  HTTP/1.1 302 Found
",
            "  Location: https://objects.example/x
",
            "  HTTP/1.1 200 OK
",
            "  Content-Length: 104857600
",
        ]);
        assert_eq!(blocks.take_final(), None, "not before stderr goes quiet");
        blocks.quiet();
        let headers = blocks.take_final().unwrap();
        assert_eq!((headers.status, headers.content_length), (200, Some(104_857_600)));
        assert_eq!(blocks.take_final(), None, "only once");
    }

    #[test]
    fn a_redirect_is_never_taken_for_the_answer() {
        let mut blocks = feed(&[
            "  HTTP/1.1 302 Found
",
            "  Location: https://x/y
",
        ]);
        blocks.quiet();
        assert_eq!(blocks.take_final(), None);
        blocks.line(
            "  HTTP/1.1 206 Partial Content
",
        );
        blocks.line(
            "  Content-Range: bytes 10-99/100
",
        );
        blocks.quiet();
        assert_eq!(blocks.take_final().map(|h| (h.status, h.range_total)), Some((206, Some(100))));
    }

    #[test]
    fn curl_headers_end_at_the_blank_line() {
        let mut blocks = feed(&[
            "HTTP/2 200
",
            "content-length: 5
",
            "
",
        ]);
        assert_eq!(blocks.take_final().map(|h| (h.status, h.content_length)), Some((200, Some(5))));
        let mut open = feed(&["HTTP/2 404
"]);
        open.end();
        assert_eq!(open.take_final().map(|h| h.status), Some(404), "stderr ended mid-block");
    }

    #[test]
    fn refuses_plain_http_urls() {
        assert_eq!(get("http://example.com/releases", 1024).unwrap_err(), "only https");
        assert_eq!(get_retrying("http://example.com/releases", 1024).unwrap_err(), "only https");
        assert_eq!(
            download("http://example.com/setup", Path::new("out.bin"), 1024, &|| true, |_, _| {})
                .unwrap_err(),
            "only https"
        );
    }

    #[test]
    fn reads_the_etag_of_the_final_response() {
        let headers = "HTTP/2 302\r\netag: \"redirect\"\r\n\r\nHTTP/2 200\r\nETag: W/\"abc\"\r\n\r\n";
        assert_eq!(last_etag(headers), Some("W/\"abc\"".into()));
        assert_eq!(last_etag("HTTP/2 302\r\netag: \"x\"\r\n\r\nHTTP/2 200\r\n\r\n"), None);
        assert_eq!(get_fresh("http://example.com/feed", 1024, None).unwrap_err(), "only https");
    }

    #[test]
    fn reads_the_full_size_from_a_content_range() {
        assert_eq!(range_total("bytes 1048576-38473163/38473164"), Some(38_473_164));
        assert_eq!(range_total("bytes 0-99/*"), None);
        assert_eq!(range_total("garbage"), None);
    }

    #[test]
    fn parses_redirected_http_status_lines() {
        let raw =
            "HTTP/2 302 \r\nlocation: https://objects.githubusercontent.com/x\r\n\r\nHTTP/2 404 \r\n\r\n";
        assert_eq!(parse_last_http_status(raw), Some(404));
        assert_eq!(parse_status_line("HTTP/1.1 206 Partial Content"), Some(206));
    }

    #[test]
    fn retries_network_trouble_but_not_refusals() {
        assert!(retryable("curl failed with status exit status: 28"));
        assert!(retryable("HTTP 503"));
        assert!(retryable("HTTP 429"));
        assert!(!retryable("HTTP 404"));
        assert!(!retryable("too large"));
        assert!(!retryable("only https"));
        assert!(!retryable(&std::io::Error::from_raw_os_error(libc::ENOSPC).to_string()));
        assert!(retryable(&std::io::Error::from_raw_os_error(libc::ECONNRESET).to_string()));
    }

    #[test]
    fn curl_and_wget_args_enforce_https_redirects_and_end_of_options() {
        let curl_args = curl_get_args("1025", "NectarLink/0.1", "https://example.com/feed.json");
        assert!(curl_args.windows(2).any(|w| w[0] == "--proto" && w[1] == "=https"));
        assert!(curl_args.windows(2).any(|w| w[0] == "--proto-redir" && w[1] == "=https"));
        assert_eq!(&curl_args[curl_args.len() - 2..], ["--", "https://example.com/feed.json"]);

        let wget_args = wget_get_args("NectarLink/0.1", "https://example.com/feed.json");
        assert!(wget_args.iter().any(|a| a == "--https-only"));
        assert!(wget_args.iter().any(|a| a == "--tries=1"));
        assert_eq!(&wget_args[wget_args.len() - 2..], ["--", "https://example.com/feed.json"]);
    }

    #[test]
    fn an_answer_that_came_through_a_redirect_off_https_isnt_taken() {
        let answer = |to: &str| format!("  HTTP/1.1 301 Moved\n  Location: {to}\n  HTTP/1.1 200 OK\n");
        for to in
            ["https://github.com/an-owner/nectarlink/x", "/an-owner/nectarlink/x", "HTTPS://example.com"]
        {
            assert!(!left_https(&answer(to)), "{to}");
        }
        for to in ["http://github.com/x", "HTTP://github.com/x", "ftp://example.com/x"] {
            assert!(left_https(&answer(to)), "{to}");
        }
    }

    #[test]
    fn our_own_places_redirects_arent_followed() {
        let url = "https://example.com/feed.json";
        let feed = curl_direct_args("1025", "NectarLink/0.1", url);
        let file = curl_download_args(true, "NectarLink/0.1", 5, url);
        for args in [&feed, &file] {
            // Neither -L nor --location, alone or among other letters.
            assert!(!args.iter().any(|a| a.starts_with("--location")));
            assert!(!args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains('L')));
            assert!(args.windows(2).any(|w| w == ["--proto", "=https"]));
            assert_eq!(args[args.len() - 2..], ["--", url]);
        }
        assert!(file.contains(&"Range: bytes=5-".to_owned()));
        assert_eq!(curl_download_args(false, "NectarLink/0.1", 0, url)[0], "-sSL", "GitHub's are");
        let wget = wget_direct_args("NectarLink/0.1", url);
        assert!(wget.contains(&"--max-redirect=0".to_owned()) && wget.contains(&"--https-only".to_owned()));
        assert_eq!(wget[wget.len() - 2..], ["--", url]);
        assert_eq!(get_direct("http://example.com/feed", 1024).unwrap_err(), "only https");
        let (to, none) = (Path::new("out.bin"), |_, _| {});
        assert_eq!(
            download_direct("http://example.com/setup", to, 1024, &|| true, none).unwrap_err(),
            "only https"
        );
    }

    /// Nothing listens there, so each try fails at once.
    #[test]
    fn a_place_that_cant_be_reached_is_left_soon_for_the_second() {
        let dir = tempfile::tempdir().unwrap();
        for silent in [1, 2] {
            let again = std::cell::Cell::new(0);
            let go_on = || {
                again.set(again.get() + 1);
                true
            };
            let file = dir.path().join("part");
            assert!(
                download_first("https://127.0.0.1/file", &file, 1024, silent, &go_on, |_, _| {}).is_err()
            );
            assert_eq!(again.get() + 1, silent);
        }
    }

    #[test]
    fn bounded_status_cmd_preserves_exact_limit_and_rejects_oversize() {
        // Exact-limit body plus `\n200` status suffix succeeds.
        let mut exact = Command::new("/bin/sh");
        exact.args(["-c", "printf '0123456789\\n200'"]);
        let (code, body) = run_bounded_status_cmd(exact, &[], 10).unwrap();
        assert_eq!(code, 200);
        assert_eq!(body, b"0123456789");

        // One byte over the limit is rejected.
        let mut over = Command::new("/bin/sh");
        over.args(["-c", "printf '0123456789X\\n200'"]);
        assert_eq!(run_bounded_status_cmd(over, &[], 10).unwrap_err(), "too large");

        // Very large stdout is cut off and killed without buffering it all.
        let mut huge = Command::new("/bin/sh");
        huge.args(["-c", "dd if=/dev/zero bs=4096 count=1024 2>/dev/null; printf '\\n200'"]);
        assert_eq!(run_bounded_status_cmd(huge, &[], 64).unwrap_err(), "too large");

        // Concurrent stdin write + stderr output + stdout status succeeds without deadlocking.
        let payload = vec![b'a'; 128 * 1024];
        let mut echo_len = Command::new("/bin/sh");
        echo_len.args([
            "-c",
            "dd if=/dev/zero bs=1024 count=128 2>/dev/null >&2; wc -c | tr -d ' \\n'; printf '\\n201'",
        ]);
        let (code, body) = run_bounded_status_cmd(echo_len, &payload, 32).unwrap();
        assert_eq!(code, 201);
        assert_eq!(body, b"131072");
    }

    #[test]
    fn child_guard_kills_and_reaps_on_drop() {
        let spawned = Command::new("/bin/sh")
            .args(["-c", "sleep 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let guard = ChildGuard::new(spawned);
        let started = Instant::now();
        drop(guard);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
