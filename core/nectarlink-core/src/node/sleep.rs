// SPDX-License-Identifier: MPL-2.0
//! Devices whose system stops the app whenever it isn't open: an iPhone
//! (`presence.sleeps`, docs/protocol/v0.md §5.1).
//!
//! On such a device: [`Node::suspend`] and [`Node::resume`] around the time the
//! app is stopped, and a pace of its own for dialing. On the other devices:
//! what "asleep" means ([`Shared::is_asleep`]), so nothing treats a device that
//! isn't open as one that went away.

use super::*;

/// The reason such a device gives for closing its sessions. It only lets the
/// other device know at once; without it the connection times out, and the
/// device counts as asleep all the same.
pub(super) const SLEEPING: &[u8] = b"sleeping";

/// How long a device that isn't connected still counts as asleep. After that
/// it shows as plainly offline.
pub(super) const ASLEEP_FOR: Duration = Duration::from_secs(12 * 60 * 60);
/// How often, at the latest, the asleep ones are looked at again: the wait is
/// by a clock that may stand still while this device sleeps.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);

/// On a device that sleeps: how long one dial may take, and how far apart they
/// start at most. Its app is open, and whoever opened it is waiting.
pub(super) const OPEN_DIAL_TIMEOUT: Duration = Duration::from_secs(4);
const OPEN_REDIAL: Duration = Duration::from_secs(5);
const OPEN_REDIAL_PAUSE: Duration = Duration::from_millis(250);

/// How long a session from before has to answer once the app is open again.
/// Only one that was never told of the pause gets here ([`Node::suspend`]).
const STILL_THERE_WITHIN: Duration = Duration::from_millis(600);
/// How long after [`Node::resume`] the new socket must have worked.
const SOCKET_WORKS_WITHIN: Duration = Duration::from_secs(2);
/// What suspending keeps of its time for closing the sessions and the database.
const CLOSING_TIME: Duration = Duration::from_millis(400);
/// How long a session's last packet gets to leave.
const LAST_PACKET: Duration = Duration::from_millis(50);
/// How often suspending looks whether everything has gone out.
const SENT_YET_EVERY: Duration = Duration::from_millis(20);

/// What this node knows of sleep, its own and other devices'.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// This device's app is being stopped or was: nothing is dialed or accepted.
    suspended: std::sync::atomic::AtomicBool,
    /// Ends a [`Node::suspend`] that still waits for something to go out.
    suspending: Mutex<CancellationToken>,
    /// One suspend or resume does its work at a time.
    turn: tokio::sync::Mutex<()>,
    /// Counts them, so a check started by one knows it's out of date.
    turns: std::sync::atomic::AtomicU64,
    /// The endpoint's UDP sockets.
    sockets: std::sync::OnceLock<Vec<netwatch::SocketHandle>>,
    /// Devices whose last session ended for a reason that says they aren't just
    /// asleep: they quit, or turned the connection off. Not kept across a restart.
    left: Mutex<std::collections::HashSet<DeviceId>>,
    /// The devices the apps were told are asleep.
    told: Mutex<std::collections::HashSet<DeviceId>>,
    /// Someone fell asleep: when that ends has to be worked out again.
    fell_asleep: Arc<Notify>,
    /// The devices the system's own search has on this network now
    /// ([`Node::lan_peer_seen`]).
    listed: Mutex<std::collections::HashSet<DeviceId>>,
    /// What the app was last told to have the system announce.
    announced: Mutex<Option<LanAnnouncement>>,
    /// Tests only: new sockets fail, as if the system gave none.
    #[cfg(feature = "test-support")]
    no_new_sockets: std::sync::atomic::AtomicBool,
    /// Tests only: this node says what 0.1.7 does, which doesn't know devices that
    /// sleep.
    #[cfg(feature = "test-support")]
    pub(crate) says_as_0_1_7: std::sync::atomic::AtomicBool,
}

impl State {
    /// Remembers the sockets `endpoint` uses, to replace them later.
    pub(super) fn keep_sockets(&self, endpoint: &Endpoint) {
        let _ = self.sockets.set(netwatch::handles_of(&endpoint.bound_sockets()));
    }

    /// The node starts as one that's suspended ([`NodeConfig::asleep`]).
    pub(super) fn start_asleep(&self) {
        self.suspended.store(true, std::sync::atomic::Ordering::Release);
    }

    pub(super) fn is_suspended(&self) -> bool {
        self.suspended.load(std::sync::atomic::Ordering::Acquire)
    }

    fn next_turn(&self) -> u64 {
        self.turns.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1
    }

    fn is_turn(&self, turn: u64) -> bool {
        self.turns.load(std::sync::atomic::Ordering::Acquire) == turn
    }

    /// `peer` isn't paired any more.
    pub(super) fn forget(&self, peer: &DeviceId) {
        lock(&self.left).remove(peer);
        lock(&self.told).remove(peer);
    }

    /// Whether the system's search has `peer` on this network.
    pub(super) fn is_listed(&self, peer: &DeviceId) -> bool {
        lock(&self.listed).contains(peer)
    }
}

/// Whether a device paired as `peer` sleeps: it says so, or it's an iPhone that
/// hasn't connected yet and so hasn't said anything.
pub(crate) fn peer_sleeps(peer: &crate::store::PeerRecord) -> bool {
    peer.caps.contains(capabilities::PRESENCE_SLEEPS) || (peer.caps.is_empty() && is_iphone(&peer.info))
}

/// An iPhone or iPad: iOS stops every app that isn't open.
pub(super) fn is_iphone(device: &DeviceInfo) -> bool {
    device.os == "ios" && matches!(device.kind, DeviceKind::Phone | DeviceKind::Tablet)
}

/// Whether a device that was last here at `last_seen` still counts as asleep at
/// `now` (Unix seconds). A clock that was set back changes nothing.
fn within_sleep(last_seen: Option<i64>, now: i64) -> bool {
    last_seen.is_some_and(|seen| now.saturating_sub(seen) < ASLEEP_FOR.as_secs() as i64)
}

/// Whether `ended` ended for a reason that says its device isn't just asleep:
/// one of the two quit, or doesn't want the connection.
fn went_for_good(ended: &Session) -> bool {
    [SHUTTING_DOWN, USB_ONLY, BLUETOOTH_ONLY, RECONNECT_OFF, AWAY_OFF, UNPAIRED]
        .iter()
        .any(|why| ended.closed_because(why))
        || closed_as_unpaired(&ended.conn)
}

/// How long to wait before the next dial on a device that sleeps, whose last one
/// took `dialed`: `wait`, but so that dials start [`OPEN_REDIAL`] apart at most.
pub(super) fn open_redial_wait(wait: Duration, dialed: Duration) -> Duration {
    wait.min(OPEN_REDIAL.saturating_sub(dialed)).max(OPEN_REDIAL_PAUSE)
}

impl Shared {
    // ---- This device sleeps ----

    /// Whether this device is one that sleeps.
    pub(crate) fn sleeps_here(&self) -> bool {
        is_iphone(&self.local.read().unwrap_or_else(|e| e.into_inner()).device)
    }

    /// The reason to give for a connection this node ends as it stops. A device
    /// that sleeps never says it quit: its app is started again without anyone
    /// noticing, and the other device would take it for one that went away.
    pub(super) fn stopping_reason(&self) -> &'static [u8] {
        if self.sleep.is_suspended() || self.sleeps_here() { SLEEPING } else { SHUTTING_DOWN }
    }

    /// Whether this node takes no sessions now: it stops, or its app is stopped.
    pub(crate) fn takes_no_sessions(&self) -> bool {
        self.cancel.is_cancelled() || self.sleep.is_suspended()
    }

    /// Gives up every dial under way and has every reconnect loop look again.
    /// With `now`, those not connected dial at once: no backoff, no cooldown and
    /// no waiting for the other device.
    fn restart_dials(&self, now: bool) {
        for supervisor in lock(&self.supervisors).values() {
            supervisor.restart(now, true);
        }
    }

    /// On a device that sleeps, before this node shuts down: closes the sessions as
    /// asleep while everything still runs. Shutting down ends them in ways that can
    /// overtake the reason or take its place, and leaves the other device to guess.
    pub(super) async fn say_asleep_before_stopping(&self) {
        if !self.sleeps_here() || self.takes_no_sessions() {
            return;
        }
        self.sleep.suspended.store(true, std::sync::atomic::Ordering::Release);
        let sessions = self.live_sessions();
        for session in &sessions {
            session.close(CLOSE_NORMAL, SLEEPING);
        }
        if !sessions.is_empty() {
            tokio::time::sleep(LAST_PACKET).await;
        }
    }

    /// Whether something is still on its way out, or about to go.
    fn is_sending(&self) -> bool {
        if lock(&self.transfers).values().any(|t| t.running && !*t.paused.borrow()) {
            return true;
        }
        let sessions = self.live_sessions();
        if sessions.iter().any(|s| s.has_unsent()) {
            return true;
        }
        let paused: std::collections::HashSet<DeviceId> =
            lock(&self.transfers).values().filter(|t| *t.paused.borrow()).map(|t| t.peer).collect();
        // What waits behind a paused transfer goes, and the paused one itself doesn't count.
        let aside = lock(&self.queue_aside).clone();
        let waiting = self.store.lanes_with_waiting_items(crate::now_unix_ms(), &aside).unwrap_or_default();
        let there = |peer: &DeviceId| sessions.iter().any(|s| s.peer == *peer);
        waiting.iter().any(|(peer, _)| there(peer))
            || lock(&self.queue_active_peers).iter().any(|(peer, lane)| {
                // One that was paused a moment ago may still hold its lane.
                there(peer) && !(*lane == crate::store::QueueLane::Files && paused.contains(peer))
            })
    }

    /// Waits until everything has gone out and the other devices have it.
    async fn sends_finish(&self) {
        while self.is_sending() {
            tokio::time::sleep(SENT_YET_EVERY).await;
        }
        // What was written last may still be in QUIC's hands, and closing drops it.
        // The answer to a ping comes after everything before it was read.
        for session in self.live_sessions() {
            if let Ok(ping) = Envelope::new(types::PING, &nectarlink_protocol::messages::Ping { ts: 0 }) {
                let _ = session.request(ping, REQUEST_TIMEOUT).await;
            }
        }
    }

    /// Looks whether the new sockets work, [`SOCKET_WORKS_WITHIN`] after `turn`
    /// made them, and tells the app when they don't.
    async fn check_new_sockets(self: Arc<Self>, turn: u64) {
        let sockets = self.sleep.sockets.get().cloned().unwrap_or_default();
        let before: Vec<u64> = sockets.iter().map(netwatch::SocketHandle::received).collect();
        let until = tokio::time::Instant::now() + SOCKET_WORKS_WITHIN;
        let works = loop {
            for socket in &sockets {
                knock(socket);
            }
            tokio::time::sleep(SOCKET_WORKS_WITHIN / 10).await;
            if self.cancel.is_cancelled() || !self.sleep.is_turn(turn) {
                return;
            }
            if sockets.iter().zip(&before).all(|(socket, before)| socket.received() > *before) {
                break true;
            }
            if tokio::time::Instant::now() >= until {
                break false;
            }
        };
        let no_network = !self.local_network.load(std::sync::atomic::Ordering::Relaxed) && !self.away_mode();
        if works || no_network || !self.live_sessions().is_empty() {
            return;
        }
        tracing::warn!("the new sockets take nothing; the app has to start the node again");
        self.emit(NodeEvent::NetworkStuck);
    }

    /// Closes `session`, one from before this device's app was stopped, unless the
    /// other device still answers on it, and dials again.
    async fn keep_if_still_there(self: Arc<Self>, session: Arc<Session>) {
        let Ok(ping) = Envelope::new(types::PING, &nectarlink_protocol::messages::Ping { ts: 0 }) else {
            return;
        };
        let asked = std::time::Instant::now();
        if session.request(ping, STILL_THERE_WITHIN).await.is_ok() || session.rx_since(asked) {
            return;
        }
        tracing::info!(peer = %session.peer.short(), "this session is over; connecting again");
        session.close(CLOSE_NORMAL, SLEEPING);
        if let Some(supervisor) = lock(&self.supervisors).get(&session.peer) {
            supervisor.restart(true, false);
        }
    }

    // ---- The other device sleeps ----

    /// Whether `peer`, a paired device, is one that sleeps, connected or not.
    pub(crate) fn sleeps(&self, peer: &DeviceId) -> bool {
        self.store.peer(peer).ok().flatten().is_some_and(|p| peer_sleeps(&p))
    }

    /// Whether `peer` is asleep: it sleeps, isn't connected, was here within
    /// [`ASLEEP_FOR`], and didn't leave for a reason of its own.
    pub(crate) fn is_asleep(&self, peer: &DeviceId) -> bool {
        self.session(peer).is_none() && self.is_asleep_unconnected(peer)
    }

    /// [`Self::is_asleep`] for a device known to have no session, which can also be
    /// asked with the sessions locked.
    fn is_asleep_unconnected(&self, peer: &DeviceId) -> bool {
        let Some(record) = self.store.peer(peer).ok().flatten() else { return false };
        if !peer_sleeps(&record) || lock(&self.sleep.left).contains(peer) || !self.reconnects(peer) {
            return false;
        }
        within_sleep(self.last_here(&record), crate::now_unix())
    }

    /// When a device that isn't connected was last here, as far as this node saw it or
    /// kept it.
    fn last_here(&self, record: &crate::store::PeerRecord) -> Option<i64> {
        match lock(&self.links).get(&record.id) {
            Some(LinkState::Offline { last_seen: Some(at) }) => Some(*at),
            _ => record.last_seen,
        }
    }

    /// `ended`, the session with its device, is over at `now`: keeps whether that
    /// device is asleep, and tells the apps. Called with the sessions locked, right
    /// before they hear it's offline.
    pub(super) fn slept_or_left(&self, ended: &Session, now: i64) {
        let peer = ended.peer;
        if !self.sleeps(&peer) {
            return;
        }
        if went_for_good(ended) {
            lock(&self.sleep.left).insert(peer);
        }
        // For the 12 hours, which go on after a restart.
        if let Err(e) = self.store.record_left(&peer, now) {
            tracing::warn!(peer = %peer.short(), error = %e, "can't keep when a device fell asleep");
        }
        self.tell_asleep(peer, self.is_asleep_unconnected(&peer));
    }

    /// `peer` is connected, or about to be.
    pub(super) fn woke(&self, peer: &DeviceId) {
        lock(&self.sleep.left).remove(peer);
        self.tell_asleep(*peer, false);
    }

    /// Tells the apps when whether `peer` is asleep changed.
    fn tell_asleep(&self, peer: DeviceId, asleep: bool) {
        let changed = {
            let mut told = lock(&self.sleep.told);
            if asleep { told.insert(peer) } else { told.remove(&peer) }
        };
        if changed {
            self.emit(NodeEvent::AsleepChanged { device: peer, asleep });
            if asleep {
                self.sleep.fell_asleep.notify_one();
            }
        }
    }

    /// Works out again whether `peer` is asleep, after a switch for it changed.
    pub(super) fn refresh_asleep(&self, peer: &DeviceId) {
        self.tell_asleep(*peer, self.is_asleep(peer));
    }

    /// How long until the first of the devices that are asleep has been for
    /// [`ASLEEP_FOR`]; `None` with none asleep.
    fn next_long_sleep(&self) -> Option<Duration> {
        let now = crate::now_unix();
        let asleep: Vec<DeviceId> = lock(&self.sleep.told).iter().copied().collect();
        asleep
            .iter()
            .map(|peer| {
                let record = self.store.peer(peer).ok().flatten();
                let seen = record.and_then(|record| self.last_here(&record)).unwrap_or(now);
                let left = seen.saturating_add(ASLEEP_FOR.as_secs() as i64).saturating_sub(now);
                Duration::from_secs(u64::try_from(left).unwrap_or(0).max(1))
            })
            .min()
    }

    // ---- Too old for a device that sleeps ----

    /// On a device that sleeps: whether the paired device `peer` doesn't know such
    /// devices, by what it said when it last connected. Its rules for a phone that
    /// disconnects would run each time this app closes.
    pub(crate) fn is_too_old(&self, peer: &crate::store::PeerRecord) -> bool {
        self.sleeps_here() && !peer.caps.is_empty() && !peer.caps.contains(capabilities::PRESENCE_KNOWS_SLEEP)
    }

    /// Whether this device goes on with a session after `peer`'s `hello`. A device
    /// that sleeps doesn't with one that doesn't know such devices any more (it went
    /// back to an old version): it stops reconnecting to it, until the user tries
    /// again.
    pub(super) fn takes_hello(
        &self,
        peer: &DeviceId,
        conn: &Connection,
        hello: &nectarlink_protocol::messages::Hello,
    ) -> Result<()> {
        if !self.sleeps_here() {
            return Ok(());
        }
        let caps = features::sanitize_capabilities(hello.caps.clone());
        if caps.contains(capabilities::PRESENCE_KNOWS_SLEEP) {
            return Ok(());
        }
        tracing::info!(peer = %peer.short(), app = ?hello.app, "it doesn't know devices that sleep; not reconnecting to it");
        conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
        self.store.update_capabilities(peer, Some(&caps), None)?;
        self.store.set_toggle(peer, RECONNECT_TOGGLE, false)?;
        self.forget_reconnect_on(peer);
        self.refresh_capabilities(peer);
        self.emit(NodeEvent::ReconnectChanged { device: *peer, on: false });
        // Also when it was too old before: someone tried again and waits for a word.
        self.emit(NodeEvent::TooOldChanged { device: *peer, too_old: true });
        Err(Error::VersionTooOld { side: crate::Side::Remote })
    }

    // ---- The system's own search ----

    /// The addresses `peer` was last seen at, for dialing it: with this node's own
    /// search off nothing else hands them to a dial.
    pub(crate) fn use_sighting(&self, peer: &DeviceId) {
        if lock(&self.lan_discovery).is_some() {
            return;
        }
        let addrs = lock(&self.lan_seen).get(peer).map(|(_, addrs)| addrs.clone());
        if let Some(addrs) = addrs {
            self.remember_addrs(peer, &addrs);
        }
    }
}

/// Sends the socket behind `handle` a packet from this device, which QUIC drops.
/// Nothing leaves the device. Whether it arrives tells whether the socket works and
/// whether anybody reads it.
fn knock(handle: &netwatch::SocketHandle) {
    let Some(at) = handle.local_addr() else { return };
    let local: std::net::IpAddr = match at.ip() {
        ip if !ip.is_unspecified() => ip,
        std::net::IpAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
        std::net::IpAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
    };
    let sent = std::net::UdpSocket::bind((local, 0)).and_then(|from| from.send_to(&[0], (local, at.port())));
    if let Err(e) = sent {
        tracing::debug!(error = %e, "can't reach this device's own socket");
    }
}

/// Tells the apps of each device that was asleep for [`ASLEEP_FOR`]: it's offline
/// like any other then. Waits for the first one to fall asleep; there's no tick.
pub(super) fn watch_long_sleeps(shared: &Arc<Shared>) {
    // Those asleep as this node starts, after what the app reads for itself.
    if let Ok(peers) = shared.store.list_peers() {
        let asleep = peers.iter().map(|p| p.id).filter(|id| shared.is_asleep(id));
        lock(&shared.sleep.told).extend(asleep);
    }
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.child_token();
    tokio::spawn(async move {
        loop {
            let Some(shared) = weak.upgrade() else { return };
            let next = shared.next_long_sleep();
            let fell_asleep = shared.sleep.fell_asleep.clone();
            drop(shared);
            let over = async {
                match next {
                    Some(next) => tokio::time::sleep(next.min(LOOK_AGAIN)).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = fell_asleep.notified() => continue,
                _ = over => {}
            }
            let Some(shared) = weak.upgrade() else { return };
            let told: Vec<DeviceId> = lock(&shared.sleep.told).iter().copied().collect();
            for peer in told {
                shared.refresh_asleep(&peer);
            }
        }
    });
}

/// Which of the addresses the system's search gives this device can dial. One with a
/// scope (`fe80::1%en0`) isn't: QUIC's paths are told apart without it.
fn usable_addrs(addresses: &[String], port: u16) -> Vec<SocketAddr> {
    if port == 0 {
        return Vec::new();
    }
    addresses
        .iter()
        .filter_map(|a| a.trim().parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_canonical())
        .filter(|ip| {
            let link_local = matches!(ip, std::net::IpAddr::V6(v6) if v6.is_unicast_link_local());
            !link_local && !ip.is_unspecified() && !ip.is_multicast()
        })
        .map(|ip| SocketAddr::new(ip, port))
        .collect()
}

/// The DNS-SD service NectarLink devices are found under.
const DNS_SD_SERVICE: &str = "_nectarlink._udp";

/// An entry for the system's DNS-SD service ([`Node::system_announcement`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanAnnouncement {
    /// The service type, `_nectarlink._udp`.
    pub service: String,
    /// The entry's name: this device's public key in lowercase base32.
    pub instance: String,
    pub port: u16,
    /// The TXT record's `key=value` strings.
    pub txt: Vec<String>,
}

/// The name `key` is announced under ([`instance_device`]).
fn instance_name(key: &iroh::PublicKey) -> String {
    data_encoding::BASE32_NOPAD.encode(key.as_bytes()).to_ascii_lowercase()
}

/// The device a DNS-SD instance name of `_nectarlink._udp` stands for: its public
/// key in the lowercase base32 our mDNS announces it in (not the z-base-32 of a
/// device ID, whose alphabet has the same letters).
fn instance_device(instance: &str) -> Option<DeviceId> {
    instance.trim().parse::<iroh::PublicKey>().ok().map(|key| crate::device_id(&key))
}

/// A name from the network, as a nearby list can show it.
fn clean_name(name: &str) -> Option<String> {
    use nectarlink_protocol::messages::{MAX_DEVICE_NAME_CHARS, is_direction_mark};
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_direction_mark(*c))
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    Some(clean.trim().to_owned()).filter(|n| !n.is_empty())
}

impl Node {
    /// This device's system is about to stop its app (an iPhone's app left the
    /// screen). Stops dialing and searching, lets what is on its way go out, closes
    /// every session with the reason `sleeping`, and brings the database file up to
    /// date. Returns within `deadline`, the time the system gives.
    ///
    /// Nothing is dialed or accepted from here until [`Node::resume`], which also
    /// ends this at once, with the sessions kept, if it still waits. Harmless twice.
    pub async fn suspend(&self, deadline: Duration) {
        let shared = &self.shared;
        let until = tokio::time::Instant::now() + deadline;
        let resumed = {
            let mut suspending = lock(&shared.sleep.suspending);
            if suspending.is_cancelled() {
                *suspending = CancellationToken::new();
            }
            suspending.clone()
        };
        let Ok(_turn) = tokio::time::timeout_at(until, shared.sleep.turn.lock()).await else { return };
        if resumed.is_cancelled() || shared.takes_no_sessions() {
            return;
        }
        let turn = shared.sleep.next_turn();
        shared.sleep.suspended.store(true, std::sync::atomic::Ordering::Release);
        // Before the dials are given up, which ends their connections without that reason:
        // the other device may count one of them as a session already.
        let handshakes = shared.close_all_handshakes();
        shared.restart_dials(false);

        let closing = until.checked_sub(CLOSING_TIME.min(deadline / 2)).unwrap_or(until);
        tokio::select! {
            _ = resumed.cancelled() => return,
            sent = tokio::time::timeout_at(closing, shared.sends_finish()) => {
                if sent.is_err() {
                    tracing::info!("not everything went out before the app is stopped; it goes on later");
                }
            }
        }
        // Closing them and a resume can't cross: each session is either kept or closed
        // before `resume` looks.
        let sessions = {
            let _suspending = lock(&shared.sleep.suspending);
            if resumed.is_cancelled() {
                return;
            }
            let sessions = shared.live_sessions();
            for session in &sessions {
                session.close(CLOSE_NORMAL, SLEEPING);
            }
            sessions.len()
        };
        stop_lan_discovery(shared);
        shared.system_announcement_changed();
        shared.localsend.stop(shared);
        if sessions + handshakes > 0 {
            tokio::time::sleep_until(until.min(tokio::time::Instant::now() + LAST_PACKET)).await;
        }
        let for_store = shared.clone();
        let checkpoint = tokio::task::spawn_blocking(move || for_store.store.checkpoint());
        match tokio::time::timeout_at(until, checkpoint).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => tracing::warn!(error = %e, "can't bring the database file up to date"),
            Ok(Err(_)) | Err(_) => tracing::debug!("the database file wasn't brought up to date in time"),
        }
        tracing::info!(sessions, turn, "suspended");
    }

    /// The app is open again. Makes new UDP sockets, always: the system took the old
    /// ones away without a word. Dials every paired device at once, however recently
    /// it did, and goes on every few seconds while the app is open. Returns once the
    /// sockets are there and the dials have started.
    ///
    /// Without a [`Node::suspend`] before it (there was no time), sessions the other
    /// device still answers on are kept and the others replaced. If the new sockets
    /// don't work, [`NodeEvent::NetworkStuck`] says so in two seconds: only starting
    /// the node again helps then. Harmless twice.
    pub async fn resume(&self) {
        let shared = &self.shared;
        lock(&shared.sleep.suspending).cancel();
        let _turn = shared.sleep.turn.lock().await;
        if shared.cancel.is_cancelled() {
            return;
        }
        let turn = shared.sleep.next_turn();
        shared.leave_visits().await;
        shared.replace_sockets().await;
        // From here on dials and sessions work.
        let was_suspended = shared.sleep.suspended.swap(false, std::sync::atomic::Ordering::AcqRel);
        shared.forget_own_networks();
        lock(&shared.mdns_retried).clear();
        // The addresses may be others now; the endpoint finds that out by itself.
        shared.endpoint.network_change().await;
        if !shared.usb_only() {
            if shared.lan_wanted.load(std::sync::atomic::Ordering::Relaxed)
                && lock(&shared.lan_discovery).is_none()
                && let Err(e) = start_lan_discovery(shared)
            {
                tracing::warn!(error = %e, "LAN discovery isn't available yet; trying again");
                retry_lan_discovery(shared);
            }
            if was_suspended && shared.localsend.enabled() {
                shared.localsend.start(shared);
            }
        }
        for session in shared.live_sessions() {
            shared.runtime.spawn(shared.clone().keep_if_still_there(session));
        }
        shared.restart_dials(true);
        shared.queue_notify.notify_waiters();
        shared.system_announcement_changed();
        shared.runtime.spawn(shared.clone().check_new_sockets(turn));
        tracing::info!(was_suspended, turn, "resumed");
    }

    /// Whether [`Node::suspend`] stopped this node and [`Node::resume`] hasn't yet
    /// started it again.
    pub fn is_suspended(&self) -> bool {
        self.shared.sleep.is_suspended()
    }

    /// Whether a paired device is asleep: its system stopped the app (an iPhone's
    /// isn't open), so it isn't connected, and connects by itself when it's opened.
    /// What happens when a device disconnects mustn't happen for it.
    pub fn is_asleep(&self, peer: &DeviceId) -> bool {
        self.shared.is_asleep(peer)
    }

    /// The system's own search for devices (Bonjour on an iPhone, for
    /// `_nectarlink._udp`) found one, or it changed: the name of its entry
    /// (`instance`), where it is, and the name it shows while it can be paired with
    /// (its record's `user-data`). For apps that may not search the network
    /// themselves; this node's own search has to be off
    /// ([`NodeConfig::lan_discovery`]). An entry that isn't a device's is ignored, and
    /// so are addresses this device can't dial.
    pub fn lan_peer_seen(&self, instance: &str, addresses: &[String], port: u16, name: Option<&str>) {
        let shared = &self.shared;
        let Some(id) = instance_device(instance).filter(|id| *id != shared.id) else {
            tracing::debug!("the system's search found an entry that isn't a device");
            return;
        };
        let addrs = usable_addrs(addresses, port);
        if addrs.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        remember_sighting(&mut lock(&shared.lan_seen), id, (now, addrs.clone()), |(at, _)| *at);
        remember_sighting(&mut lock(&shared.lan_heard), id, now, |at| *at);
        {
            let mut listed = lock(&shared.sleep.listed);
            if listed.len() < MAX_LAN_SIGHTINGS {
                listed.insert(id);
            }
        }
        if !shared.store.is_paired(&id).unwrap_or(false) {
            shared.lan_device_seen(id, name.and_then(clean_name));
            return;
        }
        let known = shared.known_addrs(&id);
        shared.remember_addrs(&id, &addrs);
        if shared.session(&id).is_none()
            && let Some(supervisor) = lock(&shared.supervisors).get(&id)
        {
            // A dial under way only tries the addresses it began with.
            let moved = addrs.iter().any(|a| !known.contains(a));
            supervisor.restart(true, moved);
        }
    }

    /// The system's search lost the entry `instance` it had found
    /// ([`Node::lan_peer_seen`]).
    pub fn lan_peer_lost(&self, instance: &str) {
        let shared = &self.shared;
        let Some(id) = instance_device(instance) else { return };
        lock(&shared.sleep.listed).remove(&id);
        // It leaves the nearby list as one that stopped saying its name.
        shared.lan_device_seen(id, None);
    }

    /// What the system's DNS-SD service should announce for this device now (Bonjour on
    /// an iPhone), or `None` for nothing. For apps that may not send to the whole
    /// network themselves; `None` always while this node announces itself
    /// ([`NodeConfig::lan_discovery`]). There is something only while this
    /// device takes a pairing ([`Node::pairing_start_qr`]), so a PC never lists one that
    /// would refuse: at other times it connects to its PCs by itself, and a busy network
    /// needs no more answers.
    /// [`NodeEvent::LanAnnouncementChanged`] says when to look again.
    pub fn system_announcement(&self) -> Option<LanAnnouncement> {
        self.shared.system_announcement()
    }

    /// Tests only (`test-support`): from now on this node says what 0.1.7 does, in
    /// pairing and in its greeting, or what it is again: an app that went back to an
    /// old version, or was updated.
    #[cfg(feature = "test-support")]
    pub fn say_as_0_1_7(&self, on: bool) {
        self.shared.sleep.says_as_0_1_7.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Tests only (`test-support`): takes this node's sockets away as iOS does to an
    /// app it suspends, without a word. With `for_good`, no new ones can be made
    /// either.
    #[cfg(feature = "test-support")]
    pub fn lose_sockets(&self, for_good: bool) {
        let sleep = &self.shared.sleep;
        sleep.no_new_sockets.store(for_good, std::sync::atomic::Ordering::Relaxed);
        for socket in sleep.sockets.get().into_iter().flatten() {
            socket.take_away();
        }
    }
}

impl Shared {
    /// New sockets for a visit ([`Node::visit`]) of a node that's suspended, which it
    /// stays. False for one that isn't.
    pub(super) async fn wake_for_a_visit(self: &Arc<Self>) -> bool {
        let _turn = self.sleep.turn.lock().await;
        if self.cancel.is_cancelled() || !self.sleep.is_suspended() {
            return false;
        }
        self.replace_sockets().await;
        self.forget_own_networks();
        self.endpoint.network_change().await;
        true
    }

    /// Whether the system announces this device and not this node.
    fn system_announces(&self) -> bool {
        self.sleeps_here() && !self.lan_wanted.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn system_announcement(&self) -> Option<LanAnnouncement> {
        let stopped = self.takes_no_sessions() || self.usb_only();
        if stopped || !self.system_announces() || !self.pairing.is_hosting() {
            return None;
        }
        let name = self.announced_name()?;
        // The IPv4 socket's port: it's the one a PC tries first, and both are the same
        // unless something else has it.
        let sockets = self.endpoint.bound_sockets();
        let port = sockets.iter().find(|a| a.is_ipv4()).or(sockets.first())?.port();
        Some(LanAnnouncement {
            service: DNS_SD_SERVICE.into(),
            instance: instance_name(&self.endpoint.id()),
            port,
            txt: vec![format!("user-data={name}")],
        })
    }

    /// Tells the app when what the system should announce isn't what it was. Call after
    /// anything [`Self::system_announcement`] reads changes.
    pub(super) fn system_announcement_changed(&self) {
        if !self.system_announces() {
            return;
        }
        let now = self.system_announcement();
        let mut last = lock(&self.sleep.announced);
        if *last != now {
            last.clone_from(&now);
            drop(last);
            self.emit(NodeEvent::LanAnnouncementChanged);
        }
    }

    /// New UDP sockets in place of the endpoint's.
    async fn replace_sockets(self: &Arc<Self>) {
        #[cfg(feature = "test-support")]
        if self.sleep.no_new_sockets.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let sockets = self.sleep.sockets.get().cloned().unwrap_or_default();
        let made = tokio::task::spawn_blocking(move || {
            sockets.iter().filter_map(|socket| socket.replace().err()).collect::<Vec<_>>()
        })
        .await;
        for error in made.unwrap_or_default() {
            tracing::warn!(%error, "can't make a new socket");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asleep_lasts_twelve_hours_and_survives_a_clock_set_back() {
        let seen = 1_800_000_000;
        let hours = |h: i64| seen + h * 3600;
        assert!(within_sleep(Some(seen), seen));
        assert!(within_sleep(Some(seen), hours(12) - 1));
        assert!(!within_sleep(Some(seen), hours(12)));
        assert!(within_sleep(Some(seen), hours(-30)));
        assert!(!within_sleep(None, seen), "never here");
    }

    #[test]
    fn an_open_app_dials_every_five_seconds_at_most_and_never_spins() {
        let s = Duration::from_secs;
        // Nothing answered: the dial ran out, the next one starts five seconds after it.
        assert_eq!(open_redial_wait(s(120), OPEN_DIAL_TIMEOUT), s(1));
        // Refused at once: the usual backoff, up to five seconds.
        assert_eq!(open_redial_wait(s(1), Duration::ZERO), s(1));
        assert_eq!(open_redial_wait(s(8), Duration::ZERO), s(5));
        assert_eq!(open_redial_wait(s(8), s(30)), OPEN_REDIAL_PAUSE);
        assert!(OPEN_DIAL_TIMEOUT < OPEN_REDIAL);
    }

    #[test]
    fn the_systems_search_gives_only_what_can_be_dialed() {
        let given =
            ["192.168.1.20", "fe80::1%en0", "fe80::1", "fd00::5", "0.0.0.0", "224.0.0.251", "nonsense"]
                .map(String::from);
        let usable = |port| usable_addrs(&given, port).iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(usable(4000), ["192.168.1.20:4000", "[fd00::5]:4000"]);
        assert!(usable(0).is_empty());
        assert_eq!(
            usable_addrs(&["::ffff:10.0.0.7".into()], 1),
            ["10.0.0.7:1".parse::<SocketAddr>().unwrap()]
        );
    }

    #[test]
    fn an_entrys_name_is_the_key_in_base32_and_nothing_else() {
        let key = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let name = instance_name(&key);
        assert_eq!(name.len(), 52, "a DNS label holds up to 63");
        assert_eq!(instance_device(&name), Some(crate::device_id(&key)));
        for other in ["", "Studio PC", "abc", &name[1..]] {
            assert_eq!(instance_device(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_name_from_the_network_is_cleaned() {
        assert_eq!(clean_name(" Studio\u{202E} PC\n").as_deref(), Some("Studio PC"));
        assert_eq!(clean_name("\u{7}"), None);
        assert_eq!(clean_name(&"é".repeat(500)).map(|n| n.chars().count()), Some(64));
    }
}
