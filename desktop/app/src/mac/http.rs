// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! HTTPS GET and download using system curl on macOS.

use std::{
    io::{Read as _, Write as _},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    time::Duration,
};

fn validate_https(url: &str) -> Result<(), String> {
    if !url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        return Err("only https".into());
    }
    Ok(())
}

/// Every call starts with `-q`: the user's own `~/.curlrc` could change what
/// curl prints.
fn curl_get_args(url: &str) -> [&str; 14] {
    [
        "-q",
        "-sS",
        "-L",
        "-f",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        "30",
        "--",
        url,
    ]
}

/// [`curl_get_args`] for our own place: a redirect is an error (`-f` alone
/// takes one for an answer), and it gives up soon.
fn curl_direct_args(url: &str) -> [&str; 16] {
    [
        "-q",
        "-sS",
        "-L",
        "--max-redirs",
        "0",
        "-f",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "8",
        "--max-time",
        "20",
        "--",
        url,
    ]
}

/// What a download from our own place has beside [`curl_download_args`]. The
/// last of an option given twice counts.
const DIRECT_DOWNLOAD: [&str; 4] = ["--max-redirs", "0", "--connect-timeout", "8"];

fn curl_download_args(limit_str: &str) -> [&str; 18] {
    [
        "-q",
        "-s",
        "-L",
        "-f",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--speed-time",
        "60",
        "--speed-limit",
        "1",
        "-C",
        "-",
        "--max-filesize",
        limit_str,
    ]
}

/// Runs `cmd` with `stdin` as its input and returns how it ended, what it
/// printed and its errors. Stops it once it has printed more than `limit`
/// bytes, and never leaves it running.
fn run_limited(
    cmd: &mut Command,
    stdin: &[u8],
    limit: usize,
) -> Result<(ExitStatus, Vec<u8>, String), String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl isn't available: {e}"))?;
    let sent = child.stdin.take().map_or(Ok(()), |mut input| input.write_all(stdin));
    let mut out = Vec::new();
    let read =
        child.stdout.take().map_or(Ok(0), |stdout| stdout.take(limit as u64 + 1).read_to_end(&mut out));
    let too_large = out.len() > limit;
    if too_large || read.is_err() {
        let _ = child.kill();
    }
    let mut errors = String::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(4096).read_to_string(&mut errors);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if too_large {
        return Err("too large".into());
    }
    read.map_err(|e| e.to_string())?;
    // curl that ended early says why itself.
    if status.success() {
        sent.map_err(|e| e.to_string())?;
    }
    Ok((status, out, errors))
}

pub fn get(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    get_by(&curl_get_args(url), url, limit)
}

/// [`get`] for a check somebody waits for. Only Windows' update task has those.
pub fn get_soon(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    get(url, limit)
}

/// Fetches an `https://` URL from our own place: a redirect is an error like
/// any answer but 200, and it gives up soon.
pub fn get_direct(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    get_by(&curl_direct_args(url), url, limit)
}

fn get_by(args: &[&str], url: &str, limit: usize) -> Result<Vec<u8>, String> {
    validate_https(url)?;
    let (status, body, errors) = run_limited(Command::new("curl").args(args), &[], limit)?;
    if !status.success() {
        return Err(format!("curl error: {}", errors.trim()));
    }
    Ok(body)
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
    let mut curl = Command::new("curl");
    curl.args([
        "-q",
        "-sS",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "8",
        "--max-time",
        "20",
    ])
    .args(["-H", "Accept: application/json", "-w", "\n%{http_code}"])
    .args(extra)
    .args(["--", url]);
    // Room for the status line `-w` adds.
    let (status, out, _) = run_limited(&mut curl, stdin, limit.saturating_add(16))?;
    if !status.success() {
        return Err(format!("curl failed with status {status}"));
    }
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

/// How often a download looks at how far it is.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);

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

/// A plain fetch for now: the Mac preview doesn't update itself yet.
pub fn get_fresh(url: &str, limit: usize, _etag: Option<&str>) -> Result<Fresh, String> {
    get(url, limit).map(|body| Fresh::Changed { body, etag: None })
}

pub fn get_retrying(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    for _ in 0..3 {
        if let Ok(data) = get(url, limit) {
            return Ok(data);
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    get(url, limit)
}

/// Downloads `url` into `file`, going on where a download that stopped left
/// off. `progress(done, 0)` reports as it goes: curl doesn't say how much is
/// coming. It tries once, and not when `go_on` says no.
pub fn download(
    url: &str,
    file: &Path,
    limit: u64,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    download_by(&[], url, file, limit, go_on, progress)
}

/// [`download`] of a file that's at our own place too. It tries once either way.
pub fn download_first(
    url: &str,
    file: &Path,
    limit: u64,
    _silent: u32,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    download(url, file, limit, go_on, progress)
}

/// [`download`] from our own place, never through a redirect.
pub fn download_direct(
    url: &str,
    file: &Path,
    limit: u64,
    go_on: &dyn Fn() -> bool,
    progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    download_by(&DIRECT_DOWNLOAD, url, file, limit, go_on, progress)
}

fn download_by(
    more: &[&str],
    url: &str,
    file: &Path,
    limit: u64,
    go_on: &dyn Fn() -> bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    validate_https(url)?;
    if !go_on() {
        return Err("not wanted any more".into());
    }
    let have = file.metadata().map(|m| m.len()).unwrap_or(0);
    if have > limit {
        return Err("too large".into());
    }
    let limit_str = limit.to_string();
    let mut child = Command::new("curl")
        .args(curl_download_args(&limit_str))
        .args(more)
        .arg("-o")
        .arg(file)
        .args(["--", url])
        .spawn()
        .map_err(|e| e.to_string())?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        std::thread::sleep(PROGRESS_EVERY);
        progress(file.metadata().map_or(have, |m| m.len()), 0);
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len > limit {
        let _ = std::fs::remove_file(file);
        return Err("too large".into());
    }
    if !status.success() {
        if status.code() == Some(63) {
            let _ = std::fs::remove_file(file);
            return Err("too large".into());
        }
        return Err("download failed".into());
    }
    progress(len, len);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_stops_at_its_limit() {
        let sh = |script: &str, stdin: &[u8], limit: usize| {
            run_limited(Command::new("/bin/sh").args(["-c", script]), stdin, limit)
        };
        let (status, out, _) = sh("cat", b"hello", 5).unwrap();
        assert!(status.success());
        assert_eq!(out, b"hello");
        // Prints without end: only the limit stops it.
        assert_eq!(sh("yes", &[], 1000).unwrap_err(), "too large");
        // Ends without reading its input.
        let (status, _, errors) = sh("echo no >&2; exit 7", &"x".repeat(1 << 20).into_bytes(), 10).unwrap();
        assert_eq!(status.code(), Some(7));
        assert_eq!(errors.trim(), "no");
    }

    #[test]
    fn curl_args_enforce_https_and_timeouts() {
        assert!(validate_https("https://example.com/file").is_ok());
        assert!(validate_https("http://example.com/file").is_err());
        assert!(validate_https("file:///etc/passwd").is_err());

        let get_args = curl_get_args("https://example.com/a");
        assert_eq!(get_args[0], "-q", "only the first argument keeps ~/.curlrc out");
        assert_eq!(curl_download_args("1024")[0], "-q");
        assert!(get_args.windows(2).any(|w| w == ["--proto", "=https"]));
        assert!(get_args.windows(2).any(|w| w == ["--proto-redir", "=https"]));
        assert!(get_args.windows(2).any(|w| w == ["--connect-timeout", "15"]));
        assert_eq!(get_args[get_args.len() - 2..], ["--", "https://example.com/a"]);

        let dl_args = curl_download_args("1024");
        assert!(dl_args.windows(2).any(|w| w == ["--proto", "=https"]));
        assert!(dl_args.windows(2).any(|w| w == ["--proto-redir", "=https"]));
        assert!(dl_args.windows(2).any(|w| w == ["--connect-timeout", "15"]));
        assert!(!dl_args.contains(&"--max-time"));
        assert!(dl_args.windows(2).any(|w| w == ["--speed-time", "60"]));

        // Our own place's redirects end it with an error.
        let direct = curl_direct_args("https://example.com/a");
        assert_eq!(direct[0], "-q");
        assert!(direct.windows(2).any(|w| w == ["--max-redirs", "0"]));
        assert!(direct.windows(2).any(|w| w == ["--proto", "=https"]) && direct.contains(&"-f"));
        assert_eq!(direct[direct.len() - 2..], ["--", "https://example.com/a"]);
        assert!(DIRECT_DOWNLOAD.windows(2).any(|w| w == ["--max-redirs", "0"]));
        assert_eq!(get_direct("http://example.com/a", 10).unwrap_err(), "only https");
    }
}
