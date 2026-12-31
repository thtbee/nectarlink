// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether a window that shows a phone or another PC floats on niri.
//!
//! Niri tells a window its size and not whose choice that was: a tile's, or the
//! user's, who dragged the edge of a floating one. So the app asks niri, on the
//! socket it gives the programs it starts.

use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    sync::Mutex,
    time::Duration,
};

use serde_json::Value;

/// How long niri may take to answer. It does in under a millisecond.
const ANSWER: Duration = Duration::from_secs(2);
/// The most of an answer that's read: some hundred bytes a window.
const LONGEST: u64 = 4 * 1024 * 1024;

/// The windows to look for, by title, and whether the worker is running.
struct Looks {
    waiting: Vec<String>,
    running: bool,
}

impl Looks {
    /// True when a worker has to be started for it.
    fn push(&mut self, title: String) -> bool {
        if !self.waiting.contains(&title) {
            self.waiting.push(title);
        }
        !std::mem::replace(&mut self.running, true)
    }

    /// `None` once there's none left, when the worker stops.
    fn pop(&mut self) -> Option<String> {
        let next = (!self.waiting.is_empty()).then(|| self.waiting.remove(0));
        self.running = next.is_some();
        next
    }
}

static LOOKS: Mutex<Looks> = Mutex::new(Looks { waiting: Vec::new(), running: false });

/// A function of its own, so the lock is let go before the work.
fn next_look() -> Option<String> {
    LOOKS.lock().unwrap_or_else(|e| e.into_inner()).pop()
}

/// Tells `found` whether this app's window titled `title` floats, off the GUI
/// thread. Not at all when niri doesn't say, or there's no such window.
///
/// While one look is being answered, `found` of the first one gets the others' too.
pub(crate) fn look(title: String, found: impl Fn(String, bool) + Send + 'static) {
    if !LOOKS.lock().unwrap_or_else(|e| e.into_inner()).push(title) {
        return;
    }
    std::thread::spawn(move || {
        while let Some(title) = next_look() {
            let Some(socket) = std::env::var_os("NIRI_SOCKET") else { continue };
            match ask(Path::new(&socket)) {
                Ok(answer) => {
                    if let Some(floating) = floats(&answer, &title, std::process::id()) {
                        found(title, floating);
                    }
                }
                Err(error) => tracing::debug!(%error, "niri didn't say what windows there are"),
            }
        }
    });
}

/// Niri's windows: a request is a line of JSON, and so is the answer.
fn ask(socket: &Path) -> std::io::Result<String> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(ANSWER))?;
    stream.set_write_timeout(Some(ANSWER))?;
    stream.write_all(b"\"Windows\"\n")?;
    let mut answer = String::new();
    BufReader::new(stream.take(LONGEST)).read_line(&mut answer)?;
    Ok(answer)
}

/// Whether process `pid`'s window titled `title` floats. Two of that title only
/// when both do: a tile that sizes itself would leave a gap. `None` without one,
/// and from a niri that doesn't say (before 25.01).
fn floats(answer: &str, title: &str, pid: u32) -> Option<bool> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let mut ours = answer["Ok"]["Windows"]
        .as_array()?
        .iter()
        .filter(|w| w["title"].as_str() == Some(title) && w["pid"].as_u64() == Some(u64::from(pid)))
        .map(|w| w["is_floating"].as_bool())
        .peekable();
    ours.peek()?;
    ours.try_fold(true, |all, floating| Some(all && floating?))
}

#[cfg(test)]
mod tests {
    use super::*;

    // As niri 25.11 answers, without the fields that aren't read.
    const WINDOWS: &str = r#"{"Ok":{"Windows":[
        {"id":3,"title":"Pixel 9 · NectarLink","app_id":"nectarlink","pid":42,"workspace_id":1,"is_focused":true,"is_floating":true},
        {"id":4,"title":"NectarLink","app_id":"nectarlink","pid":42,"workspace_id":1,"is_focused":false,"is_floating":false},
        {"id":5,"title":"Studio · NectarLink","app_id":"nectarlink","pid":42,"workspace_id":1,"is_focused":false,"is_floating":true},
        {"id":6,"title":"Studio · NectarLink","app_id":"nectarlink","pid":42,"workspace_id":2,"is_focused":false,"is_floating":false},
        {"id":7,"title":"NectarLink","app_id":"kitty","pid":7,"workspace_id":2,"is_focused":false,"is_floating":true},
        {"id":8,"title":null,"app_id":null,"pid":null,"workspace_id":null,"is_focused":false,"is_floating":true}]}}"#;

    #[test]
    fn says_which_of_its_windows_float() {
        assert_eq!(floats(WINDOWS, "Pixel 9 · NectarLink", 42), Some(true));
        assert_eq!(floats(WINDOWS, "NectarLink", 42), Some(false), "not another program's window");
        assert_eq!(floats(WINDOWS, "Studio · NectarLink", 42), Some(false), "one of the two is a tile");
        assert_eq!(floats(WINDOWS, "Pixel 9 · NectarLink", 1), None);
        assert_eq!(floats(WINDOWS, "Gone", 42), None);
        let old = r#"{"Ok":{"Windows":[{"id":3,"title":"T","pid":42}]}}"#;
        assert_eq!(floats(old, "T", 42), None, "a niri that doesn't say");
        assert_eq!(floats(r#"{"Err":"error parsing request"}"#, "T", 42), None);
        assert_eq!(floats("", "T", 42), None);
    }

    #[test]
    fn asks_on_niris_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("niri.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let niri = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            (&stream).write_all(b"{\"Ok\":{\"Windows\":[]}}\n").unwrap();
            request
        });
        assert_eq!(ask(&path).unwrap(), "{\"Ok\":{\"Windows\":[]}}\n");
        assert_eq!(niri.join().unwrap(), "\"Windows\"\n");
        assert!(ask(&dir.path().join("none")).is_err());
    }

    #[test]
    fn one_worker_looks_for_each_window_once() {
        let mut looks = Looks { waiting: Vec::new(), running: false };
        assert!(looks.push("A".to_owned()), "the first one starts the worker");
        assert!(!looks.push("B".to_owned()));
        assert!(!looks.push("A".to_owned()));
        assert_eq!(looks.pop().as_deref(), Some("A"));
        assert!(!looks.push("A".to_owned()), "a window that changed since is looked for again");
        assert_eq!(looks.pop().as_deref(), Some("B"));
        assert_eq!(looks.pop().as_deref(), Some("A"));
        assert_eq!(looks.pop(), None);
        assert!(looks.push("A".to_owned()));
    }
}
