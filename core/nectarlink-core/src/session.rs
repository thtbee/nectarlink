// SPDX-License-Identifier: MPL-2.0
//! One authenticated session with a paired device: the hello handshake, the
//! control stream, request/response correlation and the heartbeat.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use iroh::endpoint::{Connection, PathEventStream, RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, MAX_FRAME_PREFIX_LEN, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
    ProtocolError, encode_frame_prefix, messages::*, negotiate_version, read_frame, read_frame_buf,
    write_frame,
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::{
    Error, Result,
    error::Side,
    events::{ConnectionPath, LinkState, NodeEvent},
    node::{NetworkChange, Shared},
};

#[path = "wake.rs"]
pub(crate) mod wake;

pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the round-trip time shown for a peer is brought up to date.
/// A link that dropped is QUIC's to notice too (`IDLE_TIMEOUT` in node/mod.rs).
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
/// How often each side looks for a sign of life from the other. Packets that
/// arrived since the last look, QUIC's keepalives included, are one, so a
/// healthy link sends no pings of its own: those only added packets to what
/// QUIC already sends. A window with nothing is probed with a ping, as
/// before. It must be clearly longer than QUIC's keep-alive interval
/// (`KEEP_ALIVE_INTERVAL` in node/mod.rs): a keepalive comes a little after 5 s,
/// and a window of exactly 5 s sometimes caught none and pinged for nothing.
/// A peer that's gone is found in about 11.5 to 18.5 s (one silent window,
/// then the 3 s ping and its 1.5 s retry), as before. A link that rests
/// ([`rest`]) carries nothing for longer, and only an answer that stays out counts.
const EVIDENCE_WINDOW: Duration = Duration::from_secs(7);
const _: () = assert!(EVIDENCE_WINDOW.as_millis() >= crate::node::KEEP_ALIVE_INTERVAL.as_millis() + 2000);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(3000);
const HEARTBEAT_RETRY_TIMEOUT: Duration = Duration::from_millis(1500);
/// This many requests in a row without an answer, and nothing read from the control
/// stream since, make the heartbeat ask whether the stream still moves: QUIC's own packets
/// keep arriving while it's stuck, so they say nothing about it.
const UNANSWERED_LIMIT: u32 = 3;
/// How long that question waits, well past what a full link holds an answer up.
const STUCK_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a newly selected path stays in place before `LinkChanged` is
/// emitted, so brief flapping during a network switch doesn't spam the UI.
const PATH_CHANGE_DEBOUNCE: Duration = Duration::from_millis(150);
/// How long a cable that went in, or a session that began beside one, is shown as on the cable
/// before it's looked at what really carries the data: moving there takes a moment.
const CABLE_SETTLES_WITHIN: Duration = Duration::from_secs(3);
const OUTBOX_CAPACITY: usize = 256;
/// How long a full outbox may stand still, with the other side taking nothing at all, until
/// the session counts as stuck. Longer than the heartbeat takes to find a peer that's gone,
/// so a link that only went silent is left to that.
const STANDSTILL_LIMIT: Duration = Duration::from_secs(20);
/// The same over a relay or Bluetooth, where a large transfer beside it can hold messages up.
const STANDSTILL_LIMIT_SLOW: Duration = Duration::from_secs(60);
/// How often a full outbox is looked at.
const STANDSTILL_LOOK: Duration = Duration::from_secs(1);

/// QUIC close code used when a duplicate connection is dropped.
pub(crate) const CLOSE_DUPLICATE: u32 = 100;
/// QUIC close code for a normal shutdown.
pub(crate) const CLOSE_NORMAL: u32 = 0;

mod dispatch;
mod handshake;
mod intake;
mod paths;
mod rest;
pub(crate) mod rules;
mod streams;

use dispatch::*;
pub(crate) use handshake::*;
pub(crate) use intake::MessageMemory;
use intake::{Pace, is_live};
pub use paths::*;
pub(crate) use rest::*;
pub(crate) use streams::*;

/// Runs a session's end once its task is over, normally or by a panic: cancels its
/// work, fails the requests still waiting, then `on_end`.
///
/// A task dropped unfinished without a panic means the runtime is shutting down: then
/// only its work is cancelled, since `on_end` starts more work, which can't run then.
struct SessionEnd<F: FnOnce(Arc<Session>)> {
    session: Option<Arc<Session>>,
    on_end: Option<F>,
    finished: bool,
}

impl<F: FnOnce(Arc<Session>)> Drop for SessionEnd<F> {
    fn drop(&mut self) {
        let (Some(s), Some(on_end)) = (self.session.take(), self.on_end.take()) else { return };
        s.cancel.cancel();
        // Fail any requests still waiting for a reply.
        s.pending.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let panicked = std::thread::panicking();
        if !self.finished && !panicked {
            return;
        }
        if panicked {
            tracing::error!(peer = %s.peer.short(), "session ended by a panic");
        } else {
            tracing::debug!(peer = %s.peer.short(), "session ended");
        }
        on_end(s);
    }
}

/// Numbers sessions in the order they're made, process-wide ([`Session::epoch`]).
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

/// A live session. Cheap to share; dropping the last handle does not close
/// the connection (call [`Session::close`]).
pub(crate) struct Session {
    pub peer: DeviceId,
    /// From this connection's hello, not a previous connection's saved capabilities.
    pub clip_no_history: bool,
    /// This session's number: a session that replaces another, even on the
    /// same path with no "offline" between, has a different one
    /// ([`crate::Node::session_epoch`]).
    pub(crate) epoch: u64,
    /// It took over from one that still worked ([`crate::Node::session_carried_on`]).
    pub(crate) carries_on: AtomicBool,
    /// See [`Session::note_goes_along`].
    goes_along: AtomicBool,
    /// See [`Session::goes_on_trying`].
    tries_cable: Mutex<Option<std::net::SocketAddr>>,
    /// See [`Session::begins_hotspot_look`].
    looks_for_hotspot: AtomicBool,
    /// See [`Session::network_addr`].
    network_addr: Mutex<Option<std::net::SocketAddr>>,
    /// Within [`CABLE_SETTLES_WITHIN`] of its start, or of a cable going in.
    settling: AtomicBool,
    /// A cable went in: it settles anew.
    cable_went_in: tokio::sync::Notify,
    /// Who opened the connection; used to resolve duplicate connections.
    pub dialer: DeviceId,
    pub conn: Connection,
    pub(crate) ring_command: tokio::sync::Mutex<()>,
    outbox: mpsc::Sender<Envelope>,
    /// Moves on with each message the writer takes and each piece of one the other side
    /// has room for ([`wait_for_room`]).
    written: AtomicU64,
    pending: Mutex<HashMap<u64, Waiter>>,
    next_id: AtomicU64,
    rtt_ms: AtomicU32,
    /// Whether the link goes quiet for a phone that sleeps.
    rest: Rest,
    /// Heartbeat pings sent on this session ([`Node::heartbeat_pings`]).
    pub(crate) heartbeat_pings: std::sync::atomic::AtomicU64,
    pub(crate) started: Instant,
    last_rx_ms: AtomicU64,
    /// Requests in a row that ran out of time with nothing read since they were sent.
    unanswered: std::sync::atomic::AtomicU32,
    usb_bridge_ports: Arc<Mutex<HashMap<u16, DeviceId>>>,
    usb_peers: Arc<Mutex<HashMap<DeviceId, (std::net::SocketAddr, CancellationToken)>>>,
    bt_bridge_ports: Arc<Mutex<HashSet<u16>>>,
    /// This device's networks, to tell a USB network path ([`Session::path`]).
    local_nets: Arc<crate::usb_net::LocalNetworks>,
    /// Serializes notification snapshots, posts, removals, and hold changes on
    /// this session so `sent_icons`/`sent_pictures` and hold state match the
    /// order frames hit the control stream.
    pub(crate) notify_send: tokio::sync::Mutex<()>,
    /// Apps whose notification icon this peer already got.
    sent_icons: crate::notifications::SentIcons,
    /// Phone side: a fingerprint of the picture and avatars this peer last
    /// got with each notification, by key.
    sent_pictures: crate::notifications::SentPictures,
    /// Serializes media snapshots and remembers the artwork queued for this device.
    pub(crate) sent_art: tokio::sync::Mutex<crate::media::SentArt>,
    /// This peer asked for no notifications for now. Ends with the session: a
    /// PC that's still locked says so again when it reconnects.
    notifications_held: std::sync::atomic::AtomicBool,
    /// Phone side: this phone holds its notifications for this PC while it's
    /// away from it (`crate::proximity`), apart from the PC's own hold.
    proximity_held: std::sync::atomic::AtomicBool,
    /// This PC's mouse on that device, and that PC's on this one.
    pub(crate) pointer_out: crate::pointer::Outgoing,
    pub(crate) pointer_in: Mutex<Option<Arc<crate::pointer::Incoming>>>,
    /// How late what that device types gets here ([`crate::typed_late`]).
    pub(crate) typed: Mutex<nectarlink_protocol::typed_late::Arrivals>,
    /// What the control stream carried, by message type ([`crate::traffic`]).
    pub(crate) traffic: crate::traffic::Traffic,
    /// Lets the session's task run ([`Session::start`]).
    registered: tokio::sync::Notify,
    pub(crate) cancel: CancellationToken,
    /// The short visit of a sleeping iPhone, not a session.
    visit: AtomicBool,
    /// What this device said it holds on the peer ([`crate::remote::hold`]).
    pub(crate) hold: crate::remote::HoldSent,
    /// This side closed it because the connection had gone ([`Session::was_cut`]).
    lost: AtomicBool,
    /// The first code and reason this side closed the session with
    /// ([`Session::close`]), which QUIC doesn't keep for a local close.
    closed_with: Mutex<Option<(u32, String)>>,
}

/// A request waiting for its reply.
struct Waiter {
    reply: oneshot::Sender<Envelope>,
    /// Set (under the `pending` lock) once the writer takes the request to
    /// write it on the stream. From then on it may reach the peer.
    taken: Arc<AtomicBool>,
}

struct PendingReply<'a> {
    session: &'a Session,
    id: u64,
    taken: Arc<AtomicBool>,
    cancel_unlock: bool,
    done: bool,
}

impl PendingReply<'_> {
    /// Stops waiting and says whether the request may have reached the peer.
    /// One the writer hadn't taken yet never goes out after this: with its
    /// waiter gone, the writer leaves it out.
    fn finish(&mut self) -> bool {
        if self.done {
            return self.taken.load(Ordering::Relaxed);
        }
        self.done = true;
        let (unanswered, sent) = {
            let mut pending = self.session.pending.lock().unwrap_or_else(|e| e.into_inner());
            (pending.remove(&self.id).is_some(), self.taken.load(Ordering::Relaxed))
        };
        if unanswered
            && sent
            && self.cancel_unlock
            && let Ok(cancel) = Envelope::new(types::LINUX_UNLOCK_CANCEL, &self.id)
            && let Err(mpsc::error::TrySendError::Full(cancel)) = self.session.outbox.try_send(cancel)
        {
            let outbox = self.session.outbox.clone();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _ = outbox.send(cancel).await;
                });
            } else {
                self.session.close(CLOSE_NORMAL, b"phone unlock cancelled");
            }
        }
        sent
    }
}

impl Drop for PendingReply<'_> {
    fn drop(&mut self) {
        self.finish();
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("peer", &self.peer)
            .field("dialer", &self.dialer)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Spawns the session's tasks, which wait for [`Session::start`]. `on_end`
    /// runs once when the session ends, for any reason.
    pub(crate) fn spawn(
        shared: &Arc<Shared>,
        conn: Connection,
        dialer: DeviceId,
        (send, recv): (SendStream, RecvStream),
        clip_no_history: bool,
        may_rest: bool,
        on_end: impl FnOnce(Arc<Session>) + Send + 'static,
    ) -> Arc<Session> {
        let peer = crate::device_id(&conn.remote_id());
        // Start from QUIC's estimate (from the handshake) until the first
        // heartbeat measures the round trip end to end.
        let initial_rtt = conn
            .paths()
            .iter()
            .find(|p| p.is_selected())
            .map_or(0, |p| p.rtt().as_millis().min(u128::from(u32::MAX)) as u32);
        // (`transport_rtt_ms` reads the same, once the session exists.)
        let (outbox, outbox_rx) = mpsc::channel(OUTBOX_CAPACITY);
        let session = Arc::new(Session {
            peer,
            clip_no_history,
            epoch: NEXT_EPOCH.fetch_add(1, Ordering::Relaxed),
            carries_on: AtomicBool::new(false),
            goes_along: AtomicBool::new(false),
            tries_cable: Mutex::new(None),
            looks_for_hotspot: AtomicBool::new(false),
            network_addr: Mutex::new(None),
            settling: AtomicBool::new(true),
            cable_went_in: Default::default(),
            dialer,
            conn,
            ring_command: Default::default(),
            outbox,
            written: AtomicU64::new(0),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            rtt_ms: AtomicU32::new(initial_rtt),
            rest: Rest::new(may_rest),
            heartbeat_pings: std::sync::atomic::AtomicU64::new(0),
            started: Instant::now(),
            last_rx_ms: AtomicU64::new(0),
            unanswered: std::sync::atomic::AtomicU32::new(0),
            usb_bridge_ports: shared.usb_bridge_ports.clone(),
            usb_peers: shared.usb_peers.clone(),
            bt_bridge_ports: shared.bt_bridge_ports.clone(),
            local_nets: shared.local_nets.clone(),
            notify_send: Default::default(),
            sent_icons: Default::default(),
            sent_pictures: Default::default(),
            sent_art: Default::default(),
            notifications_held: Default::default(),
            proximity_held: Default::default(),
            pointer_out: Default::default(),
            pointer_in: Default::default(),
            typed: Default::default(),
            traffic: Default::default(),
            registered: tokio::sync::Notify::new(),
            cancel: shared.cancel.child_token(),
            visit: AtomicBool::new(false),
            hold: Default::default(),
            lost: AtomicBool::new(false),
            closed_with: Mutex::new(None),
        });

        let weak = Arc::downgrade(shared);
        let s = session.clone();
        tokio::spawn(async move {
            let cancel = s.cancel.clone();
            // Ends the session however this task ends: normally, or by a panic in one of
            // its parts, which would otherwise leave a dead session registered as live.
            let mut end = SessionEnd { session: Some(s.clone()), on_end: Some(on_end), finished: false };
            let started = tokio::select! {
                _ = s.registered.notified() => true,
                _ = cancel.cancelled() => false,
                _ = s.conn.closed() => false,
            };
            if started {
                tokio::select! {
                    _ = cancel.cancelled() => {}
                    _ = writer(&s, send, outbox_rx, &weak) => {}
                    _ = reader(&s, recv, &weak) => {}
                    _ = report_traffic(&s) => {}
                    _ = heartbeat(&s, &weak) => {}
                    _ = watch_paths(&s, &weak) => {}
                    _ = streams(&s, &weak) => {}
                    _ = datagrams(&s, &weak), if !s.is_visit() => {}
                    _ = s.conn.closed() => {}
                }
            }
            end.finished = true;
        });
        session
    }

    /// Lets the session run, once the node has registered it and said the
    /// peer is online. The peer's side may have registered first and already
    /// be sending what it sends on connect; handled earlier, those events
    /// would come before the `LinkChanged` that says the peer is online, and
    /// an app waiting for that would miss them.
    pub(crate) fn start(&self) {
        self.registered.notify_one();
    }

    /// [`Session::start`] for the short visit of a sleeping iPhone (`node/visit.rs`), which
    /// takes only what that's for.
    pub(crate) fn start_visit(&self) {
        self.visit.store(true, Ordering::Release);
        self.start();
    }

    pub(crate) fn is_visit(&self) -> bool {
        self.visit.load(Ordering::Acquire)
    }

    pub fn rtt_ms(&self) -> u32 {
        self.rtt_ms.load(Ordering::Relaxed)
    }

    pub(crate) fn touch_rx(&self) {
        let elapsed = self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        self.last_rx_ms.store(elapsed, Ordering::Relaxed);
        self.unanswered.store(0, Ordering::Relaxed);
    }

    /// Whether the control stream may be stuck ([`UNANSWERED_LIMIT`]).
    fn may_be_stuck(&self) -> bool {
        self.unanswered.load(Ordering::Relaxed) >= UNANSWERED_LIMIT
    }

    pub(crate) fn rx_since(&self, since: Instant) -> bool {
        let since_ms = since
            .checked_duration_since(self.started)
            .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64);
        self.last_rx_ms.load(Ordering::Relaxed) > since_ms
    }

    /// How long since a control message was last received on this session.
    pub(crate) fn quiet_for(&self) -> Duration {
        let now_ms = self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let last = self.last_rx_ms.load(Ordering::Relaxed);
        Duration::from_millis(now_ms.saturating_sub(last))
    }

    fn is_tunnel_addr(&self, addr: &std::net::SocketAddr) -> bool {
        addr.ip().to_canonical().is_loopback()
            && self.usb_bridge_ports.lock().unwrap_or_else(|e| e.into_inner()).get(&addr.port())
                == Some(&self.peer)
    }

    fn is_bt_addr(&self, addr: &std::net::SocketAddr) -> bool {
        self.is_tunnel_addr(addr)
            && self.bt_bridge_ports.lock().unwrap_or_else(|e| e.into_inner()).contains(&addr.port())
    }

    pub(crate) fn is_usb_addr(&self, addr: &std::net::SocketAddr) -> bool {
        self.is_tunnel_addr(addr) && !self.is_bt_addr(addr)
    }

    /// A tunnel over a USB cable (a Bluetooth link doesn't count).
    fn has_usb_tunnel(&self) -> bool {
        let tunnel =
            self.usb_peers.lock().unwrap_or_else(|e| e.into_inner()).get(&self.peer).map(|(a, _)| a.port());
        tunnel.is_some_and(|port| {
            !self.bt_bridge_ports.lock().unwrap_or_else(|e| e.into_inner()).contains(&port)
        })
    }

    /// Ends the USB tunnel to this peer, if it has one, so the watcher opens a new one.
    pub(crate) fn recycle_usb_tunnel(&self) {
        if !self.has_usb_tunnel() {
            return;
        }
        let token =
            self.usb_peers.lock().unwrap_or_else(|e| e.into_inner()).get(&self.peer).map(|(_, t)| t.clone());
        if let Some(token) = token {
            tracing::info!(peer = %self.peer.short(), "closing the USB tunnel of a dead session");
            token.cancel();
        }
    }

    pub(crate) fn uses_usb_bridge_port(&self, port: u16) -> bool {
        self.usb_peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.peer)
            .is_some_and(|(addr, _)| addr.port() == port)
            || self.conn.paths().iter().any(|p| {
                matches!(
                    p.remote_addr(),
                    iroh::TransportAddr::Ip(addr) if addr.port() == port && self.is_tunnel_addr(addr)
                )
            })
    }

    /// Whether iroh can keep this session running without the tunnel at `tunnel`:
    /// either a non-tunnel path is selected, or (when iroh has not marked any
    /// path selected) the connection still has an open path other than `tunnel`.
    pub(crate) fn selected_path_avoids(&self, tunnel: std::net::SocketAddr) -> bool {
        let paths = self.conn.paths();
        paths_avoid_tunnel(paths.iter().map(|p| (is_tunnel_path(p.remote_addr(), tunnel), p.is_selected())))
    }

    /// Whether iroh's active path is the tunnel at `tunnel`: either `tunnel` is
    /// selected, or no path is marked selected and `tunnel` is the only open path.
    pub(crate) fn selected_path_uses(&self, tunnel: std::net::SocketAddr) -> bool {
        let paths = self.conn.paths();
        paths_use_tunnel(paths.iter().map(|p| (is_tunnel_path(p.remote_addr(), tunnel), p.is_selected())))
    }

    /// Whether it runs over the cable's tunnel at `tunnel`, or over USB tethering.
    pub(crate) fn is_on_cable(&self, tunnel: std::net::SocketAddr) -> bool {
        self.selected_path_uses(tunnel) || self.path() == ConnectionPath::UsbNetwork
    }

    /// Notes that one goes on trying to get this session onto the cable at `tunnel`. False when
    /// another does already.
    pub(crate) fn goes_on_trying(&self, tunnel: std::net::SocketAddr) -> bool {
        self.tries_cable.lock().unwrap_or_else(|e| e.into_inner()).replace(tunnel) != Some(tunnel)
    }

    pub(crate) fn stops_trying(&self, tunnel: std::net::SocketAddr) {
        self.tries_cable.lock().unwrap_or_else(|e| e.into_inner()).take_if(|its| *its == tunnel);
    }

    /// Whether this device dialed the session, so it's the one that opens paths.
    pub(crate) fn dialed(&self) -> bool {
        self.conn.side().is_client()
    }

    /// Opens a path to `addr` beside the ones the session has. Only the side that dialed
    /// can; [`crate::path_choice`] then says which one is used. Returns whether it opened.
    pub(crate) async fn open_path(&self, addr: std::net::SocketAddr, within: Duration) -> bool {
        self.dialed() && tokio::time::timeout(within, self.conn.open_path(addr)).await.unwrap_or(false)
    }

    /// The addresses the peer says are its own, over the connection itself. Only the side that
    /// dialed hears them: none on the other.
    pub(crate) fn addrs_it_named(&self) -> Vec<std::net::SocketAddr> {
        self.conn.addrs_remote_named()
    }

    /// Notes that one looks for the peer over a hotspot. False when another does already.
    pub(crate) fn begins_hotspot_look(&self) -> bool {
        !self.looks_for_hotspot.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn ends_hotspot_look(&self) {
        self.looks_for_hotspot.store(false, Ordering::Release);
    }

    /// The peer said on this session that it takes it along when a cable goes in or out
    /// (`hello.update.usb_only`). Returns whether that's news.
    pub(crate) fn note_goes_along(&self) -> bool {
        !self.goes_along.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn goes_along(&self) -> bool {
        self.goes_along.load(Ordering::Acquire)
    }

    /// With USB only on and a cable's tunnel in use, looks for no other way: the one that
    /// dialed would open it for the other device too, which may use it as the cable dies.
    pub(crate) fn settle_ways(&self, shared: &Shared) {
        let on_cable = self.selected_ip_path().is_some_and(|(_, on_cable)| on_cable);
        self.conn.set_stays(shared.usb_only() && on_cable);
    }

    /// Remembers the network address in use, to go back to once a cable is pulled.
    fn note_network_addr(&self) {
        let paths = self.conn.paths();
        let used = paths.iter().find(|p| p.is_selected()).and_then(|p| direct_ip_addr(p.remote_addr()));
        if let Some(addr) = used.filter(|addr| !self.is_tunnel_addr(addr)) {
            *self.network_addr.lock().unwrap_or_else(|e| e.into_inner()) = Some(addr);
        }
    }

    /// The last network address in use, `None` when it's been on a cable all along.
    pub(crate) fn network_addr(&self) -> Option<std::net::SocketAddr> {
        *self.network_addr.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a path over a relay is open, in use or not.
    pub(crate) fn relay_open(&self) -> bool {
        self.conn.paths().iter().any(|p| p.is_relay())
    }

    /// Closes the path through the tunnel at `tunnel`, if there's another. Only the side
    /// that dialed does.
    pub(crate) fn close_path(&self, tunnel: std::net::SocketAddr) {
        if self.conn.side().is_client() {
            self.conn.close_path(tunnel);
        }
    }

    pub(crate) fn relay_url(&self) -> Option<iroh::RelayUrl> {
        if self.has_usb_tunnel() {
            return None;
        }
        let paths = self.conn.paths();
        let path = paths.iter().find(|p| p.is_selected()).or_else(|| paths.iter().next())?;
        match path.remote_addr() {
            iroh::TransportAddr::Relay(url) => Some(url.clone()),
            _ => None,
        }
    }

    /// Whether the connection runs over Bluetooth now: only light messages,
    /// no streams and no datagrams.
    pub fn on_bluetooth(&self) -> bool {
        // Asked for every stream and datagram: no need to tell a USB network from the LAN.
        self.classify(false) == ConnectionPath::Bluetooth
    }

    /// The way the two are connected, for what goes by how near the other device is and for
    /// what may run. With a cable's tunnel up it's USB, also while the data goes another way
    /// ([`Session::carried_by`]), unless QUIC picked the phone's USB tethering over it (#726).
    pub fn path(&self) -> ConnectionPath {
        self.classify(true)
    }

    /// What this device's data really goes through now. An older app on the other side leaves
    /// a session on Wi-Fi with the cable in (#1876). [`Session::path`] while iroh picks a path.
    pub(crate) fn carried_by(&self) -> ConnectionPath {
        let used = self.conn.paths().iter().find(|p| p.is_selected()).map(|p| p.remote_addr().clone());
        match used {
            None => self.path(),
            Some(iroh::TransportAddr::Relay(_)) => ConnectionPath::Relay,
            Some(iroh::TransportAddr::Ip(addr)) if self.is_bt_addr(&addr) => ConnectionPath::Bluetooth,
            Some(iroh::TransportAddr::Ip(addr)) if self.is_usb_addr(&addr) => ConnectionPath::Usb,
            Some(addr) if self.on_usb_network(&addr) => ConnectionPath::UsbNetwork,
            Some(_) => ConnectionPath::Lan,
        }
    }

    /// The path to show: [`Session::carried_by`], but a cable that just went in has a moment
    /// to take over. The apps also go by it to do what a cable allows (the phone has the PC
    /// start Elevated), so it's said each time one goes in.
    pub(crate) fn shown_path(&self) -> ConnectionPath {
        if self.settling.load(Ordering::Acquire) && self.path() == ConnectionPath::Usb {
            return ConnectionPath::Usb;
        }
        self.carried_by()
    }

    /// A cable to the peer went in ([`Session::shown_path`]).
    pub(crate) fn note_cable_in(&self) {
        self.settling.store(true, Ordering::Release);
        self.cable_went_in.notify_one();
    }

    /// Whether `addr`, a path's remote address, is reached over one of this
    /// device's USB network adapters (the phone's USB tethering).
    fn on_usb_network(&self, addr: &iroh::TransportAddr) -> bool {
        matches!(addr, iroh::TransportAddr::Ip(addr) if self.local_nets.on_usb_network(*addr))
    }

    /// [`Session::path`]; `usb_network` false reads a USB network as the LAN.
    fn classify(&self, usb_network: bool) -> ConnectionPath {
        if self.has_usb_tunnel() {
            if usb_network
                && self
                    .conn
                    .paths()
                    .iter()
                    .find(|p| p.is_selected())
                    .is_some_and(|p| self.on_usb_network(p.remote_addr()))
            {
                return ConnectionPath::UsbNetwork;
            }
            return ConnectionPath::Usb;
        }
        let paths = self.conn.paths();
        let chosen = paths.iter().find(|p| p.is_selected());
        // While iroh picks a path (as the connection opens, and again after a
        // network change) none is selected, and the first one listed is often
        // the relay or an address still being tried. With a Bluetooth link
        // among them, that link is what carries the session: reading it as
        // the LAN let heavy messages and streams onto it (#1220).
        if chosen.is_none()
            && !paths
                .iter()
                .any(|p| matches!(p.remote_addr(), iroh::TransportAddr::Ip(addr) if self.is_usb_addr(addr)))
            && paths
                .iter()
                .any(|p| matches!(p.remote_addr(), iroh::TransportAddr::Ip(addr) if self.is_bt_addr(addr)))
        {
            return ConnectionPath::Bluetooth;
        }
        let selected = chosen.or_else(|| paths.iter().next());
        match selected {
            Some(p) if p.is_relay() => ConnectionPath::Relay,
            Some(p) if matches!(p.remote_addr(), iroh::TransportAddr::Ip(addr) if self.is_bt_addr(addr)) => {
                ConnectionPath::Bluetooth
            }
            Some(p) if matches!(p.remote_addr(), iroh::TransportAddr::Ip(addr) if self.is_usb_addr(addr)) => {
                ConnectionPath::Usb
            }
            _ => {
                if paths.iter().any(
                    |p| matches!(p.remote_addr(), iroh::TransportAddr::Ip(addr) if self.is_usb_addr(addr)),
                ) {
                    ConnectionPath::Usb
                } else if usb_network && selected.is_some_and(|p| self.on_usb_network(p.remote_addr())) {
                    ConnectionPath::UsbNetwork
                } else {
                    ConnectionPath::Lan
                }
            }
        }
    }

    /// The address of the path the connection uses now, when that's a direct IP path
    /// (not a relay, not the USB tunnel). `None` while no path is selected.
    pub(crate) fn selected_direct_addr(&self) -> Option<std::net::SocketAddr> {
        self.selected_ip_path().filter(|(_, usb)| !usb).map(|(addr, _)| addr)
    }

    /// Waits, up to `max`, until iroh has selected a path for the connection. For a
    /// moment after it opens, and after the path in use is dropped, none is, and a
    /// check of the path in use ([`crate::unlock::on_local_network`]) would take that
    /// moment for "not on this network".
    pub(crate) async fn wait_for_selected_path(&self, max: Duration) {
        use n0_future::StreamExt;
        if self.has_usb_tunnel() {
            return;
        }
        let mut snapshots = self.conn.paths_stream();
        let _ = tokio::time::timeout(max, async {
            while let Some(paths) = snapshots.next().await {
                if paths.iter().any(|p| p.is_selected()) {
                    return;
                }
            }
        })
        .await;
        // Which addresses are on this network is part of the same check.
        self.local_nets.settled_for_unlock().await;
    }

    /// The selected direct address and whether it belongs to this peer's USB bridge.
    pub(crate) fn selected_ip_path(&self) -> Option<(std::net::SocketAddr, bool)> {
        let paths = self.conn.paths();
        let selected = paths.iter().find(|p| p.is_selected())?;
        let addr = direct_ip_addr(selected.remote_addr())?;
        Some((addr, self.is_usb_addr(&addr)))
    }

    pub(crate) fn path_events(&self) -> PathEventStream {
        self.conn.path_events()
    }

    /// The peer's direct IP addresses currently in use, for reconnecting later.
    pub fn remote_ip_addrs(&self) -> Vec<std::net::SocketAddr> {
        self.conn
            .paths()
            .iter()
            .filter_map(|p| match p.remote_addr() {
                iroh::TransportAddr::Ip(addr)
                    if !self.is_tunnel_addr(addr) && !crate::loopback::is_this_computer(addr.ip()) =>
                {
                    Some(*addr)
                }
                _ => None,
            })
            .collect()
    }

    pub(crate) fn sent_icons(&self) -> std::sync::MutexGuard<'_, std::collections::HashSet<String>> {
        self.sent_icons.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn sent_pictures(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, u64>> {
        self.sent_pictures.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether notifications are held for this peer: by the PC's own word
    /// (`notify.hold`), or by this phone while it's away from the PC. Each
    /// is released on its own; only when neither holds does anything go.
    pub(crate) fn notifications_held(&self) -> bool {
        self.notifications_held.load(Ordering::Acquire) || self.proximity_held.load(Ordering::Acquire)
    }

    /// Phone side: held because this phone is away, not because the PC asked.
    pub(crate) fn held_while_away(&self) -> bool {
        self.proximity_held.load(Ordering::Acquire)
    }

    pub(crate) fn hold_for_proximity(&self, held: bool) {
        self.proximity_held.store(held, Ordering::Release);
    }

    pub(crate) fn hold_notifications(&self, held: bool) {
        self.notifications_held.store(held, Ordering::Release);
    }

    pub fn is_alive(&self) -> bool {
        !self.cancel.is_cancelled() && self.conn.close_reason().is_none()
    }

    /// Sends a QUIC datagram (protocol v0 §4).
    pub fn send_datagram(&self, data: bytes::Bytes) -> Result<()> {
        if self.on_bluetooth() {
            return Err(Error::Unsupported);
        }
        self.traffic.sent(crate::traffic::DATAGRAM, data.len());
        self.conn.send_datagram(data).map_err(crate::error::net)
    }

    /// Opens a bidirectional stream on the session connection.
    pub async fn open_bi(&self) -> Result<(SendStream, RecvStream)> {
        if self.on_bluetooth() {
            return Err(Error::Unsupported);
        }
        self.traffic.sent(crate::traffic::STREAM, 0);
        self.conn.open_bi().await.map_err(crate::error::net)
    }

    /// Queues a one-way message. While the outbox is full this waits for room, but not for a
    /// peer that takes nothing any more: that session is closed, and both sides connect again.
    pub async fn send(&self, env: Envelope) -> Result<()> {
        if env.re.is_none() && self.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            return Err(Error::Unsupported);
        }
        let limit = || match self.path() {
            ConnectionPath::Relay | ConnectionPath::Bluetooth => STANDSTILL_LIMIT_SLOW,
            _ => STANDSTILL_LIMIT,
        };
        match wait_for_room(self.outbox.send(env), &self.written, limit).await {
            Some(queued) => queued.map_err(|_| Error::Offline),
            None => {
                tracing::info!(peer = %self.peer.short(), "nothing is taken any more; closing a stuck session");
                self.close(CLOSE_NORMAL, STUCK);
                Err(Error::Offline)
            }
        }
    }

    /// Best-effort non-blocking enqueue for loss-tolerant real-time media frames
    /// (such as live PCM audio fallback).
    ///
    /// Returns `Ok(())` even when a frame is dropped because the outbox is past half
    /// capacity or full, so real-time media never fills the control stream outbox and
    /// starves heartbeats or RPCs. Do not use this for messages that must arrive.
    pub fn try_send_realtime(&self, env: Envelope) -> Result<()> {
        // The same rule as `send`: a Bluetooth link carries light messages only.
        if env.re.is_none() && self.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            return Err(Error::Unsupported);
        }
        if self.outbox.capacity() <= OUTBOX_CAPACITY / 2 {
            return Ok(());
        }
        match self.outbox.try_send(env) {
            Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Error::Offline),
        }
    }

    /// Sends a request and waits for the reply with the matching `re`.
    pub async fn request(&self, env: Envelope, timeout: Duration) -> Result<Envelope> {
        self.request_tracked(env, timeout).await.0
    }

    /// Like [`request`](Self::request), and also says whether the request was
    /// sent. A request that went out may have run on the peer even if no
    /// reply came back, so only an unsent one is safe to send again.
    ///
    /// "Sent" means the writer took it for the stream. One still in the
    /// outbox when the wait ends (the session ended, or the time ran out) is
    /// left out by the writer and certainly never reaches the peer.
    pub async fn request_tracked(&self, env: Envelope, timeout: Duration) -> (Result<Envelope>, bool) {
        if self.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            return (Err(Error::Unsupported), false);
        }
        let asked_at = Instant::now();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        let taken = Arc::new(AtomicBool::new(false));
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Waiter { reply: tx, taken: taken.clone() });
        let cancel_unlock = matches!(env.t.as_str(), types::LINUX_UNLOCK_ENROLL | types::LINUX_UNLOCK_SIGN);
        let mut pending = PendingReply { session: self, id, taken, cancel_unlock, done: false };
        let result = match tokio::time::timeout(timeout, async {
            self.send(env.with_id(id)).await?;
            rx.await.map_err(|_| Error::Offline)
        })
        .await
        {
            Ok(inner) => inner,
            Err(_) => Err(Error::Timeout),
        };
        if matches!(result, Err(Error::Timeout)) && !self.rx_since(asked_at) {
            self.unanswered.fetch_add(1, Ordering::Relaxed);
        }
        let sent = pending.finish();
        (result, sent)
    }

    /// Queues a request without waiting for room, and gives what waits for its answer.
    /// Requests asked like this go out in the order of the calls, each without waiting
    /// for the one before to be answered. A full outbox is [`Error::Timeout`].
    pub(crate) fn ask(
        self: &Arc<Self>,
        env: Envelope,
        timeout: Duration,
    ) -> Result<impl Future<Output = Result<Envelope>> + Send + 'static> {
        if self.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            return Err(Error::Unsupported);
        }
        let asked_at = Instant::now();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Waiter { reply: tx, taken: Default::default() });
        if let Err(error) = self.outbox.try_send(env.with_id(id)) {
            self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            return Err(match error {
                mpsc::error::TrySendError::Full(_) => Error::Timeout,
                mpsc::error::TrySendError::Closed(_) => Error::Offline,
            });
        }
        let session = self.clone();
        Ok(async move {
            match tokio::time::timeout(timeout, rx).await {
                Ok(answer) => answer.map_err(|_| Error::Offline),
                Err(_) => {
                    session.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                    if !session.rx_since(asked_at) {
                        session.unanswered.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(Error::Timeout)
                }
            }
        })
    }

    /// The writer is about to write request `id`: marks it as gone out, or
    /// says to leave it out (`false`) because no one waits for it any more.
    pub(super) fn take_request(&self, id: u64) -> bool {
        match self.pending.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
            Some(waiter) => {
                waiter.taken.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Whether the connection was cut: it went silent, or this side or the
    /// other closed it because it had ([`LOST`]). Not when a device ended it.
    pub(crate) fn was_cut(&self) -> bool {
        self.lost.load(Ordering::Relaxed) || self.conn.close_reason().is_some_and(|reason| is_cut(&reason))
    }

    /// Whether either side closed it with `reason`.
    pub(crate) fn closed_because(&self, reason: &[u8]) -> bool {
        use iroh::endpoint::ConnectionError;
        match self.conn.close_reason() {
            Some(ConnectionError::ApplicationClosed(close)) => close.reason.as_ref() == reason,
            // Closed here, or not at all: QUIC doesn't keep what this side said.
            Some(ConnectionError::LocallyClosed) | None => {
                let said = self.closed_with.lock().unwrap_or_else(|e| e.into_inner());
                said.as_ref().is_some_and(|(_, said)| said.as_bytes() == reason)
            }
            Some(_) => false,
        }
    }

    /// Whether a message is still to be written, or an answer to come.
    pub(crate) fn has_unsent(&self) -> bool {
        self.outbox.capacity() < self.outbox.max_capacity()
            || !self.pending.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    /// Closes the connection with an application code.
    pub fn close(&self, code: u32, reason: &[u8]) {
        self.closed_with
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| (code, String::from_utf8_lossy(reason).into_owned()));
        // Only what this closed: a connection the other side closed first has its own reason.
        if LOST.contains(&reason) && self.conn.close_reason().is_none() {
            self.lost.store(true, Ordering::Relaxed);
        }
        self.conn.close(VarInt::from_u32(code), reason);
        self.cancel.cancel();
    }

    /// Tests only (`test-support`): what this side first closed the session with.
    #[cfg(feature = "test-support")]
    pub(crate) fn closed_with(&self) -> Option<(u32, String)> {
        self.closed_with.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn complete(&self, env: Envelope) -> std::result::Result<(), Envelope> {
        let Some(re) = env.re else { return Err(env) };
        match self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&re) {
            Some(waiter) => {
                let _ = waiter.reply.send(env);
                Ok(())
            }
            None => Err(env),
        }
    }
}

/// Waits for `queued`, a message waiting for room in a full outbox. `None` once `written`
/// stood still for `limit`. Any move starts the count over, however slow the link is. Time is
/// counted in looks, so a device that was suspended meanwhile doesn't count that.
async fn wait_for_room<T>(
    queued: impl Future<Output = T>,
    written: &AtomicU64,
    limit: impl Fn() -> Duration,
) -> Option<T> {
    let mut queued = std::pin::pin!(queued);
    let mut seen = written.load(Ordering::Relaxed);
    let mut still = Duration::ZERO;
    loop {
        if let Ok(done) = tokio::time::timeout(STANDSTILL_LOOK, &mut queued).await {
            return Some(done);
        }
        let now = written.load(Ordering::Relaxed);
        if now != seen {
            seen = now;
            still = Duration::ZERO;
            continue;
        }
        still += STANDSTILL_LOOK;
        if still >= limit() {
            return None;
        }
    }
}

/// Why a session is closed when its connection doesn't work any more, rather
/// than because someone ended it.
const NETWORK_LOST: &[u8] = b"network lost";
const STUCK: &[u8] = b"control stream stuck";
const SILENT: &[u8] = b"heartbeat timeout";
pub(crate) const TUNNEL_GONE: &[u8] = b"tunnel disconnected";
const LOST: [&[u8]; 4] = [NETWORK_LOST, STUCK, SILENT, TUNNEL_GONE];

/// Whether a connection that ended with `reason` was cut, as far as QUIC knows.
fn is_cut(reason: &iroh::endpoint::ConnectionError) -> bool {
    use iroh::endpoint::ConnectionError;
    match reason {
        ConnectionError::TimedOut | ConnectionError::Reset => true,
        // The other side found it dead, and that still reached this one.
        ConnectionError::ApplicationClosed(close) => LOST.contains(&close.reason.as_ref()),
        _ => false,
    }
}

/// 16-bit PCM the player can take: a sane rate, mono or stereo, and whole
/// frames. A rate or layout out of range would play at the wrong speed, and
/// a ragged length makes a misaligned write to the audio device.
fn pcm_frame_ok(sample_rate: u32, channels: u8, len: usize) -> bool {
    (8_000..=96_000).contains(&sample_rate)
        && (1..=2).contains(&channels)
        && len > 0
        && len.is_multiple_of(2 * usize::from(channels))
}

/// The wake info a paired PC gave with `mac` among its addresses, if any.
fn known_wake_info(shared: &Shared, mac: &[u8; 6]) -> Option<nectarlink_protocol::messages::PcWakeInfo> {
    let mac = nectarlink_protocol::messages::format_mac(mac);
    shared
        .store
        .list_peers()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.wake_info)
        .find(|w| w.macs.iter().any(|m| m.eq_ignore_ascii_case(&mac)))
}

#[cfg(test)]
mod pinned;
#[cfg(test)]
mod tests;
