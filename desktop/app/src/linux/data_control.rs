// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The clipboard through Wayland's `ext-data-control` protocol, which lets an
//! app use it without focus: a normal Wayland client only sees the clipboard
//! while one of its windows has focus. Compositors that offer it include KDE
//! Plasma and those built on wlroots; GNOME doesn't, and there [`x11_clipboard`]
//! stands in for it behind the same functions.

#![allow(unsafe_code)]

use std::io::Read;
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::x11_clipboard;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_device_v1::{
    self, EVT_DATA_OFFER_OPCODE, ExtDataControlDeviceV1,
};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_offer_v1::{
    self, ExtDataControlOfferV1,
};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1::{
    self, ExtDataControlSourceV1,
};

/// How long another app gets to hand over the clipboard.
const READ_TIMEOUT: Duration = Duration::from_secs(3);
/// More than this isn't something to carry between devices.
const MAX_READ: usize = 64 << 20;

type Contents = Arc<Vec<(String, Vec<u8>)>>;

struct Offer {
    proxy: ExtDataControlOfferV1,
    mimes: Vec<String>,
}

#[derive(Default)]
struct Selection {
    /// Offers announced, until the selection event says which one counts.
    pending: Vec<Offer>,
    current: Option<Offer>,
    /// What we offer while ours is the clipboard.
    source: Option<(ExtDataControlSourceV1, Contents)>,
    /// Which of our copies is still the clipboard.
    owned: Ownership,
}

/// Which of our copies is still the clipboard, so a one-time code comes off it
/// only while nothing was copied over it: the compositor cancels our source the
/// moment another app copies, whatever that app copied.
#[derive(Default)]
struct Ownership {
    held: Option<u64>,
    last: u64,
}

impl Ownership {
    /// We put a new copy on the clipboard: its mark.
    fn took(&mut self) -> u64 {
        self.last += 1;
        self.held = Some(self.last);
        self.last
    }

    /// Another copy replaced ours.
    fn lost(&mut self) {
        self.held = None;
    }

    /// Whether the copy `mark` stands for is still the clipboard.
    fn holds(&self, mark: u64) -> bool {
        self.held == Some(mark)
    }
}

struct Shared {
    conn: Connection,
    queue: QueueHandle<Handler>,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    selection: Mutex<Selection>,
}

impl Shared {
    fn selection(&self) -> MutexGuard<'_, Selection> {
        self.selection.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Handler {
    shared: Arc<Mutex<Option<Arc<Shared>>>>,
    on_change: fn(),
    /// Past the first selection, which is what was already on the clipboard.
    ready: bool,
}

impl Handler {
    fn with_selection<T>(&self, f: impl FnOnce(&mut Selection) -> T) -> Option<T> {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let mut selection = shared.selection();
        Some(f(&mut selection))
    }
}

struct ActiveSlot<T> {
    inner: Mutex<Option<Arc<T>>>,
}

impl<T> ActiveSlot<T> {
    const fn new() -> Self {
        Self { inner: Mutex::new(None) }
    }

    fn get(&self) -> Option<Arc<T>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn is_active(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    fn clear(&self, expected: &Arc<T>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, expected)) {
            *guard = None;
        }
    }

    /// Publishes `shared` only if `spawn` succeeds. Holds the slot lock across
    /// `spawn` so a failed spawn never publishes and a fast-exiting worker
    /// clears cleanly after publication.
    fn publish_with_spawn<F, E>(&self, shared: Arc<T>, spawn: F) -> bool
    where
        F: FnOnce(Arc<T>) -> Result<(), E>,
    {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return false;
        }
        if spawn(Arc::clone(&shared)).is_err() {
            return false;
        }
        *guard = Some(shared);
        true
    }
}

struct ActiveGuard(Arc<Shared>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.clear(&self.0);
    }
}

static ACTIVE: ActiveSlot<Shared> = ActiveSlot::new();

/// Connects, if this compositor offers the protocol. `on_change` runs on the
/// connection's own thread whenever the clipboard changes.
pub fn start(on_change: fn()) -> bool {
    let Ok(conn) = Connection::connect_to_env() else {
        return false;
    };
    let Ok((globals, mut queue)): Result<(GlobalList, _), _> = registry_queue_init::<Handler>(&conn) else {
        return false;
    };
    let qh = queue.handle();
    let (Ok(manager), Ok(seat)) = (
        globals.bind::<ExtDataControlManagerV1, _, _>(&qh, 1..=1, ()),
        globals.bind::<WlSeat, _, _>(&qh, 1..=1, ()),
    ) else {
        return false;
    };
    let device = manager.get_data_device(&seat, &qh, ());
    let shared =
        Arc::new(Shared { conn: conn.clone(), queue: qh, manager, device, selection: Mutex::default() });
    let slot = Arc::new(Mutex::new(Some(Arc::clone(&shared))));
    let mut handler = Handler { shared: slot, on_change, ready: false };
    // The first selection is what's already there: know it before anyone asks.
    if queue.roundtrip(&mut handler).is_err() {
        return false;
    }
    handler.ready = true;
    ACTIVE.publish_with_spawn(shared, |guard_shared| {
        std::thread::Builder::new()
            .name("clipboard-data-control".into())
            .spawn(move || {
                let _guard = ActiveGuard(guard_shared);
                loop {
                    if let Err(e) = queue.blocking_dispatch(&mut handler) {
                        tracing::warn!(error = %e, "lost the Wayland clipboard connection");
                        return;
                    }
                }
            })
            .map(drop)
    })
}

/// Whether the clipboard can be used without focus.
pub fn active() -> bool {
    ACTIVE.is_active() || x11_clipboard::active().is_some()
}

/// The current clipboard's types, one per line; empty when it holds nothing.
pub fn targets() -> Option<String> {
    if let Some(x11) = x11_clipboard::active() {
        return Some(x11.targets());
    }
    let shared = ACTIVE.get()?;
    let selection = shared.selection();
    Some(selection.current.as_ref().map(|o| o.mimes.join("\n")).unwrap_or_default())
}

/// The clipboard's contents as `mime`.
pub fn read(mime: &str) -> Option<Vec<u8>> {
    if let Some(x11) = x11_clipboard::active() {
        return x11.read(mime);
    }
    let shared = ACTIVE.get()?;
    let (reader, writer) = std::io::pipe().ok()?;
    {
        let selection = shared.selection();
        let offer = selection.current.as_ref()?;
        if !offer.mimes.iter().any(|m| m == mime) {
            return None;
        }
        offer.proxy.receive(mime.to_owned(), writer.as_fd());
    }
    shared.conn.flush().ok()?;
    // Ours is the only copy we can close: the reader sees the end of the data
    // when the app sending it closes its own.
    drop(writer);
    read_with_timeout(reader)
}

fn read_with_timeout(mut reader: std::io::PipeReader) -> Option<Vec<u8>> {
    use std::os::fd::AsRawFd;

    let deadline = Instant::now() + READ_TIMEOUT;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let mut pfd = libc::pollfd { fd: reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: `pfd` is one valid `pollfd`, and `reader` keeps its descriptor open.
        let ready = unsafe { libc::poll(&mut pfd, 1, left.as_millis() as libc::c_int) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if ready == 0 {
            return None;
        }
        match reader.read(&mut buf) {
            Ok(0) => return Some(out),
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if out.len() > MAX_READ {
                    return None;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Makes `contents`, as (type, data) pairs, the clipboard.
pub fn write(contents: Vec<(String, Vec<u8>)>) -> bool {
    write_owned(contents).is_some()
}

/// [`write`], giving a mark of this copy for [`clear_if_owned`].
pub fn write_owned(contents: Vec<(String, Vec<u8>)>) -> Option<u64> {
    if let Some(x11) = x11_clipboard::active() {
        return x11.write(contents);
    }
    let shared = ACTIVE.get()?;
    let source = shared.manager.create_data_source(&shared.queue, ());
    for (mime, _) in &contents {
        source.offer(mime.clone());
    }
    let mark = {
        let mut selection = shared.selection();
        if let Some((old, _)) = selection.source.replace((source.clone(), Arc::new(contents))) {
            old.destroy();
        }
        // Queue this request before another writer can destroy the source.
        shared.device.set_selection(Some(&source));
        selection.owned.took()
    };
    shared.conn.flush().is_ok().then_some(mark)
}

/// Empties the clipboard if it's still our copy that `mark` ([`write_owned`])
/// stands for: nothing was copied since, by anyone.
pub fn clear_if_owned(mark: u64) -> bool {
    if let Some(x11) = x11_clipboard::active() {
        return x11.clear_if_owned(mark);
    }
    let Some(shared) = ACTIVE.get() else {
        return false;
    };
    {
        let mut selection = shared.selection();
        if !selection.owned.holds(mark) {
            return false;
        }
        let Some((source, _)) = selection.source.take() else {
            return false;
        };
        selection.owned.lost();
        shared.device.set_selection(None);
        source.destroy();
    }
    shared.conn.flush().is_ok()
}

impl Dispatch<WlRegistry, GlobalListContents> for Handler {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Handler {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for Handler {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: <ExtDataControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Handler {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                state.with_selection(|s| s.pending.push(Offer { proxy: id, mimes: Vec::new() }));
            }
            ext_data_control_device_v1::Event::Selection { id } => {
                state.with_selection(|s| {
                    let chosen = id.and_then(|id| {
                        let at = s.pending.iter().position(|o| o.proxy == id)?;
                        Some(s.pending.swap_remove(at))
                    });
                    if let Some(old) = std::mem::replace(&mut s.current, chosen) {
                        old.proxy.destroy();
                    }
                });
                if state.ready {
                    (state.on_change)();
                }
            }
            // The primary selection isn't ours to follow, but its offer is ours to free.
            ext_data_control_device_v1::Event::PrimarySelection { id: Some(id) } => {
                state.with_selection(|s| s.pending.retain(|o| o.proxy != id));
                id.destroy();
            }
            _ => {}
        }
    }

    event_created_child!(Handler, ExtDataControlDeviceV1, [
        EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for Handler {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            state.with_selection(|s| {
                if let Some(pending) = s.pending.iter_mut().find(|o| o.proxy == *offer) {
                    pending.mimes.push(mime_type);
                }
            });
        }
    }
}

/// How long an app that pastes may stop reading before we give up on it.
const HAND_OVER_WAIT: Duration = Duration::from_secs(10);

/// Writes `bytes` into the pipe `to`, which another program made: it can be a
/// non-blocking one (Sway's for X11 apps), where a full pipe is an error, and
/// its reader can stop reading. Gives up after `wait` without progress.
fn hand_over(to: &std::fs::File, bytes: &[u8], wait: Duration) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    use std::os::fd::AsRawFd;
    let wait = wait.as_millis().try_into().unwrap_or(libc::c_int::MAX);
    // As much as a pipe that has room takes without blocking (PIPE_BUF).
    for mut chunk in bytes.chunks(4096) {
        while !chunk.is_empty() {
            let mut fd = libc::pollfd { fd: to.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
            // SAFETY: one live pollfd for an open descriptor.
            if unsafe { libc::poll(&mut fd, 1, wait) } == 0 {
                return Err(ErrorKind::TimedOut.into());
            }
            match (&*to).write(chunk) {
                Ok(0) => return Err(Error::from(ErrorKind::WriteZero)),
                Ok(n) => chunk = &chunk[n..],
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

impl Dispatch<ExtDataControlSourceV1, ()> for Handler {
    fn event(
        state: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                let contents = state.with_selection(|s| {
                    s.source.as_ref().filter(|(ours, _)| ours == source).map(|(_, c)| Arc::clone(c))
                });
                let Some(Some(contents)) = contents else {
                    return;
                };
                // Off this thread: a pipe holds only so much, and an app may read
                // what we're offering while this connection has more to do.
                let _ = std::thread::Builder::new().name("clipboard-send".into()).spawn(move || {
                    if let Some((_, bytes)) = contents.iter().find(|(mime, _)| *mime == mime_type)
                        && let Err(error) = hand_over(&std::fs::File::from(fd), bytes, HAND_OVER_WAIT)
                    {
                        tracing::debug!(%error, "an app didn't take the whole clipboard");
                    }
                });
            }
            ext_data_control_source_v1::Event::Cancelled => {
                state.with_selection(|s| {
                    if s.source.as_ref().is_some_and(|(ours, _)| ours == source) {
                        s.source = None;
                        s.owned.lost();
                    }
                });
                source.destroy();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_clip_goes_through_a_non_blocking_pipe_whole() {
        use std::os::fd::{AsRawFd, OwnedFd};
        let (mut reader, writer) = std::io::pipe().unwrap();
        let writer = std::fs::File::from(OwnedFd::from(writer));
        // SAFETY: sets a flag on our own descriptor.
        unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        let clip: Vec<u8> = (0..1_000_000u32).map(|i| i as u8).collect();
        let sent = clip.clone();
        let sender = std::thread::spawn(move || hand_over(&writer, &sent, Duration::from_secs(5)));
        let mut got = Vec::new();
        reader.read_to_end(&mut got).unwrap();
        sender.join().unwrap().unwrap();
        assert!(got == clip, "{} bytes", got.len());

        // A reader that never reads isn't waited for.
        let (_reader, writer) = std::io::pipe().unwrap();
        let writer = std::fs::File::from(OwnedFd::from(writer));
        let stuck = hand_over(&writer, &clip, Duration::from_millis(50)).unwrap_err();
        assert_eq!(stuck.kind(), std::io::ErrorKind::TimedOut);
    }

    #[test]
    fn our_copy_is_ours_until_another_replaces_it() {
        let mut owned = Ownership::default();
        let code = owned.took();
        assert!(owned.holds(code), "nothing copied since: cleared");
        // Another app copies anything, the same code included: the compositor
        // cancels our source.
        owned.lost();
        assert!(!owned.holds(code), "the other copy stays");
    }

    #[test]
    fn a_later_copy_of_ours_isnt_cleared_for_an_earlier_one() {
        let mut owned = Ownership::default();
        let first = owned.took();
        let second = owned.took();
        assert!(!owned.holds(first));
        assert!(owned.holds(second));
    }

    #[test]
    fn active_slot_tracks_spawn_failure_and_dispatch_exit() {
        let slot: ActiveSlot<u32> = ActiveSlot::new();
        assert!(!slot.is_active());

        // Failed spawn must never publish liveness.
        let failed = Arc::new(1u32);
        assert!(!slot.publish_with_spawn(failed, |_| Err::<(), _>("spawn failed")));
        assert!(!slot.is_active());
        assert!(slot.get().is_none());

        // Successful spawn publishes liveness; duplicate start is rejected while live.
        let first = Arc::new(2u32);
        assert!(slot.publish_with_spawn(Arc::clone(&first), |_| Ok::<(), ()>(())));
        assert!(slot.is_active());
        assert!(!slot.publish_with_spawn(Arc::new(3u32), |_| Ok::<(), ()>(())));

        // Dispatch exit clears liveness so reads route to fallback and restart is possible.
        slot.clear(&first);
        assert!(!slot.is_active());
        assert!(slot.get().is_none());

        // A stale worker cannot clear a newer active instance.
        let second = Arc::new(4u32);
        assert!(slot.publish_with_spawn(Arc::clone(&second), |_| Ok::<(), ()>(())));
        slot.clear(&first);
        assert!(slot.is_active());
        slot.clear(&second);
        assert!(!slot.is_active());
    }
}
