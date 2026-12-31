// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The clipboard through XWayland, for GNOME on Wayland. GNOME has no
//! data-control protocol (`data_control.rs`), and shows a Wayland app the
//! clipboard only while its window has focus. X11 apps get every copy from it,
//! focused or not: Mutter owns X11's CLIPBOARD for each copy a Wayland app
//! makes, and takes over what an X11 client puts there
//! (`src/x11/meta-x11-selection.c`, the same from GNOME 46 to 51).
//!
//! So this is an X11 client with one window nobody sees. It speaks the ICCCM's
//! selections: pieces of a big clip (`INCR`) both ways, but not `MULTIPLE`,
//! which a refusal answers.

use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
    Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// How long another app gets for the clipboard, or for the next piece of it.
const READ_TIMEOUT: Duration = Duration::from_secs(3);
/// More than this isn't something to carry between devices.
const MAX_READ: usize = 64 << 20;
/// The most that goes in one piece.
const PIECE: usize = 256 * 1024;
/// How long an app may take for a piece we sent it.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        TIMESTAMP,
        INCR,
        NECTARLINK_CLIPBOARD,
    }
}

type Contents = Arc<Vec<(Atom, String, Vec<u8>)>>;

/// What we put on the clipboard, while it's still there.
struct Owned {
    contents: Contents,
    mark: u64,
    since: u32,
}

/// A big clip on its way to an app, piece by piece.
struct Sending {
    to: Window,
    property: Atom,
    target: Atom,
    contents: Contents,
    sent: usize,
    last: Instant,
}

/// Someone who waits for what another app hands over in `window`.
struct Reading {
    window: Window,
    events: mpsc::Sender<Event>,
}

#[derive(Default)]
struct State {
    owned: Option<Owned>,
    marks: u64,
    sending: Vec<Sending>,
    reading: Vec<Reading>,
}

pub(super) struct Client {
    conn: RustConnection,
    atoms: Atoms,
    root: Window,
    window: Window,
    state: Mutex<State>,
    on_change: fn(),
}

impl Client {
    /// Connects to `display`, or the one this session names. GNOME starts XWayland for it if
    /// it isn't running, and keeps it while we're there.
    pub(super) fn connect(
        display: Option<&str>,
        on_change: fn(),
    ) -> Result<Client, Box<dyn std::error::Error>> {
        let (conn, screen) = RustConnection::connect(display)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        let window = small_window(&conn, root)?;
        // Its owner closing without a word empties the clipboard too.
        let changes = SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE;
        conn.xfixes_select_selection_input(window, atoms.CLIPBOARD, changes)?.check()?;
        Ok(Client { conn, atoms, root, window, state: Mutex::default(), on_change })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Answers other apps and tells of changes, until the connection ends.
    pub(super) fn run(&self) -> x11rb::errors::ConnectionError {
        loop {
            let handled = match self.conn.wait_for_event() {
                Ok(event) => self.handle(event),
                Err(e) => return e,
            };
            // An app that closed in the middle of a paste is no reason to stop.
            if let Err(error) = handled.and_then(|()| Ok(self.conn.flush()?)) {
                tracing::debug!(%error, "an X11 app's clipboard request went wrong");
            }
        }
    }

    fn handle(&self, event: Event) -> Result<(), ReplyOrIdError> {
        match event {
            Event::XfixesSelectionNotify(e) if e.selection == self.atoms.CLIPBOARD => {
                if e.owner != self.window {
                    (self.on_change)();
                } else if let Some(owned) = &mut self.state().owned {
                    owned.since = e.selection_timestamp;
                }
            }
            Event::SelectionClear(e) if e.owner == self.window && e.selection == self.atoms.CLIPBOARD => {
                let mut state = self.state();
                // We may have copied again since: then it's still ours.
                if self.conn.get_selection_owner(self.atoms.CLIPBOARD)?.reply()?.owner != self.window {
                    state.owned = None;
                }
            }
            Event::SelectionRequest(e) => self.answer(&e)?,
            Event::PropertyNotify(e) if e.state == Property::DELETE => self.send_next(e.window, e.atom)?,
            Event::PropertyNotify(e) => self.pass_on(e.window, event),
            Event::SelectionNotify(e) => self.pass_on(e.requestor, event),
            _ => {}
        }
        Ok(())
    }

    fn pass_on(&self, window: Window, event: Event) {
        if let Some(reading) = self.state().reading.iter().find(|r| r.window == window) {
            let _ = reading.events.send(event);
        }
    }

    // ---- What we put there ----

    /// Hands what's ours to an app that pastes it.
    fn answer(&self, ask: &SelectionRequestEvent) -> Result<(), ReplyOrIdError> {
        // Old clients leave the property to us.
        let property = if ask.property == x11rb::NONE { ask.target } else { ask.property };
        let given = self.give(ask, property)?;
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: ask.time,
            requestor: ask.requestor,
            selection: ask.selection,
            target: ask.target,
            property: if given { property } else { x11rb::NONE },
        };
        self.conn.send_event(false, ask.requestor, EventMask::NO_EVENT, answer)?;
        Ok(())
    }

    fn give(&self, ask: &SelectionRequestEvent, property: Atom) -> Result<bool, ReplyOrIdError> {
        let mut state = self.state();
        let Some(owned) = state.owned.as_ref().filter(|_| ask.selection == self.atoms.CLIPBOARD) else {
            return Ok(false);
        };
        let (to, replace) = (ask.requestor, PropMode::REPLACE);
        if ask.target == self.atoms.TARGETS {
            let own = [self.atoms.TARGETS, self.atoms.TIMESTAMP];
            let targets: Vec<Atom> = own.into_iter().chain(owned.contents.iter().map(|c| c.0)).collect();
            self.conn.change_property32(replace, to, property, AtomEnum::ATOM, &targets)?;
            return Ok(true);
        }
        if ask.target == self.atoms.TIMESTAMP {
            self.conn.change_property32(replace, to, property, AtomEnum::INTEGER, &[owned.since])?;
            return Ok(true);
        }
        let contents = Arc::clone(&owned.contents);
        let Some((_, _, bytes)) = contents.iter().find(|c| c.0 == ask.target) else { return Ok(false) };
        if bytes.len() <= self.piece() {
            self.conn.change_property8(replace, to, property, ask.target, bytes)?;
            return Ok(true);
        }
        // Too much for one request: it takes the property away for each piece.
        state.sending.retain(|s| s.last.elapsed() < SEND_TIMEOUT && (s.to, s.property) != (to, property));
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        self.conn.change_window_attributes(to, &watch)?;
        self.conn.change_property32(replace, to, property, self.atoms.INCR, &[bytes.len() as u32])?;
        let target = ask.target;
        state.sending.push(Sending { to, property, target, contents, sent: 0, last: Instant::now() });
        Ok(true)
    }

    fn piece(&self) -> usize {
        // Less what the request itself takes.
        self.conn.maximum_request_bytes().saturating_sub(64).min(PIECE)
    }

    /// The next piece of a big clip, once `to` has taken the last. An empty one ends it.
    fn send_next(&self, to: Window, property: Atom) -> Result<(), ReplyOrIdError> {
        let mut state = self.state();
        let Some(at) = state.sending.iter().position(|s| (s.to, s.property) == (to, property)) else {
            return Ok(());
        };
        let sending = &mut state.sending[at];
        let contents = Arc::clone(&sending.contents);
        let bytes = contents.iter().find(|c| c.0 == sending.target).map_or(&[][..], |c| &c.2);
        let rest = &bytes[sending.sent..];
        let piece = &rest[..rest.len().min(self.piece())];
        self.conn.change_property8(PropMode::REPLACE, to, property, sending.target, piece)?;
        sending.sent += piece.len();
        sending.last = Instant::now();
        if piece.is_empty() {
            state.sending.swap_remove(at);
            if !state.sending.iter().any(|s| s.to == to) {
                let done = ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT);
                self.conn.change_window_attributes(to, &done)?;
            }
        }
        Ok(())
    }

    /// Makes `contents`, as (type, data) pairs, the clipboard, and gives a mark of this copy
    /// for [`Self::clear_if_owned`].
    pub(super) fn write(&self, contents: Vec<(String, Vec<u8>)>) -> Option<u64> {
        self.try_write(contents).inspect_err(|error| tracing::debug!(%error, "can't copy")).ok().flatten()
    }

    fn try_write(&self, contents: Vec<(String, Vec<u8>)>) -> Result<Option<u64>, ReplyOrIdError> {
        let mut known = Vec::with_capacity(contents.len());
        for (mime, bytes) in contents {
            let atom = self.conn.intern_atom(false, mime.as_bytes())?.reply()?.atom;
            known.push((atom, mime, bytes));
        }
        // Held until it's known whose it is, so nobody is answered with the last one.
        let mut state = self.state();
        self.conn.set_selection_owner(self.window, self.atoms.CLIPBOARD, CURRENT_TIME)?;
        if self.conn.get_selection_owner(self.atoms.CLIPBOARD)?.reply()?.owner != self.window {
            return Ok(None);
        }
        state.marks += 1;
        let mark = state.marks;
        state.owned = Some(Owned { contents: Arc::new(known), mark, since: CURRENT_TIME });
        Ok(Some(mark))
    }

    /// Empties the clipboard if it's still our copy that `mark` stands for.
    ///
    /// Said in so many words, not by closing the window or the connection: GNOME puts a copy
    /// back whose app is gone, and leaves the clipboard empty after this
    /// (`meta-x11-selection.c`, "Replace with an empty owner").
    pub(super) fn clear_if_owned(&self, mark: u64) -> bool {
        let mut state = self.state();
        if state.owned.as_ref().is_none_or(|owned| owned.mark != mark) {
            return false;
        }
        state.owned = None;
        let cleared = self.conn.set_selection_owner(x11rb::NONE, self.atoms.CLIPBOARD, CURRENT_TIME);
        cleared.is_ok() && self.conn.flush().is_ok()
    }

    // ---- What's there ----

    /// The clipboard's types, one per line; empty when it holds nothing.
    pub(super) fn targets(&self) -> String {
        if let Some(owned) = &self.state().owned {
            return owned.contents.iter().map(|c| c.1.as_str()).collect::<Vec<_>>().join("\n");
        }
        let atoms = self.try_read(self.atoms.TARGETS).ok().flatten().unwrap_or_default();
        let names = atoms.as_chunks::<4>().0.iter().filter_map(|atom| {
            let atom = Atom::from_ne_bytes(*atom);
            let name = self.conn.get_atom_name(atom).ok()?.reply().ok()?.name;
            String::from_utf8(name).ok()
        });
        names.collect::<Vec<_>>().join("\n")
    }

    /// The clipboard's contents as `mime`.
    pub(super) fn read(&self, mime: &str) -> Option<Vec<u8>> {
        if let Some(owned) = &self.state().owned {
            return owned.contents.iter().find(|c| c.1 == mime).map(|c| c.2.clone());
        }
        let target = self.conn.intern_atom(false, mime.as_bytes()).ok()?.reply().ok()?.atom;
        self.try_read(target).inspect_err(|error| tracing::debug!(%error, "can't read a copy")).ok()?
    }

    /// In a window of its own each time: what comes too late for one read isn't the next one's.
    fn try_read(&self, target: Atom) -> Result<Option<Vec<u8>>, ReplyOrIdError> {
        let window = small_window(&self.conn, self.root)?;
        let (events, coming) = mpsc::channel();
        self.state().reading.push(Reading { window, events });
        let read = self.read_into(window, target, &coming);
        self.state().reading.retain(|r| r.window != window);
        self.conn.destroy_window(window)?;
        self.conn.flush()?;
        read
    }

    fn read_into(
        &self,
        window: Window,
        target: Atom,
        coming: &mpsc::Receiver<Event>,
    ) -> Result<Option<Vec<u8>>, ReplyOrIdError> {
        let place = self.atoms.NECTARLINK_CLIPBOARD;
        self.conn.convert_selection(window, self.atoms.CLIPBOARD, target, place, CURRENT_TIME)?;
        self.conn.flush()?;
        // The property is there before the answer: only what comes after that is a piece.
        loop {
            match coming.recv_timeout(READ_TIMEOUT) {
                Ok(Event::SelectionNotify(e)) if e.property == x11rb::NONE => return Ok(None),
                Ok(Event::SelectionNotify(_)) => break,
                Ok(_) => {}
                Err(_) => return Ok(None),
            }
        }
        let take = || self.conn.get_property(true, window, place, AtomEnum::ANY, 0, MAX_READ as u32 / 4);
        let whole = take()?.reply()?;
        if whole.type_ != self.atoms.INCR {
            return Ok((whole.bytes_after == 0).then_some(whole.value));
        }
        let mut bytes = Vec::new();
        loop {
            match coming.recv_timeout(READ_TIMEOUT) {
                Ok(Event::PropertyNotify(e)) if e.atom == place => {}
                Ok(_) => continue,
                Err(_) => return Ok(None),
            }
            let piece = take()?.reply()?;
            if piece.value.is_empty() {
                return Ok(Some(bytes));
            }
            if bytes.len() + piece.value.len() > MAX_READ {
                return Ok(None);
            }
            bytes.extend_from_slice(&piece.value);
        }
    }
}

/// A window nobody sees, for the clipboard to be asked for and answered with.
fn small_window(conn: &RustConnection, root: Window) -> Result<Window, ReplyOrIdError> {
    let window = conn.generate_id()?;
    let look = CreateWindowAux::new().override_redirect(1).event_mask(EventMask::PROPERTY_CHANGE);
    conn.create_window(0, window, root, -1, -1, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &look)?;
    Ok(window)
}

static ACTIVE: Mutex<Option<Arc<Client>>> = Mutex::new(None);

/// The connection, while there is one.
pub(super) fn active() -> Option<Arc<Client>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Follows the clipboard from here on: `on_ready` runs once it's connected, `on_change` for
/// every copy another app makes. When XWayland ends, it's started again by connecting to it;
/// where there's none, this returns and the clipboard goes on with focus only.
pub(super) fn follow(on_ready: fn(), on_change: fn()) {
    let mut tries = 0;
    while tries < 3 {
        match Client::connect(None, on_change) {
            Ok(client) => {
                let (client, started) = (Arc::new(client), Instant::now());
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&client));
                let error = std::thread::scope(|scope| {
                    // Beside it: what it reads comes in here.
                    let ready = std::thread::Builder::new().name("clipboard-ready".into());
                    if let Err(error) = ready.spawn_scoped(scope, on_ready) {
                        tracing::warn!(%error, "can't look at what's on the clipboard already");
                    }
                    client.run()
                });
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                tracing::info!(%error, "lost the X11 clipboard connection");
                tries = if started.elapsed() > Duration::from_secs(60) { 0 } else { tries + 1 };
            }
            Err(error) => {
                tracing::info!(%error, "no XWayland; the clipboard follows only with focus");
                tries += 1;
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use std::io::BufRead;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use x11rb::protocol::xfixes::SelectionEvent;

    use super::*;

    struct Server(Child, String);

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// An X server of our own, where Xvfb is installed.
    fn server() -> Option<Server> {
        let mut child = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "64x64x24", "-nolisten", "tcp"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut number = String::new();
        std::io::BufReader::new(child.stdout.take()?).read_line(&mut number).ok()?;
        Some(Server(child, format!(":{}", number.trim())))
    }

    fn client(server: &Server, on_change: fn()) -> Arc<Client> {
        let client = Arc::new(Client::connect(Some(&server.1), on_change).expect("connects"));
        let running = Arc::clone(&client);
        std::thread::spawn(move || running.run());
        client
    }

    /// Someone who sees each change of the clipboard's owner, as GNOME does.
    struct Watch(RustConnection);

    impl Watch {
        fn new(server: &Server) -> Watch {
            let (conn, screen) = RustConnection::connect(Some(&server.1)).unwrap();
            let window = small_window(&conn, conn.setup().roots[screen].root).unwrap();
            let clipboard = Atoms::new(&conn).unwrap().reply().unwrap().CLIPBOARD;
            conn.xfixes_query_version(5, 0).unwrap().reply().unwrap();
            let all = SelectionEventMask::SET_SELECTION_OWNER
                | SelectionEventMask::SELECTION_WINDOW_DESTROY
                | SelectionEventMask::SELECTION_CLIENT_CLOSE;
            conn.xfixes_select_selection_input(window, clipboard, all).unwrap().check().unwrap();
            Watch(conn)
        }

        /// How the clipboard came to have no owner.
        fn emptied(&self) -> SelectionEvent {
            loop {
                if let Event::XfixesSelectionNotify(e) = self.0.wait_for_event().unwrap()
                    && e.owner == x11rb::NONE
                {
                    return e.subtype;
                }
            }
        }
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_copy_goes_from_one_app_to_another_without_a_window_in_front() {
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        fn seen() {
            SEEN.fetch_add(1, Ordering::SeqCst);
        }
        let Some(server) = server() else {
            assert!(std::env::var_os("CI").is_none(), "CI installs Xvfb for this");
            eprintln!("no Xvfb here: not tested");
            return;
        };
        let (app, other) = (client(&server, seen), client(&server, || {}));
        assert_eq!(app.targets(), "", "nothing copied yet");
        assert_eq!(app.read("text/plain"), None);

        // Small, and one that takes several pieces.
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i / 7) as u8).collect();
        let copy = vec![("text/plain".to_owned(), b"Hi".to_vec()), ("image/png".to_owned(), big.clone())];
        let first = other.write(copy.clone()).expect("copied");
        until("the copy is noticed", || SEEN.load(Ordering::SeqCst) == 1);
        let targets = app.targets();
        assert!(targets.lines().any(|t| t == "text/plain") && targets.lines().any(|t| t == "image/png"));
        assert_eq!(app.read("text/plain").as_deref(), Some(&b"Hi"[..]));
        assert!(app.read("image/png").is_some_and(|got| got == big), "whole");
        assert_eq!(app.read("text/html"), None, "not offered");
        assert_eq!(other.read("text/plain").as_deref(), Some(&b"Hi"[..]), "its own");
        // The same again is a new copy.
        let second = other.write(copy).expect("copied");
        until("the second copy is noticed", || SEEN.load(Ordering::SeqCst) == 2);

        // Only the copy that's still there is cleared.
        assert!(!other.clear_if_owned(first));
        let ours = app.write(vec![("text/plain".to_owned(), b"code".to_vec())]).expect("copied");
        until("the other app's copy is gone", || other.read("text/plain").as_deref() == Some(&b"code"[..]));
        assert!(!other.clear_if_owned(second), "another app copied since");
        assert_eq!(SEEN.load(Ordering::SeqCst), 2, "our own copy isn't news");
        let watch = Watch::new(&server);
        assert!(app.clear_if_owned(ours));
        until("it's empty", || other.targets().is_empty());
        assert_eq!(watch.emptied(), SelectionEvent::SET_SELECTION_OWNER, "GNOME would put the code back");
    }
}
