// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What another launch of NectarLink asks the running one to do: show its
//! window (Start menu, shortcuts), send files (Explorer's "Send to"), start
//! a call or a text from a clicked link, or quit (the installer, before
//! replacing or removing the app).
//!
//! The launch writes a request file into the data folder, then wakes the
//! running instance (`win::single_instance`), which drains the folder. The
//! data folder is private to the user, and files survive the moment between
//! a first launch taking over and the app being ready to send.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

const DIR: &str = "requests";
/// Requests older than this were left by a launch whose instance went away
/// before handling them; acting on them later would surprise the user.
const MAX_AGE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Request {
    /// Show the window.
    Show,
    /// Send files to a paired device.
    Send { device: String, paths: Vec<PathBuf> },
    /// Share files, a link, or text from the Windows Share sheet or `--share`.
    Share {
        #[serde(default)]
        files: Vec<PathBuf>,
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        text: Option<String>,
        /// From a link clicked in another app, which may not be the user's own
        /// idea: they pick the device, also when there's only one.
        #[serde(default)]
        ask: bool,
    },
    /// Show or update a watched CLI task (`nectarlink notify-when`) on a paired phone.
    TaskNotify {
        #[serde(default)]
        device: Option<String>,
        task: nectarlink_core::TaskNotify,
    },
    /// Show the dialer with a number from a Windows telephone link.
    OpenDialer { number: String },
    /// Start a text in Messages from a clicked `sms:` link (#1057).
    OpenMessages {
        to: Vec<String>,
        #[serde(default)]
        body: Option<String>,
    },
    /// Run a taskbar Jump List task (`--task <action>`).
    Task { action: String },
    /// Quit.
    Quit,
}

/// Accept ordinary telephone numbers without guessing how to dial URI parameters.
pub fn telephone_number(uri: &str) -> Option<String> {
    let (scheme, subscriber) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("tel") {
        return None;
    }
    phone_number(&decode(subscriber)?)
}

/// A new text a clicked link asks for: who to, and what it starts with.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLink {
    pub to: Vec<String>,
    pub body: Option<String>,
}

/// Reads an `sms:` link (RFC 5724: `sms:+15105550101,+15105550102?body=hi`)
/// or an `smsto:` one (also `smsto:<number>:<text>`, as QR codes write it).
/// Anything else, or anything it can't read whole, is `None`: a link never
/// starts a text to someone it didn't clearly name.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn text_link(uri: &str) -> Option<TextLink> {
    use nectarlink_protocol::messages::sms::{MAX_RECIPIENTS, MAX_SEND_BYTES};

    let (scheme, rest) = uri.split_once(':')?;
    let smsto = scheme.eq_ignore_ascii_case("smsto");
    if !smsto && !scheme.eq_ignore_ascii_case("sms") {
        return None;
    }
    let (numbers, body) = match rest.find(|c: char| c == '?' || (smsto && c == ':')) {
        Some(at) if rest[at..].starts_with(':') => (&rest[..at], Some(decode(&rest[at + 1..])?)),
        Some(at) => (&rest[..at], query_body(&rest[at + 1..])?),
        None => (rest, None),
    };
    let mut to = Vec::new();
    // A comma at the end, as a list of numbers is often written, names no one.
    for part in decode(numbers)?.split(',').filter(|part| !part.trim().is_empty()) {
        let number = phone_number(part)?;
        if !to.contains(&number) {
            to.push(number);
        }
    }
    if to.is_empty() || to.len() > MAX_RECIPIENTS {
        return None;
    }
    let body = body.map(|body| clean_text(&body)).filter(|body| !body.is_empty());
    if body.as_ref().is_some_and(|body| body.len() > MAX_SEND_BYTES) {
        return None;
    }
    Some(TextLink { to, body })
}

/// The `body` a link's query gives (`None` inside when it gives none), or
/// `None` when it can't be read.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn query_body(query: &str) -> Option<Option<String>> {
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key.eq_ignore_ascii_case("body") {
            return decode(value).map(Some);
        }
    }
    Some(None)
}

/// Lines as the composer writes them, without control characters a link
/// could hide in the text, and without the space around it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn clean_text(text: &str) -> String {
    let lines = text.replace("\r\n", "\n").replace('\r', "\n");
    lines
        .chars()
        .filter(|&c| matches!(c, '\n' | '\t') || !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Percent-decoded text, or `None` when that isn't UTF-8.
fn decode(text: &str) -> Option<String> {
    percent_encoding::percent_decode_str(text).decode_utf8().ok().map(|text| text.into_owned())
}

/// A phone number as people write it: digits, a `+` in front, and the
/// spaces, dashes, dots and brackets between them, which are dropped.
fn phone_number(text: &str) -> Option<String> {
    let mut number = String::new();
    for ch in text.chars() {
        match ch {
            '0'..='9' => number.push(ch),
            '+' if number.is_empty() => number.push(ch),
            ' ' | '-' | '.' | '(' | ')' => {}
            _ => return None,
        }
    }
    number.bytes().any(|b| b.is_ascii_digit()).then_some(number)
}

fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR)
}

/// Leaves a request for the running instance (or for this one, if it turns
/// out to be the first), and says where: the file goes once it's taken.
pub fn queue(data_dir: &Path, request: &Request) -> io::Result<PathBuf> {
    let dir = dir(data_dir);
    fs::create_dir_all(&dir)?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // Sorts by time; the process ID keeps simultaneous launches apart.
    let name = format!("{nanos:024}-{}", std::process::id());
    let partial = dir.join(format!("{name}.tmp"));
    let mut file = fs::File::create(&partial)?;
    file.write_all(&serde_json::to_vec(request).map_err(io::Error::other)?)?;
    file.sync_all()?;
    drop(file);
    // Whole files only: the instance never reads one half-written.
    let whole = dir.join(format!("{name}.json"));
    fs::rename(&partial, &whole)?;
    Ok(whole)
}

/// Takes the waiting requests, oldest first.
pub fn drain(data_dir: &Path) -> Vec<Request> {
    let Ok(entries) = fs::read_dir(dir(data_dir)) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let now = SystemTime::now();
    files
        .into_iter()
        .filter_map(|path| {
            let fresh = fs::metadata(&path)
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).unwrap_or_default() <= MAX_AGE);
            let request = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
            if let Err(e) = fs::remove_file(&path) {
                tracing::warn!(error = %e, "can't remove a handled request");
            }
            match request {
                Some(request) if fresh => Some(request),
                Some(_) => {
                    tracing::info!("dropped a stale request");
                    None
                }
                None => {
                    tracing::warn!("dropped an unreadable request");
                    None
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telephone_links_preserve_the_destination() {
        for (uri, expected) in [
            ("tel:+1-202-555-0100", "+12025550100"),
            ("TEL:%2B880%20(2).555-0100", "+88025550100"),
            ("tel:020 555 0100", "0205550100"),
        ] {
            assert_eq!(telephone_number(uri).as_deref(), Some(expected));
        }
        for uri in [
            "https:5550100",
            "tel:+",
            "tel://5550100",
            "tel:1+2",
            "tel:123;phone-context=+1",
            "tel:+12025550100;ext=12",
            "tel:5550100%0a",
            "tel:5550100%22",
            "tel:555%ZZ",
            "tel:*123%23",
        ] {
            assert_eq!(telephone_number(uri), None, "{uri}");
        }
    }

    fn text(to: &[&str], body: Option<&str>) -> Option<TextLink> {
        Some(TextLink { to: to.iter().map(|n| (*n).to_owned()).collect(), body: body.map(str::to_owned) })
    }

    #[test]
    fn text_links_name_who_and_what() {
        for (uri, expected) in [
            ("sms:+15105550101", text(&["+15105550101"], None)),
            ("sms:+15105550101?body=hello%20there", text(&["+15105550101"], Some("hello there"))),
            ("sms:+15105550101,+15105550102?body=hi", text(&["+15105550101", "+15105550102"], Some("hi"))),
            ("SMS:%2B1%20(510)%20555-0101", text(&["+15105550101"], None)),
            ("sms:5550100%2C5550101", text(&["5550100", "5550101"], None)),
            ("sms:5550100,", text(&["5550100"], None)),
            ("sms:5550100,555-0100", text(&["5550100"], None)),
            ("sms:5550100?subject=x&BODY=Line%0D%0Atwo", text(&["5550100"], Some("Line\ntwo"))),
            ("sms:5550100?body=caf%C3%A9", text(&["5550100"], Some("café"))),
            ("sms:5550100?body=1+1", text(&["5550100"], Some("1+1"))),
            ("sms:5550100?body=bell%07%1B", text(&["5550100"], Some("bell"))),
            ("sms:5550100?body=", text(&["5550100"], None)),
            ("sms:5550100?body=%20%0A", text(&["5550100"], None)),
            ("sms:5550100?body", text(&["5550100"], None)),
            ("sms:5550100?subject=hi", text(&["5550100"], None)),
            ("smsto:5550100", text(&["5550100"], None)),
            ("smsto:5550100?body=hi", text(&["5550100"], Some("hi"))),
            ("SMSTO:5550100:Meet%20at%206", text(&["5550100"], Some("Meet at 6"))),
            ("smsto:+15105550101:See you? Ok:", text(&["+15105550101"], Some("See you? Ok:"))),
        ] {
            assert_eq!(text_link(uri), expected, "{uri}");
        }
    }

    #[test]
    fn unclear_text_links_are_ignored() {
        use nectarlink_protocol::messages::sms::{MAX_RECIPIENTS, MAX_SEND_BYTES};

        let many = |n: usize| (0..n).map(|i| format!("55501{i:02}")).collect::<Vec<_>>().join(",");
        assert_eq!(
            text_link(&format!("sms:{}", many(MAX_RECIPIENTS))).map(|t| t.to.len()),
            Some(MAX_RECIPIENTS)
        );
        let long = "a".repeat(MAX_SEND_BYTES);
        assert_eq!(text_link(&format!("sms:5550100?body={long}")), text(&["5550100"], Some(long.as_str())));
        for uri in [
            "sms:".to_owned(),
            "smsto:".to_owned(),
            "sms:?body=hi".to_owned(),
            "sms:,".to_owned(),
            "sms:+".to_owned(),
            "sms://5550100".to_owned(),
            "sms:abc".to_owned(),
            "sms:1+2".to_owned(),
            "sms:5550100;phone-context=+1".to_owned(),
            "sms:5550100,abc".to_owned(),
            "sms:5550100%0a".to_owned(),
            "sms:5550100:hi".to_owned(),
            "sms:5550100?body=%FF".to_owned(),
            "smsto:5550100:%C3".to_owned(),
            "mms:5550100".to_owned(),
            "tel:5550100".to_owned(),
            "https:5550100".to_owned(),
            "5550100".to_owned(),
            format!("sms:{}", many(MAX_RECIPIENTS + 1)),
            format!("sms:5550100?body={long}a"),
        ] {
            assert_eq!(text_link(&uri), None, "{uri}");
        }
    }

    fn send(n: u8) -> Request {
        Request::Send {
            device: format!("device{n}"),
            paths: vec![PathBuf::from(format!(r"C:\files\{n} é.txt"))],
        }
    }

    #[test]
    fn requests_come_back_once_in_order() {
        let data = tempfile::tempdir().unwrap();
        assert!(drain(data.path()).is_empty(), "nothing queued yet");
        let task = Request::TaskNotify {
            device: Some("Pixel".into()),
            task: nectarlink_core::TaskNotify {
                id: "t1".into(),
                title: "cargo test".into(),
                active: true,
                elapsed_ms: 1_000,
                exit_code: None,
            },
        };
        let share = Request::Share {
            files: vec![PathBuf::from(r"C:\files\photo.png")],
            url: Some("https://example.com".into()),
            text: Some("note".into()),
            ask: true,
        };
        let jump = Request::Task { action: "find-phone".into() };
        let sms = Request::OpenMessages { to: vec!["+15105550101".into()], body: Some("hi".into()) };
        queue(data.path(), &send(1)).unwrap();
        queue(data.path(), &Request::Show).unwrap();
        queue(data.path(), &task).unwrap();
        queue(data.path(), &share).unwrap();
        queue(data.path(), &jump).unwrap();
        queue(data.path(), &sms).unwrap();
        queue(data.path(), &send(2)).unwrap();
        assert_eq!(drain(data.path()), vec![send(1), Request::Show, task, share, jump, sms, send(2)]);
        assert!(drain(data.path()).is_empty(), "drained");
    }

    #[test]
    fn unreadable_and_partial_files_are_skipped() {
        let data = tempfile::tempdir().unwrap();
        let dir = dir(data.path());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("1.json"), b"{not json").unwrap();
        fs::write(dir.join("2.tmp"), b"{}").unwrap();
        queue(data.path(), &Request::Show).unwrap();
        assert_eq!(drain(data.path()), vec![Request::Show]);
        assert!(!dir.join("1.json").exists(), "removed");
        assert!(dir.join("2.tmp").exists(), "a write in progress is left alone");
    }

    #[test]
    fn stale_requests_are_dropped() {
        let data = tempfile::tempdir().unwrap();
        queue(data.path(), &send(1)).unwrap();
        let path = fs::read_dir(dir(data.path())).unwrap().next().unwrap().unwrap().path();
        let old = SystemTime::now() - MAX_AGE - Duration::from_secs(5);
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert!(drain(data.path()).is_empty());
        assert!(!path.exists());
    }
}
