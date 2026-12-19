// SPDX-License-Identifier: MPL-2.0
//! One authenticated session with a paired device: the hello handshake, the
//! control stream, request/response correlation and the heartbeat.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU32, AtomicU64, Ordering},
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
    node::Shared,
};

#[path = "wake.rs"]
pub(crate) mod wake;

pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the round-trip time shown for a peer is brought up to date.
/// A link that dropped is QUIC's to notice too (`IDLE_TIMEOUT` in node.rs).
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
/// How often each side looks for a sign of life from the other. Packets that
/// arrived since the last look, QUIC's keepalives included, are one, so a
/// healthy link sends no pings of its own: those only added packets to what
/// QUIC already sends. A window with nothing is probed with a ping, as
/// before. It must be clearly longer than QUIC's keep-alive interval
/// (`KEEP_ALIVE_INTERVAL` in node.rs): a keepalive comes a little after 5 s,
/// and a window of exactly 5 s sometimes caught none and pinged for nothing.
/// A peer that's gone is found in about 11.5 to 18.5 s (one silent window,
/// then the 3 s ping and its 1.5 s retry), as before.
const EVIDENCE_WINDOW: Duration = Duration::from_secs(7);
const _: () = assert!(EVIDENCE_WINDOW.as_millis() >= crate::node::KEEP_ALIVE_INTERVAL.as_millis() + 2000);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(3000);
const HEARTBEAT_RETRY_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long a newly selected path stays in place before `LinkChanged` is
/// emitted, so brief flapping during a network switch doesn't spam the UI.
const PATH_CHANGE_DEBOUNCE: Duration = Duration::from_millis(150);
const OUTBOX_CAPACITY: usize = 256;

/// QUIC close code used when a duplicate connection is dropped.
pub(crate) const CLOSE_DUPLICATE: u32 = 100;
/// QUIC close code for a normal shutdown.
pub(crate) const CLOSE_NORMAL: u32 = 0;

/// Returns true if `ip` is a local/private LAN or loopback address, or a
/// Tailscale tailnet address (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`).
/// Global internet addresses (public IPv4, `2000::/3`) are rejected.
///
/// Tailnet addresses count as local: Tailscale's WireGuard network is private
/// to the user's devices, and it's how a PC is reached from another network
/// without relays. Carrier CGNAT shares `100.64.0.0/10`, but a direct path
/// still needs the paired device's key, and relays stay off.
pub fn is_lan_ip(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_link_local()
                || v4.is_loopback()
                || is_tailnet_ip(std::net::IpAddr::V4(v4))
        }
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// Returns true if `ip` is inside one of `own_nets`, this device's own
/// networks (each interface's address and prefix), for addresses outside the
/// private ranges: a home network with global IPv6, where hosts share their
/// router's `/64` (a phone on mobile data gets a prefix of its own), or an
/// office or university network numbered from a public IPv4 range. These
/// otherwise looked like the internet and the session closed (#774, #779,
/// #796). Implausibly wide prefixes (shorter than /16 for IPv4 or /48 for
/// IPv6) and loopback never count.
pub(crate) fn is_on_own_link(ip: std::net::IpAddr, own_nets: &[netdev::ipnet::IpNet]) -> bool {
    let ip = ip.to_canonical();
    let usable = match ip {
        std::net::IpAddr::V4(v4) => {
            !(v4.is_loopback() || v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast())
        }
        std::net::IpAddr::V6(v6) => !(v6.is_loopback() || v6.is_unspecified() || v6.is_multicast()),
    };
    usable
        && own_nets.iter().any(|net| {
            let plausible = match net {
                netdev::ipnet::IpNet::V4(n) => n.prefix_len() >= 16 && !n.addr().is_loopback(),
                netdev::ipnet::IpNet::V6(n) => n.prefix_len() >= 48 && !n.addr().is_loopback(),
            };
            plausible && net.contains(&ip)
        })
}

/// A router this device's default interface sends through: its address and
/// its link-layer address (all zero when the OS didn't resolve it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gateway {
    pub(crate) ip: std::net::IpAddr,
    pub(crate) mac: [u8; 6],
}

/// The router among `gateways` that `ip` is, if it's one of them.
pub(crate) fn gateway_at(ip: std::net::IpAddr, gateways: &[Gateway]) -> Option<Gateway> {
    let ip = ip.to_canonical();
    gateways.iter().find(|g| g.ip == ip).copied()
}

/// Whether `seen`, a router a peer was found at, is still one this device
/// sends through: the same address and, when both are known, the same
/// link-layer address, so another network whose router has that address
/// doesn't count.
pub(crate) fn is_current_gateway(seen: &Gateway, gateways: &[Gateway]) -> bool {
    const UNKNOWN: [u8; 6] = [0; 6];
    gateways.iter().any(|g| g.ip == seen.ip && (g.mac == seen.mac || g.mac == UNKNOWN || seen.mac == UNKNOWN))
}

/// Whether a peer is this device's router right now, so this device is on its
/// hotspot with no router in between that could keep the two apart: it
/// announced the address of one of `gateways` over mDNS (`announced`), or a
/// connection found it at a gateway (`seen`) that's still the one in use
/// (#1418).
pub(crate) fn is_peer_router(
    announced: &[std::net::SocketAddr],
    seen: Option<&Gateway>,
    gateways: &[Gateway],
) -> bool {
    announced.iter().any(|a| gateway_at(a.ip(), gateways).is_some())
        || seen.is_some_and(|g| is_current_gateway(g, gateways))
}

/// What kind of address a path goes to, for logs, without the address itself.
pub(crate) fn address_kind(ip: std::net::IpAddr) -> &'static str {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) if v4.is_loopback() => "v4-loopback",
        std::net::IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => "v4-private",
        ip @ std::net::IpAddr::V4(_) if is_tailnet_ip(ip) => "v4-tailnet",
        std::net::IpAddr::V4(_) => "v4-public",
        std::net::IpAddr::V6(v6) if v6.is_loopback() => "v6-loopback",
        std::net::IpAddr::V6(v6) if v6.is_unicast_link_local() => "v6-link-local",
        ip @ std::net::IpAddr::V6(_) if is_tailnet_ip(ip) => "v6-tailnet",
        std::net::IpAddr::V6(v6) if v6.is_unique_local() => "v6-ula",
        std::net::IpAddr::V6(_) => "v6-global",
    }
}

/// Returns true if `ip` reaches a peer on this network: a LAN address
/// (`is_lan_ip`), or one the peer announced over mDNS here (`announced`).
/// mDNS doesn't cross routers, so the second covers home networks numbered
/// outside the private ranges (#131).
pub(crate) fn is_lan_peer_ip(ip: std::net::IpAddr, announced: &[std::net::SocketAddr]) -> bool {
    let ip = ip.to_canonical();
    is_lan_ip(ip) || announced.iter().any(|a| a.ip().to_canonical() == ip)
}

/// Returns true if `ip` is in Tailscale's ranges: IPv4 `100.64.0.0/10` (the
/// shared address space it assigns from) or IPv6 `fd7a:115c:a1e0::/48`.
pub(crate) fn is_tailnet_ip(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 100 && (b & 0xC0) == 64
        }
        std::net::IpAddr::V6(v6) => {
            let seg = v6.segments();
            seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0
        }
    }
}

/// Returns true if `ip` is on a network of this place only: a private or link-local
/// IPv4 address, a link-local or unique-local IPv6 one, or loopback. Unlike
/// [`is_lan_ip`], tailnet addresses and carrier CGNAT (`100.64.0.0/10`) don't count:
/// they reach a device anywhere, over mobile data too.
pub(crate) fn is_private_lan_ip(ip: std::net::IpAddr) -> bool {
    if is_tailnet_ip(ip) {
        return false;
    }
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// Returns true if `a` and `b` are on the same subnet as far as can be told without
/// the interface's prefix: the same `/64` for IPv6, the same `/24` for IPv4.
pub(crate) fn is_same_subnet(a: std::net::IpAddr, b: std::net::IpAddr) -> bool {
    match (a.to_canonical(), b.to_canonical()) {
        (std::net::IpAddr::V4(a), std::net::IpAddr::V4(b)) => a.octets()[..3] == b.octets()[..3],
        (std::net::IpAddr::V6(a), std::net::IpAddr::V6(b)) => is_same_ipv6_subnet(a, b),
        _ => false,
    }
}

/// Returns true if two IPv6 addresses share the same `/64` subnet prefix.
pub(crate) fn is_same_ipv6_subnet(a: std::net::Ipv6Addr, b: std::net::Ipv6Addr) -> bool {
    a.segments()[..4] == b.segments()[..4]
}

/// Builds this device's hello from the shared local state.
pub(crate) fn local_hello(shared: &Shared) -> Hello {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    Hello {
        proto: PROTOCOL_VERSION,
        min: MIN_PROTOCOL_VERSION,
        app: local.app_version.clone(),
        device: local.device.clone(),
        caps: local.capabilities(),
        power: local.power,
        // Public (LocalSend announces it), and only told to paired devices.
        localsend: Some(shared.localsend.fingerprint().to_owned()),
    }
}

/// Runs the dialer side of the handshake on a fresh connection.
pub(crate) async fn handshake_dialer(
    conn: &Connection,
    hello: &Hello,
) -> Result<(SendStream, RecvStream, Hello)> {
    let run = async {
        let (mut send, mut recv) = conn.open_bi().await.map_err(crate::error::net)?;
        write_frame(&mut send, &Envelope::new(types::HELLO, hello)?.to_cbor()).await?;
        let remote = read_hello(&mut recv).await?;
        check_versions(conn, &mut send, hello, &remote).await?;
        Ok((send, recv, remote))
    };
    tokio::time::timeout(HANDSHAKE_TIMEOUT, run).await.map_err(|_| Error::Timeout)?
}

/// Runs the listener side of the handshake on an accepted connection.
pub(crate) async fn handshake_listener(
    conn: &Connection,
    hello: &Hello,
) -> Result<(SendStream, RecvStream, Hello)> {
    let run = async {
        let (mut send, mut recv) = conn.accept_bi().await.map_err(crate::error::net)?;
        let remote = read_hello(&mut recv).await?;
        check_versions(conn, &mut send, hello, &remote).await?;
        write_frame(&mut send, &Envelope::new(types::HELLO, hello)?.to_cbor()).await?;
        Ok((send, recv, remote))
    };
    tokio::time::timeout(HANDSHAKE_TIMEOUT, run).await.map_err(|_| Error::Timeout)?
}

async fn read_hello(recv: &mut RecvStream) -> Result<Hello> {
    let frame = read_frame(recv).await?.ok_or(Error::Offline)?;
    Ok(Envelope::from_cbor(&frame)?.expect_body(types::HELLO)?)
}

async fn check_versions(
    conn: &Connection,
    send: &mut SendStream,
    local: &Hello,
    remote: &Hello,
) -> Result<()> {
    if negotiate_version((local.proto, local.min), (remote.proto, remote.min)).is_some() {
        return Ok(());
    }
    // Tell the peer why before closing; best effort.
    let msg = format!("protocol {} is not compatible with {}", remote.proto, local.proto);
    let _ = write_frame(send, &Envelope::error(ErrorCode::VersionTooOld, msg).to_cbor()).await;
    let side = if remote.proto < local.min { Side::Remote } else { Side::Local };
    conn.close(VarInt::from_u32(ErrorCode::VersionTooOld.close_code()), b"version");
    Err(Error::VersionTooOld { side })
}

/// A live session. Cheap to share; dropping the last handle does not close
/// the connection (call [`Session::close`]).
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

pub(crate) struct Session {
    pub peer: DeviceId,
    /// From this connection's hello, not a previous connection's saved capabilities.
    pub clip_no_history: bool,
    /// This session's number: a session that replaces another, even on the
    /// same path with no "offline" between, has a different one
    /// ([`crate::Node::session_epoch`]).
    pub(crate) epoch: u64,
    /// Who opened the connection; used to resolve duplicate connections.
    pub dialer: DeviceId,
    pub conn: Connection,
    pub(crate) ring_command: tokio::sync::Mutex<()>,
    outbox: mpsc::Sender<Envelope>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Envelope>>>,
    next_id: AtomicU64,
    rtt_ms: AtomicU32,
    /// Heartbeat pings sent on this session ([`Node::heartbeat_pings`]).
    pub(crate) heartbeat_pings: std::sync::atomic::AtomicU64,
    pub(crate) started: Instant,
    last_rx_ms: AtomicU64,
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
    /// What the control stream carried, by message type ([`crate::traffic`]).
    pub(crate) traffic: crate::traffic::Traffic,
    /// Lets the session's task run ([`Session::start`]).
    registered: tokio::sync::Notify,
    pub(crate) cancel: CancellationToken,
}

struct PendingReply<'a> {
    session: &'a Session,
    id: u64,
    sent: bool,
    cancel_unlock: bool,
}

impl Drop for PendingReply<'_> {
    fn drop(&mut self) {
        let unanswered = self.session.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.id);
        if unanswered.is_some()
            && self.sent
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
            dialer,
            conn,
            ring_command: Default::default(),
            outbox,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            rtt_ms: AtomicU32::new(initial_rtt),
            heartbeat_pings: std::sync::atomic::AtomicU64::new(0),
            started: Instant::now(),
            last_rx_ms: AtomicU64::new(0),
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
            traffic: Default::default(),
            registered: tokio::sync::Notify::new(),
            cancel: shared.cancel.child_token(),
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
                    _ = writer(&s, send, outbox_rx) => {}
                    _ = reader(&s, recv, &weak) => {}
                    _ = report_traffic(&s) => {}
                    _ = heartbeat(&s, &weak) => {}
                    _ = watch_paths(&s, &weak) => {}
                    _ = streams(&s, &weak) => {}
                    _ = datagrams(&s, &weak) => {}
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

    pub fn rtt_ms(&self) -> u32 {
        self.rtt_ms.load(Ordering::Relaxed)
    }

    pub(crate) fn touch_rx(&self) {
        let elapsed = self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        self.last_rx_ms.store(elapsed, Ordering::Relaxed);
    }

    pub(crate) fn rx_since(&self, since: Instant) -> bool {
        let since_ms = since
            .checked_duration_since(self.started)
            .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64);
        self.last_rx_ms.load(Ordering::Relaxed) > since_ms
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

    /// The path the connection currently uses. With the USB tunnel up it's
    /// USB, unless QUIC picked the phone's USB tethering over it (#726).
    pub fn path(&self) -> ConnectionPath {
        self.classify(true)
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
                iroh::TransportAddr::Ip(addr) if !self.is_usb_addr(addr) && !addr.ip().is_loopback() => {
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

    /// Queues a one-way message.
    pub async fn send(&self, env: Envelope) -> Result<()> {
        if env.re.is_none() && self.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            return Err(Error::Unsupported);
        }
        self.outbox.send(env).await.map_err(|_| Error::Offline)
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
    pub async fn request_tracked(&self, env: Envelope, timeout: Duration) -> (Result<Envelope>, bool) {
        if self.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            return (Err(Error::Unsupported), false);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        let cancel_unlock = matches!(env.t.as_str(), types::LINUX_UNLOCK_ENROLL | types::LINUX_UNLOCK_SIGN);
        let mut pending = PendingReply { session: self, id, sent: false, cancel_unlock };
        let result = match tokio::time::timeout(timeout, async {
            self.send(env.with_id(id)).await?;
            pending.sent = true;
            rx.await.map_err(|_| Error::Offline)
        })
        .await
        {
            Ok(inner) => inner,
            Err(_) => Err(Error::Timeout),
        };
        (result, pending.sent)
    }

    /// Closes the connection with an application code.
    pub fn close(&self, code: u32, reason: &[u8]) {
        self.conn.close(VarInt::from_u32(code), reason);
        self.cancel.cancel();
    }

    fn complete(&self, env: Envelope) -> std::result::Result<(), Envelope> {
        let Some(re) = env.re else { return Err(env) };
        match self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&re) {
            Some(tx) => {
                let _ = tx.send(env);
                Ok(())
            }
            None => Err(env),
        }
    }
}

/// Whether `mac` is the Wake-on-LAN address of a PC paired with this device.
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

/// The control stream goes out before media streams ([`crate::mirror`]):
/// with a few app windows filling the link, heartbeats queued behind video
/// timed out and closed a live session.
const CONTROL_PRIORITY: i32 = 8;
const _: () = assert!(
    CONTROL_PRIORITY > crate::mirror::AUDIO_PRIORITY && CONTROL_PRIORITY > crate::mirror::VIDEO_PRIORITY
);

/// Control-stream buffers are reused from frame to frame. One that grew past
/// this for a large message (a notification with a big icon, a long file
/// offer) is let go, so a session doesn't keep up to 1 MiB pinned.
const FRAME_SCRATCH_SHRINK_CAP: usize = 64 * 1024;
const FRAME_SCRATCH_INIT_CAP: usize = 4096;

async fn writer(session: &Session, mut send: SendStream, mut outbox: mpsc::Receiver<Envelope>) {
    let _ = send.set_priority(CONTROL_PRIORITY);
    let mut buf = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
    let mut repeats = crate::traffic::RepeatGuard::default();
    while let Some(env) = outbox.recv().await {
        if let Some(start) = encode_outgoing_into(&env, &mut buf) {
            let frame = &buf[start..];
            let rpc = env.id.is_some() || env.re.is_some();
            if !repeats.allow(&env.t, rpc, frame, Instant::now()) {
                continue;
            }
            session.traffic.sent(&env.t, frame.len());
            if let Err(e) = send.write_all(frame).await {
                tracing::debug!(error = %e, "control stream write failed");
                return;
            }
        } else if let Some(answer) = unsent_request_answer(&env) {
            // The asker hears at once instead of waiting out its timeout.
            let _ = session.complete(answer);
        }
        if buf.capacity() > FRAME_SCRATCH_SHRINK_CAP {
            buf = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
        }
    }
    let _ = send.finish();
}

/// Puts the frame that goes out for `env` into `buf` and returns where in
/// `buf` it starts. One too large for a frame would be refused before a byte
/// is written, and ending the writer for it would drop the whole session:
/// it's left out instead (`None`), and a reply becomes an error the asker
/// hears at once.
fn encode_outgoing_into(env: &Envelope, buf: &mut Vec<u8>) -> Option<usize> {
    if let Some(start) = frame_in_place(env, buf) {
        return Some(start);
    }
    let size = buf.len() - MAX_FRAME_PREFIX_LEN;
    tracing::warn!(t = %env.t, size, "a message too large to send was left out");
    let reply = Envelope::error(ErrorCode::FrameTooLarge, "the answer is too large").reply_to(Some(env.re?));
    frame_in_place(&reply, buf)
}

/// What a request left out for being too large is answered with, locally:
/// the error the other side would give. `None` for anything but a request.
fn unsent_request_answer(env: &Envelope) -> Option<Envelope> {
    if env.re.is_some() {
        return None;
    }
    Some(Envelope::error(ErrorCode::FrameTooLarge, "the request is too large").reply_to(Some(env.id?)))
}

/// Writes `env` into `buf` behind room for the longest length prefix, then
/// writes its prefix just in front of it, so the frame goes out in one write.
/// Returns where the frame starts, or `None` if it's too large for a frame.
fn frame_in_place(env: &Envelope, buf: &mut Vec<u8>) -> Option<usize> {
    buf.clear();
    buf.resize(MAX_FRAME_PREFIX_LEN, 0);
    env.write_cbor(buf);
    let mut prefix = [0u8; MAX_FRAME_PREFIX_LEN];
    let prefix_len = encode_frame_prefix(buf.len() - MAX_FRAME_PREFIX_LEN, &mut prefix).ok()?;
    let start = MAX_FRAME_PREFIX_LEN - prefix_len;
    buf[start..MAX_FRAME_PREFIX_LEN].copy_from_slice(&prefix[..prefix_len]);
    Some(start)
}

/// The payload of the frame that goes out for `env`.
#[cfg(test)]
fn outgoing_frame(env: &Envelope) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let start = encode_outgoing_into(env, &mut buf)?;
    let (payload, used) = nectarlink_protocol::decode_frame(&buf[start..]).ok()??;
    assert_eq!(start + used, buf.len(), "exactly one frame");
    Some(payload.to_vec())
}

/// Whether `addr`, a path's remote address, is the loopback tunnel at `tunnel`.
fn is_tunnel_path(addr: &iroh::TransportAddr, tunnel: std::net::SocketAddr) -> bool {
    match addr {
        iroh::TransportAddr::Ip(addr) => {
            addr.ip().to_canonical().is_loopback() && addr.port() == tunnel.port()
        }
        _ => false,
    }
}

/// Whether a connection's open paths avoid a tunnel: `true` if a non-tunnel
/// path is selected, or if no path is marked selected and at least one open
/// path is not the tunnel. Each item is `(is_tunnel, is_selected)`.
///
/// iroh 1.3 can report a non-empty path list with no selected entry on Windows
/// after a local address change, or on the receiver after a second connection
/// from the same peer (such as `Shared::probe_usb_tunnel`) shifts the
/// per-remote selection to the tunnel and closes. Treating an unselected open
/// LAN/relay path as avoiding the tunnel keeps that live session up instead of
/// closing it and flashing offline.
fn paths_avoid_tunnel(paths: impl IntoIterator<Item = (bool, bool)>) -> bool {
    let mut has_other_path = false;
    for (is_tunnel, is_selected) in paths {
        if is_selected {
            return !is_tunnel;
        }
        if !is_tunnel {
            has_other_path = true;
        }
    }
    has_other_path
}

/// Whether a connection's open paths run on a tunnel: `true` if the tunnel is
/// selected, or if no path is marked selected and every open path is the
/// tunnel. Each item is `(is_tunnel, is_selected)`.
fn paths_use_tunnel(paths: impl IntoIterator<Item = (bool, bool)>) -> bool {
    let mut saw_any = false;
    let mut all_tunnel = true;
    for (is_tunnel, is_selected) in paths {
        saw_any = true;
        if is_selected {
            return is_tunnel;
        }
        if !is_tunnel {
            all_tunnel = false;
        }
    }
    saw_any && all_tunnel
}

fn direct_ip_addr(addr: &iroh::TransportAddr) -> Option<std::net::SocketAddr> {
    match addr {
        iroh::TransportAddr::Ip(addr) => Some(*addr),
        _ => None,
    }
}

async fn reader(session: &Arc<Session>, recv: RecvStream, shared: &Weak<Shared>) {
    let slots = Slots::new();
    let mut recv = tokio::io::BufReader::with_capacity(16 * 1024, recv);
    let mut frame = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
    loop {
        match read_frame_buf(&mut recv, &mut frame).await {
            Ok(true) => session.touch_rx(),
            Ok(false) => return,
            Err(ProtocolError::FrameTooLarge(len)) => {
                tracing::warn!(peer = %session.peer.short(), len, "peer sent an oversized frame");
                session.close(ErrorCode::FrameTooLarge.close_code(), b"frame too large");
                return;
            }
            Err(e) => {
                tracing::debug!(peer = %session.peer.short(), error = %e, "control stream read failed");
                return;
            }
        };
        let decoded = Envelope::from_cbor(&frame);
        let received_len = frame.len();
        if frame.capacity() > FRAME_SCRATCH_SHRINK_CAP {
            frame = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
        }
        let env = match decoded {
            Ok(env) => env,
            Err(e) => {
                session.traffic.received("malformed", received_len);
                tracing::warn!(peer = %session.peer.short(), error = %e, "dropping malformed message");
                continue;
            }
        };
        session.traffic.received(&env.t, received_len);
        let env = if env.re.is_some() {
            match session.complete(env) {
                Ok(()) => continue,
                Err(env) => env,
            }
        } else {
            env
        };
        let Some(shared) = shared.upgrade() else { return };
        if session.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            tracing::debug!(peer = %session.peer.short(), t = %env.t, "not over Bluetooth");
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Unsupported, "not over Bluetooth");
                let _ = session.send(reply.reply_to(env.id)).await;
            }
            continue;
        }
        // The opted-in platform schedules capture without waiting for permission.
        let ordered_start = env.t == types::MIRROR_START
            && shared.platform.ordered_pc_mirror_control()
            && env.body::<MirrorSession>().is_ok_and(|command| command.session == mirror::SCREEN);
        if (is_background_rpc(&env.t) && !ordered_start)
            || (asks_when_unsure(&env.t) && shared.proximity_may_ask(&session.peer))
        {
            // Waiting for a slot would hold up heartbeats behind slow
            // requests, so past the limit a request is turned away instead.
            // An opt-out must reach the phone even when unrelated background requests are full.
            let forget_all =
                env.t == types::LINUX_UNLOCK_FORGET && matches!(env.body(), Ok(LinuxUnlockForget::All));
            let Some(permit) = slots.take(&env.t, forget_all) else {
                tracing::warn!(peer = %session.peer.short(), t = %env.t, "too many requests at once");
                if env.id.is_some() {
                    let reply = Envelope::error(ErrorCode::Busy, "too many requests at once");
                    let _ = session.send(reply.reply_to(env.id)).await;
                }
                continue;
            };
            let unlock = match crate::linux_unlock::prepare_background(&shared, session, &env) {
                Ok(unlock) => unlock,
                Err(reply) => {
                    let _ = session.send(reply.reply_to(env.id)).await;
                    continue;
                }
            };
            let session = session.clone();
            tokio::spawn(async move {
                dispatch(&shared, &session, env, unlock).await;
                drop(permit);
            });
        } else {
            dispatch(&shared, session, env, None).await;
        }
    }
}

async fn dispatch(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    env: Envelope,
    unlock: Option<crate::linux_unlock::Incoming>,
) {
    let req_id = env.id;
    let msg_type = env.t.clone();
    if let Err(e) = handle(shared, session, env, unlock).await {
        tracing::warn!(peer = %session.peer.short(), t = %msg_type, error = %e, "failed to handle message");
        if let Some(reply) = bad_message_reply(req_id, &msg_type, &e) {
            let _ = session.send(reply).await;
        }
    }
}

/// Builds a `BadMessage` reply only when an identified request failed body
/// decoding before any handler sent a reply. Non-decode failures (such as a
/// failed reply write returning `Error::Offline`) never retry or duplicate a
/// response.
fn bad_message_reply(req_id: Option<u64>, msg_type: &str, err: &Error) -> Option<Envelope> {
    let id = req_id?;
    let Error::Protocol(msg) = err else {
        return None;
    };
    let is_body_decode = msg
        .strip_prefix("malformed message: ")
        .and_then(|rest| rest.strip_prefix(msg_type))
        .is_some_and(|rest| rest.starts_with(": "));
    if !is_body_decode {
        return None;
    }
    Some(Envelope::error(ErrorCode::BadMessage, format!("malformed {msg_type}")).reply_to(Some(id)))
}

/// Requests that can take a while (the phone's user or apps, a whole photo
/// to send) run on a task of their own so they never stall the control
/// stream (heartbeats, and other messages). Ones whose order matters
/// (clipboard, media and call commands: pause after play, unmute after
/// mute) stay in order on the stream.
/// Requests that stay in order on the stream, but wait for the phone's owner
/// ("Allow once?", #862) while the phone can't tell if it's near its PC, and
/// then run beside it like [`is_background_rpc`].
fn asks_when_unsure(t: &str) -> bool {
    matches!(t, types::MIC_START | types::PHOTOS_DELETE | types::PHONE_TOGGLE_SET)
}

fn is_background_rpc(t: &str) -> bool {
    matches!(
        t,
        types::DIAG_ASK
            | types::ELEVATED_USB_START
            | types::NOTIFY_DISMISS
            | types::NOTIFY_ACTION
            | types::PC_POWER
            | types::LINK_OPEN
            | types::PHOTOS_ALBUMS
            | types::PHOTOS_LIST
            | types::PHOTOS_THUMBS
            | types::PHOTOS_GET
            | types::CALL_LOG
            | types::CALL_DIAL
            | types::CALL_SIMS
            | types::CONTACTS_LIST
            | types::SMS_THREADS
            | types::SMS_MESSAGES
            | types::SMS_SEND
            | types::SMS_PART
            | types::SMS_SIMS
            | types::SMS_MARK_READ
            | types::SMS_MARK_UNREAD
            | types::SMS_DELETE
            | types::BACKUP_LIST
            | types::BACKUP_PART
            | types::MIRROR_START
            | types::MIRROR_APPS
            // A Windows PC captures a preview of each window or screen.
            | types::MIRROR_WINDOWS
            | types::MIRROR_DISPLAYS
            // The phone waits up to 8 s for the app to be gone.
            | types::MIRROR_APP_UNINSTALL
            // The phone runs a command and checks it worked.
            | types::MIRROR_APP_MANAGE
            // Read-only position query; Android's helper runs `dumpsys input`
            // and can wait up to 2 s, so running it inline stalls `pointer.move`
            // and heartbeats (#1455).
            | types::POINTER_WHERE
            | types::WEBCAM_START
            | types::CAMERA_CAPTURE_REQUEST
            | types::STORAGE_LIST
            | types::STORAGE_MKDIR
            | types::STORAGE_RENAME
            | types::STORAGE_DELETE
            | types::STORAGE_THUMB
            | types::WAKE_RELAY
            // The phone's owner answers a biometric prompt.
            | types::UNLOCK_ENROLL
            | types::UNLOCK_REQUEST
            | types::LINUX_UNLOCK_ENROLL
            | types::LINUX_UNLOCK_SIGN
            | types::LINUX_UNLOCK_FORGET
    )
}

/// Handles one incoming message that isn't a reply.
async fn handle(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    env: Envelope,
    unlock: Option<crate::linux_unlock::Incoming>,
) -> Result<()> {
    let peer = session.peer;
    match env.t.as_str() {
        types::PING => {
            let ping: Ping = env.body()?;
            session.send(Envelope::new(types::PONG, &ping)?.reply_to(env.id)).await?;
        }
        types::EVENT_BATTERY => {
            let battery = env.body::<Battery>()?.sanitized();
            shared.emit(NodeEvent::Battery { device: peer, battery });
        }
        types::EVENT_UPDATE => {
            let hint = env.body::<nectarlink_protocol::messages::UpdateHint>()?;
            match hint.sanitized() {
                Some(hint) => shared.emit(NodeEvent::UpdateHint {
                    device: peer,
                    channel: hint.channel,
                    version: hint.version,
                }),
                None => tracing::debug!(peer = %peer.short(), "ignored a malformed update hint"),
            }
        }
        types::EVENT_DEVICE => {
            let info = env.body::<DeviceInfo>()?.sanitized();
            shared.store.update_info(&peer, &info)?;
            let effective = shared.store.get_peer(&peer).ok().flatten().map(|p| p.info).unwrap_or(info);
            shared.emit(NodeEvent::PeerInfoChanged { device: peer, info: effective });
        }
        types::HELLO_UPDATE => {
            let update: HelloUpdate = env.body()?;
            if let Some(info) = update.device.map(DeviceInfo::sanitized) {
                shared.store.update_info(&peer, &info)?;
                let effective = shared.store.get_peer(&peer).ok().flatten().map(|p| p.info).unwrap_or(info);
                shared.emit(NodeEvent::PeerInfoChanged { device: peer, info: effective });
            }
            let caps = update.caps.map(crate::features::sanitize_capabilities);
            let power = update.power.map(PowerLevel::effective);
            let had_caps = caps.is_some();
            if caps.is_some() || power.is_some() {
                shared.store.update_capabilities(&peer, caps.as_ref(), power)?;
            }
            if let Some(power) = power {
                shared.emit(NodeEvent::PeerPowerChanged { device: peer, power });
            }
            if let Some(allows) = update.allows {
                shared.peer_allows_changed(&peer, allows);
            }
            shared.refresh_capabilities(&peer);
            if had_caps {
                shared.send_toggles_state(session).await;
            }
        }
        types::PERM_ASK => {
            let ask: PermAsk = env.body()?;
            // Only a device that offers it handles it, and only well-formed asks.
            if shared.we_offer(PermAsk::CAP) && ask.is_valid() {
                shared.emit(NodeEvent::PermissionAsked { device: peer, what: ask.what });
            } else {
                tracing::debug!(peer = %peer.short(), "ignored a permission ask");
            }
        }
        types::DEVICE_RING => {
            let ring: Ring = env.body()?;
            shared.receive_ring(session, ring).await;
            session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
        }
        types::DEVICE_RING_STOPPED => {
            let stopped: RingStopped = env.body()?;
            shared.clear_remote_ring(peer, Some(stopped.token));
        }
        types::PAIR_REVOKE => {
            tracing::info!(peer = %peer.short(), "peer unpaired this device");
            // Forgetting the peer closes this session before its cleanup finishes.
            // Keep the cleanup alive when closing the session drops the reader.
            let shared = shared.clone();
            tokio::spawn(async move { shared.forget_peer(&peer).await })
                .await
                .map_err(|err| Error::Internal(err.to_string()))??;
        }
        t if t.starts_with("notify.") && crate::notifications::handle(shared, session, &env).await? => {}
        t if t.starts_with("chat.") && crate::chat::handle(shared, session, &env).await? => {}
        t if t.starts_with("media.") && crate::media::handle(shared, session, &env).await? => {}
        t if (t.starts_with("pc.") || t.starts_with("link.") || t.starts_with("task."))
            && crate::actions::handle(shared, session, &env).await? => {}
        t if t.starts_with("clip.") && crate::clipboard::handle(shared, session, &env).await? => {}
        t if t.starts_with("photos.") && crate::photos::handle(shared, session, &env).await? => {}
        t if t.starts_with("call.audio.") && crate::call_audio::handle(shared, session, &env).await? => {}
        t if t.starts_with("call.") && crate::calls::handle(shared, session, &env).await? => {}
        t if t.starts_with("contacts.") && crate::contacts::handle(shared, session, &env).await? => {}
        t if t.starts_with("sms.") && crate::sms::handle(shared, session, &env).await? => {}
        t if t.starts_with("backup.") && crate::backup::handle(shared, session, &env).await? => {}
        t if (t.starts_with("mirror.") || t.starts_with("pointer."))
            && crate::mirror::handle(shared, session, &env).await? => {}
        t if t.starts_with("webcam.") && crate::webcam::handle(shared, session, &env).await? => {}
        t if t.starts_with("mic.") && crate::mic::handle(shared, session, &env).await? => {}
        t if t.starts_with("diag.") && crate::diag_ask::handle(shared, session, &env).await? => {}
        t if t.starts_with("elevated.usb") && crate::elevated_usb::handle(shared, session, &env).await? => {}
        t if t.starts_with("camera.capture.")
            && crate::continuity_camera::handle(shared, session, &env).await? => {}
        t if t.starts_with("remote.") && crate::remote::handle(shared, session, &env).await? => {}
        t if t.starts_with("phone.toggle") && crate::toggles::handle(shared, session, &env).await? => {}
        t if t.starts_with("wallpaper.") && crate::wallpaper::handle(shared, session, &env).await? => {}
        t if (t.starts_with("proximity.") || t == nectarlink_protocol::messages::proximity::BEACON_STATE)
            && crate::proximity::handle(shared, session, &env).await? => {}
        t if (t.starts_with("deck.") || t == types::PC_AUDIO_SET || t == types::PC_RADIO_SET)
            && crate::deck::handle(shared, session, &env).await? => {}
        t if t.starts_with("storage.") && crate::storage::handle(shared, session, &env).await? => {}
        t if t.starts_with("unlock.linux.v1.")
            && crate::linux_unlock::handle(shared, session, &env, unlock).await? => {}
        t if t.starts_with("unlock.") && crate::unlock::handle(shared, session, &env).await? => {}
        t if (t == types::FILES_RESUME || t == types::FILES_CANCEL)
            && crate::transfer::handle_control(shared, peer, &env).await? => {}
        types::WAKE_RELAY => {
            let req = env.body::<WakeRelay>().ok();
            let shared_clone = shared.clone();
            let result = tokio::task::spawn_blocking(move || {
                // Only for a PC paired with this device, by an address it gave as its own.
                let info = req.as_ref().and_then(|r| known_wake_info(&shared_clone, &r.mac));
                let (Some(req), Some(info)) = (req, info) else { return Err(ErrorCode::Denied) };
                // Only to a subnet that PC gave as its own; anything else goes
                // to this network's broadcast, never to an address a peer picks.
                let bcast = req
                    .broadcast
                    .as_deref()
                    .map(str::trim)
                    .filter(|b| info.broadcasts.iter().any(|own| own.trim() == *b))
                    .and_then(|b| b.parse().ok());
                wake::send_magic_packet(req.mac, bcast).map_err(|_| ErrorCode::Internal)
            })
            .await
            .unwrap_or(Err(ErrorCode::Internal));
            if matches!(&result, Err(ErrorCode::Denied)) {
                tracing::debug!(peer = %peer.short(), "refusing to wake an address no paired PC gave");
            } else if result.is_err() {
                tracing::debug!("couldn't send Wake-on-LAN packet");
            }
            if env.id.is_some() {
                let reply = match result {
                    Ok(()) => Envelope::empty(types::OK),
                    Err(ErrorCode::Denied) => {
                        Envelope::error(ErrorCode::Denied, "not a paired PC's wake address")
                    }
                    Err(code) => Envelope::error(code, "couldn't send Wake-on-LAN packet"),
                };
                session.send(reply.reply_to(env.id)).await?;
            }
        }
        types::AUDIO_PCM => {
            // A rate or layout out of range would play at the wrong speed: dropped.
            if shared.toggle_on(&peer, crate::media::TOGGLE)
                && let Ok(frame) = env.body::<AudioPcmFrame>()
                && pcm_frame_ok(frame.sample_rate, frame.channels, frame.pcm.len())
            {
                shared.emit(NodeEvent::PcAudioFrame {
                    device: peer,
                    sample_rate: frame.sample_rate,
                    channels: frame.channels,
                    pcm: frame.pcm,
                });
            }
        }
        other => {
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Unsupported, format!("unknown message type {other}"));
                session.send(reply.reply_to(env.id)).await?;
            }
            // Unknown one-way messages are ignored (forward compatibility).
        }
    }
    Ok(())
}

/// Background requests one peer may have running at a time.
const MAX_BACKGROUND_RPCS: usize = 32;

/// Of those, how many may be the phone's folders (`storage.*`): Explorer or
/// an indexer walking them, or a burst of changes read again, mustn't take
/// every slot and turn away an app window, its app list or the call log (#1283).
const MAX_STORAGE_RPCS: usize = 8;

/// Requests about the phone's folders, which share [`MAX_STORAGE_RPCS`].
fn is_storage_rpc(t: &str) -> bool {
    matches!(
        t,
        types::STORAGE_LIST
            | types::STORAGE_MKDIR
            | types::STORAGE_RENAME
            | types::STORAGE_DELETE
            | types::STORAGE_THUMB
    )
}

/// The slots one peer's background requests run in.
struct Slots {
    background: Arc<tokio::sync::Semaphore>,
    storage: Arc<tokio::sync::Semaphore>,
    /// For the Linux unlock opt-out alone, so it gets through a full house.
    unlock_cleanup: Arc<tokio::sync::Semaphore>,
}

/// What a background request holds while it runs.
struct SlotPermit {
    _background: tokio::sync::OwnedSemaphorePermit,
    _storage: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl Slots {
    fn new() -> Self {
        Slots {
            background: Arc::new(tokio::sync::Semaphore::new(MAX_BACKGROUND_RPCS)),
            storage: Arc::new(tokio::sync::Semaphore::new(MAX_STORAGE_RPCS)),
            unlock_cleanup: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }

    /// A slot for a request of type `t` (`forget_all`: the unlock opt-out),
    /// or None when its share is full.
    fn take(&self, t: &str, forget_all: bool) -> Option<SlotPermit> {
        if forget_all {
            let permit = self.unlock_cleanup.clone().try_acquire_owned().ok()?;
            return Some(SlotPermit { _background: permit, _storage: None });
        }
        let storage =
            if is_storage_rpc(t) { Some(self.storage.clone().try_acquire_owned().ok()?) } else { None };
        let background = self.background.clone().try_acquire_owned().ok()?;
        Some(SlotPermit { _background: background, _storage: storage })
    }
}

/// Concurrent incoming data streams allowed from one peer at a time.
const MAX_INCOMING_STREAMS: usize = 32;

/// Streams the other device opens (file transfers), each handled on its own.
async fn streams(session: &Arc<Session>, shared: &Weak<Shared>) {
    let limit = Arc::new(tokio::sync::Semaphore::new(MAX_INCOMING_STREAMS));
    while let Ok((mut send, recv)) = session.conn.accept_bi().await {
        session.touch_rx();
        session.traffic.received(crate::traffic::STREAM, 0);
        if session.on_bluetooth() {
            let _ = send.reset(VarInt::from_u32(ErrorCode::Unsupported.close_code()));
            continue;
        }
        let Some(shared) = shared.upgrade() else { return };
        let Ok(permit) = limit.clone().acquire_owned().await else { return };
        let session = session.clone();
        tokio::spawn(async move {
            crate::transfer::accept_stream(shared, session, send, recv).await;
            drop(permit);
        });
    }
}

async fn datagrams(session: &Arc<Session>, shared: &Weak<Shared>) {
    loop {
        match session.conn.read_datagram().await {
            Ok(bytes) => {
                session.touch_rx();
                session.traffic.received(crate::traffic::DATAGRAM, bytes.len());
                if session.on_bluetooth() {
                    continue;
                }
                let Some(shared) = shared.upgrade() else { return };
                if bytes.len() > 10 && &bytes[0..4] == b"NLPA" {
                    let sample_rate = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                    let channels = bytes[8];
                    let pcm = bytes[10..].to_vec();
                    if shared.toggle_on(&session.peer, crate::media::TOGGLE)
                        && pcm_frame_ok(sample_rate, channels, pcm.len())
                    {
                        shared.emit(NodeEvent::PcAudioFrame {
                            device: session.peer,
                            sample_rate,
                            channels,
                            pcm,
                        });
                    }
                } else if bytes.first() == Some(&nectarlink_protocol::pen::DATAGRAM_TAG) {
                    crate::pen::handle_datagram(&shared, session, &bytes);
                } else {
                    crate::remote::handle_datagram(&shared, session.peer, &bytes);
                }
            }
            Err(_) => {
                // If datagrams aren't available on this connection, stay parked
                // until the session ends rather than tearing it down.
                std::future::pending::<()>().await;
            }
        }
    }
}

/// After a network change: closes `session` if this network no longer allows
/// it, and with `check_reachable`, if it doesn't answer a ping within 2 s.
/// A change that only added addresses passes `false` (#1418).
pub(crate) async fn probe_after_network_change(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    check_reachable: bool,
) {
    if !session.is_alive() {
        return;
    }
    if !shared.is_connection_allowed(&session.conn) {
        tracing::info!(
            peer = %session.peer.short(),
            paths = %shared.path_kinds(&session.conn),
            "closing non-LAN session after network change"
        );
        session.close(CLOSE_NORMAL, b"away mode disabled");
        return;
    }
    // A network change doesn't touch a Bluetooth link, and its round trip
    // often takes longer than this probe waits: an idle link wakes slowly,
    // and the answer can be queued behind a larger message. The probe closed
    // a working link each time either device saw a network event, so the
    // heartbeat, which allows for a slow link, watches it instead (#1220).
    if !check_reachable || session.on_bluetooth() {
        return;
    }
    let probe_start = Instant::now();
    let Ok(ping) = Envelope::new(types::PING, &Ping { ts: 0 }) else { return };
    if session.request(ping, Duration::from_millis(2000)).await.is_err() && !session.rx_since(probe_start) {
        tracing::info!(peer = %session.peer.short(), "closing unreachable session after network change");
        session.close(CLOSE_NORMAL, b"network lost");
    }
}

/// Once a minute, says in the log what the control stream carried by message
/// type, with the whole connection's bytes beside it (the difference is
/// mirroring, sound, files and the like on their own streams). Types and
/// counts only ([`crate::traffic`]).
async fn report_traffic(session: &Session) {
    let mut interval = tokio::time::interval(crate::traffic::REPORT_EVERY);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    interval.tick().await;
    let stats = session.conn.stats();
    let (mut udp_tx, mut udp_rx) = (stats.udp_tx.bytes, stats.udp_rx.bytes);
    loop {
        interval.tick().await;
        let stats = session.conn.stats();
        let (link_out, link_in) =
            (stats.udp_tx.bytes.saturating_sub(udp_tx), stats.udp_rx.bytes.saturating_sub(udp_rx));
        (udp_tx, udp_rx) = (stats.udp_tx.bytes, stats.udp_rx.bytes);
        let kinds = session.traffic.take_minute();
        let (sent, received, top) = crate::traffic::summary(&kinds);
        let busy = crate::traffic::is_busy(&[sent, received, link_out, link_in]);
        if top.is_empty() && !busy {
            continue;
        }
        // The activity log writes numbers and the `t` field as they are.
        macro_rules! at_level {
            ($level:ident) => {{
                tracing::$level!(peer = %session.peer.short(), sent, received, link_out, link_in, "link traffic in the last minute");
                for k in top {
                    tracing::$level!(
                        peer = %session.peer.short(),
                        t = %k.kind,
                        sent = k.sent,
                        sent_bytes = k.sent_bytes,
                        received = k.received,
                        received_bytes = k.received_bytes,
                        "link traffic by kind"
                    );
                }
            }};
        }
        if busy {
            at_level!(info);
        } else {
            at_level!(debug);
        }
    }
}

async fn heartbeat(session: &Arc<Session>, shared: &Weak<Shared>) {
    let started = Instant::now();
    let mut interval = tokio::time::interval(EVIDENCE_WINDOW);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let rtt_every = (HEARTBEAT_INTERVAL.as_millis() / EVIDENCE_WINDOW.as_millis()).max(1) as u64;
    let mut ticks: u64 = 0;
    let mut last_received = received_bytes(session);
    loop {
        interval.tick().await;
        ticks += 1;
        // Every look: a session that moved off the LAN while that isn't
        // allowed closes, whether or not anything is sent.
        if let Some(shared_arc) = shared.upgrade()
            && !shared_arc.is_connection_allowed(&session.conn)
        {
            tracing::info!(
                peer = %session.peer.short(),
                paths = %shared_arc.path_kinds(&session.conn),
                "closing session on disallowed non-LAN path"
            );
            session.close(CLOSE_NORMAL, b"away mode disabled");
            return;
        }
        let received = received_bytes(session);
        // The first look checks the new session end to end; after that, the
        // peer's packets arriving are enough, and only silence is probed.
        let alive_on_its_own = ticks > 1 && received > last_received;
        last_received = received;
        if alive_on_its_own {
            if ticks.is_multiple_of(rtt_every)
                && let Some(rtt) = transport_rtt_ms(session)
            {
                set_rtt(session, shared, rtt);
            }
            continue;
        }
        if !probe(session, shared, started).await {
            return;
        }
        last_received = received_bytes(session);
    }
}

/// Pings the peer, and once more if no answer came. Returns false after
/// closing a session that's gone: no answer and nothing at all arrived.
async fn probe(session: &Arc<Session>, shared: &Weak<Shared>, started: Instant) -> bool {
    let sent_at = Instant::now();
    let received = received_bytes(session);
    let ts = sent_at.duration_since(started).as_millis() as u64;
    let Ok(ping) = Envelope::new(types::PING, &Ping { ts }) else { return true };
    session.heartbeat_pings.fetch_add(1, Ordering::Relaxed);
    match session.request(ping, HEARTBEAT_TIMEOUT).await {
        Ok(reply) if reply.t == types::PONG => {
            let rtt = sent_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
            set_rtt(session, shared, rtt);
            true
        }
        Ok(_) => true,
        Err(_) if session.rx_since(sent_at) => true,
        // No answer, but the peer's packets are arriving: a slow link is full
        // of what's being sent, and the answer is queued behind it.
        Err(_) if received_bytes(session) > received => true,
        Err(e) => {
            // Retry once; if still unreachable and no frames arrived, close.
            let retry_ts = started.elapsed().as_millis() as u64;
            let alive = if let Ok(retry_ping) = Envelope::new(types::PING, &Ping { ts: retry_ts }) {
                matches!(session.request(retry_ping, HEARTBEAT_RETRY_TIMEOUT).await, Ok(r) if r.t == types::PONG)
                    || session.rx_since(sent_at)
            } else {
                session.rx_since(sent_at)
            };
            if !alive && received_bytes(session) <= received {
                tracing::info!(peer = %session.peer.short(), error = %e, "heartbeat timed out; closing dead session");
                session.close(CLOSE_NORMAL, b"heartbeat timeout");
                // A session that died over a cable usually died with the tunnel (adb's
                // forward stalled, the phone's app was frozen). Nothing is sent through
                // it once the session is gone, so its silence check never fires and the
                // reconnect keeps dialing into it: close it so a fresh one is opened.
                session.recycle_usb_tunnel();
                return false;
            }
            true
        }
    }
}

/// Watches iroh's path changes and publishes the session's classified path as
/// soon as it settles, instead of waiting for the next heartbeat.
async fn watch_paths(session: &Arc<Session>, shared: &Weak<Shared>) {
    use n0_future::StreamExt;

    let mut snapshots = session.conn.paths_stream();
    let mut pending: Option<ConnectionPath> = None;
    let debounce = tokio::time::sleep(Duration::ZERO);
    tokio::pin!(debounce);

    loop {
        tokio::select! {
            snapshot = snapshots.next() => {
                let Some(paths) = snapshot else {
                    // The stream ends with the connection; stay parked so
                    // `conn.closed()` and the other tasks end the session.
                    return std::future::pending().await;
                };
                if paths.is_empty() {
                    // No open paths (closing); wait rather than publishing a fallback.
                    pending = None;
                    continue;
                }
                let Some(shared_arc) = shared.upgrade() else {
                    return std::future::pending().await;
                };
                let shown = shared_arc.link(&session.peer, None);
                let path = session.path();
                if path_changed(&shown, path) {
                    if pending != Some(path) {
                        pending = Some(path);
                        debounce.as_mut().reset(tokio::time::Instant::now() + PATH_CHANGE_DEBOUNCE);
                    }
                } else {
                    pending = None;
                }
            }
            () = &mut debounce, if pending.is_some() => {
                pending = None;
                let Some(shared_arc) = shared.upgrade() else {
                    return std::future::pending().await;
                };
                if !session.is_alive() {
                    return std::future::pending().await;
                }
                if session.conn.paths().is_empty() {
                    continue;
                }
                let shown = shared_arc.link(&session.peer, None);
                let path = session.path();
                if path_changed(&shown, path) {
                    if let Some(rtt) = transport_rtt_ms(session) {
                        session.rtt_ms.store(rtt, Ordering::Relaxed);
                    }
                    shared_arc.publish_online(session);
                }
            }
        }
    }
}

/// Keeps the round-trip time, and tells the app when it moved by 5 ms or
/// more, or when the connection moved to another kind of path (Wi-Fi to USB
/// tethering can keep much the same round trip).
fn set_rtt(session: &Arc<Session>, shared: &Weak<Shared>, rtt: u32) {
    let previous = session.rtt_ms.swap(rtt, Ordering::Relaxed);
    let Some(shared_arc) = shared.upgrade() else { return };
    if link_news(previous, rtt, &shared_arc.link(&session.peer, None), session.path()) {
        shared_arc.publish_online(session);
    }
}

/// Whether the session's classified `path` differs from the link last
/// published, `shown`.
fn path_changed(shown: &LinkState, path: ConnectionPath) -> bool {
    !matches!(shown, LinkState::Online { path: shown, .. } if *shown == path)
}

/// Whether a session with round trip `rtt` (`previous` before) on `path`
/// has anything to tell over the link last published, `shown`.
fn link_news(previous: u32, rtt: u32, shown: &LinkState, path: ConnectionPath) -> bool {
    previous.abs_diff(rtt) >= 5 || path_changed(shown, path)
}

/// QUIC's smoothed round-trip time on the path in use, end to end over the
/// relay too, refreshed by every acknowledgement (keepalives included).
fn transport_rtt_ms(session: &Session) -> Option<u32> {
    session
        .conn
        .paths()
        .iter()
        .find(|p| p.is_selected())
        .map(|p| p.rtt().as_millis().min(u128::from(u32::MAX)) as u32)
}

/// All that has arrived on this connection, acknowledgements included:
/// nothing does from a peer that's gone.
fn received_bytes(session: &Session) -> u64 {
    session.conn.stats().udp_rx.bytes
}

#[cfg(test)]
mod tests {
    use super::{
        Gateway, address_kind, asks_when_unsure, bad_message_reply, encode_outgoing_into, gateway_at,
        is_background_rpc, is_current_gateway, is_lan_ip, is_lan_peer_ip, is_on_own_link, is_peer_router,
        is_private_lan_ip, is_same_ipv6_subnet, is_same_subnet, is_tailnet_ip, is_tunnel_path, link_news,
        outgoing_frame, path_changed, paths_avoid_tunnel, paths_use_tunnel, pcm_frame_ok,
        unsent_request_answer,
    };
    use crate::events::{ConnectionPath, LinkState};
    use std::net::{IpAddr, Ipv6Addr, SocketAddr};

    #[test]
    fn only_the_tunnels_own_loopback_port_is_its_path() {
        let tunnel: SocketAddr = "127.0.0.1:40100".parse().unwrap();
        let ip = |s: &str| iroh::TransportAddr::Ip(s.parse().unwrap());
        assert!(is_tunnel_path(&ip("127.0.0.1:40100"), tunnel));
        assert!(is_tunnel_path(&ip("[::1]:40100"), tunnel));
        assert!(is_tunnel_path(&ip("[::ffff:127.0.0.1]:40100"), tunnel));
        // The tunnel that replaced it, the LAN on the same port and the relay
        // are other paths: a session on one of them keeps going.
        assert!(!is_tunnel_path(&ip("127.0.0.1:40200"), tunnel));
        assert!(!is_tunnel_path(&ip("192.168.1.20:40100"), tunnel));
        let relay = iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap());
        assert!(!is_tunnel_path(&relay, tunnel));
    }

    #[test]
    fn paths_avoid_and_use_tunnel_handle_unselected_open_paths() {
        let tunnel: SocketAddr = "127.0.0.1:40100".parse().unwrap();
        let tunnel_v4 = iroh::TransportAddr::Ip(tunnel);
        let tunnel_v6_mapped = iroh::TransportAddr::Ip("[::ffff:127.0.0.1]:40100".parse().unwrap());
        let lan = iroh::TransportAddr::Ip("192.168.1.20:51234".parse().unwrap());
        let relay = iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap());
        let avoids = |paths: &[(&iroh::TransportAddr, bool)]| {
            paths_avoid_tunnel(paths.iter().map(|&(addr, selected)| (is_tunnel_path(addr, tunnel), selected)))
        };
        let uses = |paths: &[(&iroh::TransportAddr, bool)]| {
            paths_use_tunnel(paths.iter().map(|&(addr, selected)| (is_tunnel_path(addr, tunnel), selected)))
        };

        // Selected non-tunnel path keeps the session.
        assert!(avoids(&[(&lan, true)]));
        assert!(!uses(&[(&lan, true)]));
        assert!(avoids(&[(&lan, true), (&tunnel_v4, false)]));
        assert!(!uses(&[(&lan, true), (&tunnel_v4, false)]));

        // Non-empty open LAN or relay path with no selected entry (iroh 1.3 after
        // a probe or Windows local address change) still avoids the tunnel.
        assert!(avoids(&[(&lan, false)]));
        assert!(!uses(&[(&lan, false)]));
        assert!(avoids(&[(&relay, false)]));
        assert!(avoids(&[(&tunnel_v4, false), (&lan, false)]));
        assert!(!uses(&[(&tunnel_v4, false), (&lan, false)]));

        // Dead tunnel only (selected or unselected) or empty paths do not avoid it,
        // so real tunnel drops close promptly.
        assert!(!avoids(&[(&tunnel_v4, true)]));
        assert!(uses(&[(&tunnel_v4, true)]));
        assert!(!avoids(&[(&tunnel_v4, false)]));
        assert!(uses(&[(&tunnel_v4, false)]));
        assert!(!avoids(&[(&tunnel_v6_mapped, false)]));
        assert!(uses(&[(&tunnel_v6_mapped, false)]));
        assert!(!avoids(&[]));
        assert!(!uses(&[]));

        // Explicitly selected tunnel path does not avoid it even with a backup path.
        assert!(!avoids(&[(&tunnel_v4, true), (&lan, false)]));
        assert!(uses(&[(&tunnel_v4, true), (&lan, false)]));
    }

    #[test]
    fn a_relay_address_is_not_a_direct_path_for_phone_unlock() {
        let relay = iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap());
        assert_eq!(super::direct_ip_addr(&relay), None);
    }

    #[test]
    fn private_lan_ip_leaves_out_tailnet_cgnat_and_wan() {
        for ok in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.20",
            "169.254.3.4",
            "::1",
            "fe80::1",
            "fd00::5",
        ] {
            assert!(is_private_lan_ip(ok.parse().unwrap()), "expected {ok} to be private");
        }
        for no in [
            "100.64.0.1",
            "100.100.100.100",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
            "8.8.8.8",
            "2001:4860::8888",
            "::ffff:100.64.0.1",
        ] {
            assert!(!is_private_lan_ip(no.parse().unwrap()), "expected {no} not to be private");
        }
        assert!(is_private_lan_ip("::ffff:192.168.1.2".parse().unwrap()));
    }

    #[test]
    fn frames_built_in_place_match_encode_frame_up_to_the_limit() {
        use nectarlink_protocol::{
            Envelope, ErrorCode, MAX_FRAME_LEN, decode_frame, encode_frame,
            messages::{ErrorBody, types},
        };
        let message = |len: usize| Envelope::new(types::NOTIFY_POSTED, &"x".repeat(len)).unwrap().with_id(3);
        // A text body takes a 5-byte head past 65,535 bytes, and 1 byte when empty.
        let at_limit = MAX_FRAME_LEN - (message(0).to_cbor().len() - 1 + 5);
        assert_eq!(message(at_limit).to_cbor().len(), MAX_FRAME_LEN);
        let mut buf = Vec::new();
        for len in [0usize, 100, 16_000, 70_000, at_limit] {
            let env = message(len);
            let start = encode_outgoing_into(&env, &mut buf).expect("it fits");
            assert_eq!(&buf[start..], &encode_frame(&env.to_cbor()).unwrap()[..], "len {len}");
        }
        // One byte more is left out, or answered with an error if it was a reply.
        assert_eq!(encode_outgoing_into(&message(at_limit + 1), &mut buf), None);
        let start = encode_outgoing_into(&message(at_limit + 1).reply_to(Some(9)), &mut buf)
            .expect("an error in its place");
        let (payload, used) = decode_frame(&buf[start..]).unwrap().unwrap();
        assert_eq!(start + used, buf.len());
        let error = Envelope::from_cbor(payload).unwrap();
        assert_eq!((error.t.as_str(), error.re), (types::ERROR, Some(9)));
        assert_eq!(error.body::<ErrorBody>().unwrap().code, ErrorCode::FrameTooLarge);
    }

    #[test]
    fn a_move_to_another_path_is_news_even_at_the_same_round_trip() {
        let wifi = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 12 };
        assert!(!link_news(12, 14, &wifi, ConnectionPath::Lan), "a small change on the same path");
        assert!(link_news(12, 20, &wifi, ConnectionPath::Lan), "5 ms or more");
        assert!(link_news(12, 12, &wifi, ConnectionPath::UsbNetwork), "Wi-Fi to USB tethering");
        assert!(link_news(12, 12, &LinkState::Connecting, ConnectionPath::Lan));
    }

    #[test]
    fn path_changed_detects_only_different_or_unpublished_paths() {
        let bt = LinkState::Online { path: ConnectionPath::Bluetooth, rtt_ms: 40 };
        assert!(!path_changed(&bt, ConnectionPath::Bluetooth));
        assert!(path_changed(&bt, ConnectionPath::Lan));
        assert!(path_changed(&bt, ConnectionPath::Relay));
        assert!(path_changed(&LinkState::Connecting, ConnectionPath::Lan));
        assert!(path_changed(&LinkState::Offline { last_seen: None }, ConnectionPath::Lan));
    }

    #[test]
    fn a_message_too_large_to_send_fails_alone() {
        use nectarlink_protocol::{Envelope, ErrorCode, messages::types};
        let small = Envelope::empty(types::OK).reply_to(Some(4));
        assert_eq!(outgoing_frame(&small), Some(small.to_cbor()));
        let huge = Envelope::new(types::NOTIFY_POSTED, &"x".repeat(2 << 20)).unwrap();
        assert_eq!(outgoing_frame(&huge), None, "left out");
        let reply = outgoing_frame(&huge.clone().reply_to(Some(7))).expect("an error in its place");
        let error = Envelope::from_cbor(&reply).unwrap();
        assert_eq!((error.t.as_str(), error.re), (types::ERROR, Some(7)));
        let body: nectarlink_protocol::messages::ErrorBody = error.body().unwrap();
        assert_eq!(body.code, ErrorCode::FrameTooLarge);

        // A request left out is answered here, so its asker doesn't wait it out.
        let request = huge.clone().with_id(11);
        assert_eq!(outgoing_frame(&request), None);
        let answer = unsent_request_answer(&request).expect("answered");
        assert_eq!((answer.t.as_str(), answer.re), (types::ERROR, Some(11)));
        let body: nectarlink_protocol::messages::ErrorBody = answer.body().unwrap();
        assert_eq!(body.code, ErrorCode::FrameTooLarge);
        assert!(unsent_request_answer(&huge).is_none(), "nobody waits on a one-way message");
        assert!(unsent_request_answer(&huge.reply_to(Some(7))).is_none());
    }

    #[test]
    fn slow_phone_requests_run_beside_the_control_stream() {
        use nectarlink_protocol::messages::types;
        for t in [
            types::DIAG_ASK,
            types::ELEVATED_USB_START,
            types::MIRROR_APPS,
            types::MIRROR_APP_UNINSTALL,
            types::MIRROR_APP_MANAGE,
            types::MIRROR_WINDOWS,
            types::MIRROR_DISPLAYS,
            types::POINTER_WHERE,
            types::UNLOCK_REQUEST,
        ] {
            assert!(is_background_rpc(t), "{t}");
        }
        // Order matters for these.
        for t in [types::PING, types::MEDIA_COMMAND, types::POINTER_MOVE] {
            assert!(!is_background_rpc(t), "{t}");
        }
        // Every request the phone may ask its owner about first ("Allow
        // once?") runs beside the stream, at least while it would ask.
        for t in [
            types::MIRROR_START,
            types::WEBCAM_START,
            types::STORAGE_LIST,
            types::MIC_START,
            types::PHOTOS_DELETE,
            types::PHONE_TOGGLE_SET,
        ] {
            assert!(is_background_rpc(t) || asks_when_unsure(t), "{t}");
        }
        assert!(!asks_when_unsure(types::PING));
    }

    /// A flood of folder listings takes its share of the slots, and an app
    /// window still starts beside it (#1283).
    #[test]
    fn folder_requests_cant_take_every_background_slot() {
        use super::{MAX_BACKGROUND_RPCS, MAX_STORAGE_RPCS, Slots, is_storage_rpc};
        use nectarlink_protocol::messages::types;
        let slots = Slots::new();
        let listings: Vec<_> =
            (0..MAX_STORAGE_RPCS).map(|_| slots.take(types::STORAGE_LIST, false).unwrap()).collect();
        assert!(slots.take(types::STORAGE_LIST, false).is_none(), "the folders' share is full");
        assert!(slots.take(types::STORAGE_DELETE, false).is_none(), "every storage request shares it");
        assert!(slots.take(types::STORAGE_THUMB, false).is_none(), "thumbnails share the storage budget");
        let others: Vec<_> = (MAX_STORAGE_RPCS..MAX_BACKGROUND_RPCS)
            .map(|_| slots.take(types::MIRROR_START, false).expect("an app window starts"))
            .collect();
        assert!(slots.take(types::MIRROR_APPS, false).is_none(), "the overall limit still holds");
        assert!(slots.take(types::LINUX_UNLOCK_FORGET, true).is_some(), "the opt-out has its own");
        drop(listings);
        assert!(slots.take(types::STORAGE_LIST, false).is_some(), "a slot back once one ends");
        drop(others);
        for t in [
            types::STORAGE_LIST,
            types::STORAGE_MKDIR,
            types::STORAGE_RENAME,
            types::STORAGE_DELETE,
            types::STORAGE_THUMB,
        ] {
            assert!(is_storage_rpc(t), "{t}");
        }
        for t in [types::MIRROR_START, types::MIRROR_APPS, types::CALL_LOG, types::PHOTOS_LIST] {
            assert!(!is_storage_rpc(t), "{t}");
        }
    }

    #[test]
    fn an_address_inside_this_devices_own_networks_is_on_this_network() {
        let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
        let net = |s: &str| -> netdev::ipnet::IpNet { s.parse().unwrap() };
        let own = [
            net("2401:4900:1c3a:7d10::25/64"),
            net("fe80::1/64"),
            net("192.168.1.5/24"),
            net("134.136.20.15/22"),
        ];
        // The phone's (temporary) IPv6 address on the same router.
        assert!(is_on_own_link(ip("2401:4900:1c3a:7d10:9f3e:21aa:4b0c:77d2"), &own));
        // The phone on mobile data: the carrier gives it another prefix.
        assert!(!is_on_own_link(ip("2401:4900:51c2:88e1::1"), &own));
        assert!(!is_on_own_link(ip("2401:4900:1c3a:7d11::9"), &own));
        // A network numbered from a public IPv4 range, with its real prefix (#774).
        assert!(is_on_own_link(ip("134.136.22.88"), &own));
        assert!(!is_on_own_link(ip("134.136.24.88"), &own));
        assert!(!is_on_own_link(ip("49.36.10.2"), &own));
        assert!(is_on_own_link(ip("::ffff:134.136.21.3"), &own));
        // Odd addresses never match.
        assert!(!is_on_own_link(ip("::1"), &own));
        assert!(!is_on_own_link(ip("ff02::1"), &own));
        assert!(!is_on_own_link(ip("255.255.255.255"), &own));
        assert!(!is_on_own_link(ip("224.0.0.251"), &own));
        // Implausibly wide prefixes (a VPN's) don't make the internet local.
        assert!(!is_on_own_link(ip("8.8.8.8"), &[net("10.2.0.2/1")]));
        assert!(!is_on_own_link(ip("2a00::1"), &[net("2a00::5/16")]));
    }

    /// A PC on the phone's hotspot: the phone is its router, at its hotspot
    /// address, and its mobile addresses (CLAT's 192.0.0.4, the carrier's
    /// IPv6) are reached through it too (#945).
    #[test]
    fn a_peer_found_at_the_default_gateway_stays_this_devices_router_only_on_that_network() {
        let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
        let hotspot = [
            Gateway { ip: ip("192.168.43.1"), mac: [0x2a, 1, 2, 3, 4, 5] },
            Gateway { ip: ip("fe80::28:1ff:fe02:304"), mac: [0x2a, 1, 2, 3, 4, 5] },
        ];
        // Found at the hotspot address, as IPv4 or IPv4-mapped; the mobile ones aren't routers.
        let seen = gateway_at(ip("192.168.43.1"), &hotspot).expect("the phone is the router");
        assert_eq!(gateway_at(ip("::ffff:192.168.43.1"), &hotspot), Some(seen));
        assert_eq!(gateway_at(ip("192.0.0.4"), &hotspot), None);
        assert_eq!(gateway_at(ip("2409:4060:2e8a:51c4::1a"), &hotspot), None);
        assert!(is_current_gateway(&seen, &hotspot));

        // Another network whose router has the same address isn't the phone.
        let other_router = [Gateway { ip: ip("192.168.43.1"), mac: [0x70, 9, 8, 7, 6, 5] }];
        assert!(!is_current_gateway(&seen, &other_router));
        // Off the hotspot, at home: no longer its router.
        let home = [Gateway { ip: ip("192.168.1.1"), mac: [0x70, 9, 8, 7, 6, 5] }];
        assert!(!is_current_gateway(&seen, &home));
        assert!(!is_current_gateway(&seen, &[]));
        // A link-layer address the OS didn't resolve compares by address alone.
        let unresolved = [Gateway { ip: ip("192.168.43.1"), mac: [0; 6] }];
        assert!(is_current_gateway(&seen, &unresolved));
    }

    /// The Connection Doctor doesn't blame a router for keeping a PC and a
    /// phone apart when the phone is the PC's router (#1418).
    #[test]
    fn a_peer_announcing_the_gateway_address_is_this_devices_router() {
        let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
        let addr = |s: &str| -> SocketAddr { s.parse().unwrap() };
        let hotspot = [
            Gateway { ip: ip("192.168.43.1"), mac: [0x2a, 1, 2, 3, 4, 5] },
            Gateway { ip: ip("fe80::28:1ff:fe02:304"), mac: [0x2a, 1, 2, 3, 4, 5] },
        ];
        // The phone announces its hotspot address among its mobile ones.
        let announced = [addr("[2409:4060:2e8a:51c4::1a]:4242"), addr("192.168.43.1:4242")];
        assert!(is_peer_router(&announced, None, &hotspot));
        // A phone on the same Wi-Fi as the PC, at another address: a router sits between them.
        let home = [Gateway { ip: ip("192.168.1.1"), mac: [0x70, 9, 8, 7, 6, 5] }];
        assert!(!is_peer_router(&[addr("192.168.1.55:4242")], None, &home));
        // Announcing nothing that's a gateway, but found at the gateway in use by a connection.
        let seen = Gateway { ip: ip("192.168.43.1"), mac: [0x2a, 1, 2, 3, 4, 5] };
        assert!(is_peer_router(&[addr("192.0.0.4:4242")], Some(&seen), &hotspot));
        // Found there once, but this PC has moved to another network since.
        assert!(!is_peer_router(&[], Some(&seen), &home));
        // The OS names no gateway: it can't be told, so it isn't.
        assert!(!is_peer_router(&announced, Some(&seen), &[]));
    }

    #[test]
    fn address_kinds_say_what_a_path_is_without_the_address() {
        let kind = |s: &str| address_kind(s.parse().unwrap());
        assert_eq!(kind("192.168.1.9"), "v4-private");
        assert_eq!(kind("100.101.102.103"), "v4-tailnet");
        assert_eq!(kind("49.36.10.2"), "v4-public");
        assert_eq!(kind("fe80::1"), "v6-link-local");
        assert_eq!(kind("fd7a:115c:a1e0::1"), "v6-tailnet");
        assert_eq!(kind("fd00::5"), "v6-ula");
        assert_eq!(kind("2401:4900:1c3a:7d10::25"), "v6-global");
        assert_eq!(kind("::ffff:10.0.0.2"), "v4-private");
    }

    #[test]
    fn same_subnet_compares_v4_24_and_v6_64() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(is_same_subnet(ip("203.0.113.5"), ip("203.0.113.200")));
        assert!(!is_same_subnet(ip("203.0.113.5"), ip("203.0.114.5")));
        assert!(is_same_subnet(ip("2001:db8:1:2::a"), ip("2001:db8:1:2:ffff::1")));
        assert!(!is_same_subnet(ip("2001:db8:1:2::a"), ip("2001:db8:1:3::a")));
        assert!(is_same_subnet(ip("::ffff:203.0.113.5"), ip("203.0.113.9")));
        assert!(!is_same_subnet(ip("203.0.113.5"), ip("2001:db8::1")));
    }

    #[test]
    fn lan_ip_accepts_private_local_and_tailnet_and_rejects_wan() {
        for ok in [
            "127.0.0.1",
            "192.168.1.42",
            "10.0.0.15",
            "172.16.5.2",
            "169.254.10.20",
            "::1",
            "fe80::1234",
            "fd12:3456:789a::1",
            "100.64.0.1",
            "100.101.102.103",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
        ] {
            let ip: IpAddr = ok.parse().unwrap();
            assert!(is_lan_ip(ip), "expected {ok} to be treated as LAN IP");
        }

        for bad in
            ["8.8.8.8", "100.63.255.255", "100.128.0.1", "2001:4860:4860::8888", "2401:4900:1c2a:8b00::1"]
        {
            let ip: IpAddr = bad.parse().unwrap();
            assert!(!is_lan_ip(ip), "expected {bad} to be rejected as non-LAN IP");
        }
    }

    #[test]
    fn a_public_address_the_peer_announced_over_mdns_counts_as_lan() {
        let announced: Vec<SocketAddr> = vec!["192.1.1.208:49806".parse().unwrap()];
        // The peer's own address, on any port and IPv4-mapped too.
        for ok in ["192.1.1.208", "::ffff:192.1.1.208"] {
            assert!(is_lan_peer_ip(ok.parse().unwrap(), &announced), "expected {ok} to be LAN");
        }
        // Private addresses need no announcement.
        assert!(is_lan_peer_ip("192.168.1.42".parse().unwrap(), &[]));
        // Other public addresses, even next to it, stay out.
        for bad in ["192.1.1.209", "8.8.8.8", "2001:4860:4860::8888"] {
            assert!(!is_lan_peer_ip(bad.parse().unwrap(), &announced), "expected {bad} not to be LAN");
        }
        assert!(!is_lan_peer_ip("192.1.1.208".parse().unwrap(), &[]));
    }

    #[test]
    fn tailnet_ip_matches_only_tailscale_ranges() {
        for ok in [
            "100.64.0.0",
            "100.100.100.100",
            "100.127.255.255",
            "fd7a:115c:a1e0:ab12::1",
            "::ffff:100.64.1.2",
        ] {
            assert!(is_tailnet_ip(ok.parse().unwrap()), "expected {ok} to be a tailnet IP");
        }
        for bad in ["100.63.0.1", "100.128.0.1", "192.168.1.1", "fd7a:115c:a1e1::1", "fd12::1"] {
            assert!(!is_tailnet_ip(bad.parse().unwrap()), "expected {bad} not to be a tailnet IP");
        }
    }

    #[test]
    fn ipv6_same_subnet_matches_dual_stack_router_prefix_and_rejects_cellular() {
        let pc_wifi: Ipv6Addr = "2001:db8:2042:8b43:894c:6df4:ca1c:7561".parse().unwrap();
        let phone_wifi: Ipv6Addr = "2001:db8:2042:8b43:a9eb:bf3f:78e8:35bf".parse().unwrap();
        let phone_lte: Ipv6Addr = "2001:db8:1c2a:9911:1122:3344:5566:7788".parse().unwrap();
        assert!(is_same_ipv6_subnet(pc_wifi, phone_wifi));
        assert!(!is_same_ipv6_subnet(pc_wifi, phone_lte));
    }

    #[test]
    fn pc_audio_frames_must_be_whole_16_bit_frames_at_a_sane_rate() {
        assert!(pcm_frame_ok(48_000, 2, 960));
        assert!(pcm_frame_ok(8_000, 1, 2));
        assert!(!pcm_frame_ok(48_000, 2, 962), "half a stereo frame");
        assert!(!pcm_frame_ok(48_000, 1, 3), "half a sample");
        assert!(!pcm_frame_ok(48_000, 2, 0));
        assert!(!pcm_frame_ok(7_999, 1, 2));
        assert!(!pcm_frame_ok(4_000_000_000, 2, 4));
        assert!(!pcm_frame_ok(48_000, 3, 6));
        assert!(!pcm_frame_ok(48_000, 0, 4));
    }

    #[test]
    fn bad_message_reply_only_triggers_for_identified_decode_failures() {
        use crate::Error;
        use nectarlink_protocol::{
            Envelope, ErrorCode,
            messages::{ErrorBody, Ping, types},
        };

        let bad_ping = Envelope::new(types::PING, &"not-a-ping-map").unwrap().with_id(42);
        let decode_err: Error = bad_ping.body::<Ping>().unwrap_err().into();

        let reply = bad_message_reply(bad_ping.id, &bad_ping.t, &decode_err)
            .expect("identified decode failure gets a BadMessage reply");
        assert_eq!((reply.t.as_str(), reply.re), (types::ERROR, Some(42)));
        assert_eq!(reply.body::<ErrorBody>().unwrap().code, ErrorCode::BadMessage);

        assert_eq!(bad_message_reply(None, types::PING, &decode_err), None);
        assert_eq!(bad_message_reply(Some(42), types::PING, &Error::Offline), None);
        assert_eq!(bad_message_reply(Some(42), types::PING, &Error::Storage("db".into())), None);
        assert_eq!(bad_message_reply(Some(42), types::PING, &Error::Protocol("unrelated".into())), None);
    }
}
