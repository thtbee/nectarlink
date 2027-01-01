// SPDX-License-Identifier: MPL-2.0
//! The pairing ceremony (protocol §9) over the `nectarlink-pair/0` ALPN.
//!
//! Two flows:
//! - **QR**: the host (PC) shows a pairing link with a one-time secret; the
//!   joiner (phone) proves knowledge of it.
//! - **Nearby**: numeric comparison. Both screens show a 6-digit code derived
//!   from both identities and committed nonces; both users confirm.
//!
//! Both flows end the same way, so a pairing is never stored on only one
//! side in normal operation: the host sends the last protocol message, the
//! initiator acknowledges it with `pair.done`, the host stores the pairing
//! and says `pair.stored`, and the initiator stores it when it reads that and
//! closes with [`CLOSE_PAIRED`]. A close is sent once and can get lost, a
//! message is sent until it arrives: before 0.1.9 the host's own close with
//! [`CLOSE_PAIRED`] was its last word, and still is for an initiator that
//! doesn't say it reads `pair.stored`. Failures close with [`CLOSE_FAILED`]
//! and nobody stores.
//!
//! Each side's install ID for the other (protocol §9.6) goes only in what it
//! sends once the pairing is confirmed: the host in `pair.accept` (QR, once
//! the proof holds) or its last `pair.confirm` (nearby), the initiator in
//! `pair.done`. Earlier messages carry none. A peer on 0.1.6 or older still
//! sends its one value in every message's device description. Every peer of
//! that device has seen it, so it doesn't say who a device is and isn't kept.

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use iroh::{
    EndpointAddr,
    endpoint::{ConnectOptions, Connection, ConnectionError, RecvStream, SendStream, VarInt},
};
use nectarlink_protocol::{
    ALPN_PAIR, DeviceId, Envelope, ErrorCode,
    messages::*,
    pairing::{self as proto, NONCE_LEN, PairingUri, SECRET_LEN},
    read_frame, write_frame,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::{
    Error, Result,
    events::{NodeEvent, PairingEvent, PairingFailure, PairingUnreached},
    node::Shared,
    store::Place,
    usb_net::LocalNet,
};

/// How long the host stays in pairing mode.
pub(crate) const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);
/// How long to wait for the users to compare the 6-digit codes.
const SAS_DECISION_TIMEOUT: Duration = Duration::from_secs(120);
/// How long each pairing message may take to arrive.
const STEP_TIMEOUT: Duration = Duration::from_secs(20);
/// Code comparisons that may fail per peer before only the QR code pairs.
const MAX_FAILED_ATTEMPTS: u32 = 5;
/// Code comparisons that may fail across all peers before only the QR code pairs.
const MAX_TOTAL_FAILED_ATTEMPTS: u32 = 2 * MAX_FAILED_ATTEMPTS;
/// Nearby requests that may stop before their code is shown here. The other
/// side knows the code by then, so after this many only the QR code pairs.
const MAX_DROPPED_NEARBY: u32 = 3;
/// How long the one dial over a USB cable may take.
const USB_DIAL_TIMEOUT: Duration = Duration::from_secs(15);
/// How long one dial over the network may take. A handshake sends less and less
/// often, so a new one gets through sooner once the way is clear: the user
/// allowed NectarLink in the PC's firewall, or the phone's Wi-Fi woke up.
const DIAL_TRY: Duration = Duration::from_secs(8);
/// How long to go on starting new ones, each looking the device up again.
const DIAL_FOR: Duration = Duration::from_secs(18);
const DIAL_PAUSE: Duration = Duration::from_secs(1);
/// How lately a device must have been heard on the network to count as on it.
const HEARD_LATELY: Duration = Duration::from_secs(60);
/// How long a connection that came up through a tunnel adb didn't open may take to get a
/// path over the network too, which shows the other end isn't on this device.
const NETWORK_PATH_WAIT: Duration = Duration::from_secs(2);
/// How long the initiator waits for the host to store the pairing and say so, and the
/// host for the initiator to have read that.
const FINISH_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a host that failed waits for the initiator to read its error.
const LINGER_TIMEOUT: Duration = Duration::from_secs(2);
/// How long pairing over a USB cable needs pairing mode again after a ceremony
/// over one was declined or failed, so a cable can't bring up prompt after prompt.
const USB_PAIRING_PAUSE: Duration = Duration::from_secs(3 * 60);

/// Close code: the host stored the pairing, or the initiator read that it did.
const CLOSE_PAIRED: u32 = 0;
/// Close code: the ceremony failed; nothing was stored.
const CLOSE_FAILED: u32 = 1;

/// Host-side pairing mode, active while a QR code is shown.
struct HostMode {
    secret: [u8; SECRET_LEN],
    expires_at: Instant,
    failures_by_peer: std::collections::HashMap<DeviceId, u32>,
    total_failures: u32,
    /// Nearby requests dropped before their code was shown (see [`MAX_DROPPED_NEARBY`]).
    dropped_nearby: u32,
    /// Too many comparisons failed: no more nearby requests while this code is shown. The QR
    /// code goes on working, its secret has nothing to do with those.
    nearby_over: bool,
    /// Which showing of a QR code this is: a ceremony that proved itself
    /// against one may only finish while that one is still shown.
    generation: u64,
    /// The device that proved it has the code and is finishing, if any: one
    /// code pairs one device.
    claimed_by: Option<DeviceId>,
}

/// Pairing state shared by both flows. Only one ceremony runs at a time.
#[derive(Default)]
pub(crate) struct PairingState {
    host: Mutex<Option<HostMode>>,
    /// Waiting for the local user to confirm or reject this device's 6-digit code.
    sas_decision: Mutex<Option<(DeviceId, String, oneshot::Sender<bool>)>>,
    /// True while a nearby ceremony is in flight, so a second one cannot
    /// overwrite `sas_decision`.
    nearby_active: std::sync::atomic::AtomicBool,
    /// Cancelled (and replaced) when the user cancels pairing: every ceremony
    /// running then stops, whatever step it waits on.
    ceremonies: Mutex<Arc<CancellationToken>>,
    generations: std::sync::atomic::AtomicU64,
    /// Until when pairing over a USB cable needs pairing mode, after one failed.
    usb_paused_until: Mutex<Option<Instant>>,
    /// See [`crate::NodeConfig::pair_other_devices_only`].
    other_devices_only: bool,
    /// What the last try that reached nobody points at.
    unreached: Mutex<Option<PairingUnreached>>,
}

/// A ceremony that went without pairing mode because it came over a USB cable.
/// Dropped before it's [`UsbCeremony::done`] (it failed, was declined or
/// cancelled), it pauses pairing over USB for [`USB_PAIRING_PAUSE`].
struct UsbCeremony<'a>(Option<&'a PairingState>);

impl UsbCeremony<'_> {
    fn done(mut self) {
        self.0 = None;
    }
}

impl Drop for UsbCeremony<'_> {
    fn drop(&mut self) {
        if let Some(state) = self.0 {
            state.pause_usb(Instant::now());
        }
    }
}

/// A QR code's claim by the device finishing with it; let go when dropped,
/// so a ceremony that fails before it's stored leaves the code usable.
struct QrClaim<'a> {
    state: &'a PairingState,
    generation: u64,
    peer: DeviceId,
}

impl Drop for QrClaim<'_> {
    fn drop(&mut self) {
        if let Some(mode) = lock(&self.state.host).as_mut()
            && mode.generation == self.generation
            && mode.claimed_by == Some(self.peer)
        {
            mode.claimed_by = None;
        }
    }
}

pub(crate) struct NearbyGuard<'a>(&'a PairingState);

impl Drop for NearbyGuard<'_> {
    fn drop(&mut self) {
        self.0.clear_decision();
        self.0.nearby_active.store(false, std::sync::atomic::Ordering::Release);
    }
}

impl std::fmt::Debug for PairingState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingState").finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl PairingState {
    pub(crate) fn new(other_devices_only: bool) -> Self {
        PairingState { other_devices_only, ..Default::default() }
    }

    pub(crate) fn unreached(&self) -> Option<PairingUnreached> {
        *lock(&self.unreached)
    }

    /// The QR code shown now, if one is: its secret and generation.
    fn host_secret(&self) -> Option<([u8; SECRET_LEN], u64)> {
        let mut host = lock(&self.host);
        match host.as_ref() {
            Some(mode) if mode.expires_at > Instant::now() => Some((mode.secret, mode.generation)),
            Some(_) => {
                *host = None;
                None
            }
            None => None,
        }
    }

    pub(crate) fn is_hosting(&self) -> bool {
        self.host_secret().is_some()
    }

    fn host_generation(&self) -> Option<u64> {
        self.host_secret().map(|(_, generation)| generation)
    }

    fn end_host(&self) {
        *lock(&self.host) = None;
    }

    /// Ends pairing mode if it's still the showing `generation` started; a
    /// newer one is left alone.
    fn end_host_if(&self, generation: Option<u64>) {
        let mut host = lock(&self.host);
        if generation.is_some() && host.as_ref().map(|m| m.generation) == generation {
            *host = None;
        }
    }

    fn next_generation(&self) -> u64 {
        self.generations.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    }

    /// The token every ceremony starting now stops on.
    fn ceremony(&self) -> Arc<CancellationToken> {
        lock(&self.ceremonies).clone()
    }

    /// Includes joining by QR and pairing over USB without a pairing screen.
    pub(crate) fn ceremony_active(&self) -> bool {
        Arc::strong_count(&lock(&self.ceremonies)) > 1
    }

    /// Stops every ceremony running now; later ones start afresh.
    fn cancel_ceremonies(&self) {
        std::mem::take(&mut *lock(&self.ceremonies)).cancel();
    }

    /// Claims the QR code of `generation` for `peer`, unless it's gone or
    /// another device is already finishing with it.
    fn claim_qr(&self, generation: u64, peer: DeviceId) -> Option<QrClaim<'_>> {
        let mut host = lock(&self.host);
        let mode = host.as_mut().filter(|m| m.generation == generation && m.expires_at > Instant::now())?;
        if mode.claimed_by.is_some_and(|by| by != peer) {
            return None;
        }
        mode.claimed_by = Some(peer);
        Some(QrClaim { state: self, generation, peer })
    }

    /// Whether the QR code of `generation` is still shown (not cancelled,
    /// replaced or expired).
    fn host_is(&self, generation: u64) -> bool {
        self.host_generation() == Some(generation)
    }

    /// Records a failed attempt for `peer`; after too many, only the QR code pairs.
    fn record_failure(&self, peer: DeviceId) {
        if let Some(mode) = lock(&self.host).as_mut() {
            mode.total_failures = mode.total_failures.saturating_add(1);
            let count = mode.failures_by_peer.entry(peer).or_insert(0);
            *count += 1;
            if *count >= MAX_FAILED_ATTEMPTS || mode.total_failures >= MAX_TOTAL_FAILED_ATTEMPTS {
                mode.nearby_over = true;
            }
        }
    }

    /// Notes a nearby request that stopped after this device's nonce went out
    /// and before the code was shown here.
    fn note_dropped_nearby(&self) {
        if let Some(mode) = lock(&self.host).as_mut() {
            mode.dropped_nearby = mode.dropped_nearby.saturating_add(1);
        }
    }

    /// Whether a nearby request may start while the QR code is shown.
    fn takes_nearby(&self) -> bool {
        self.is_hosting()
            && lock(&self.host)
                .as_ref()
                .is_some_and(|mode| !mode.nearby_over && mode.dropped_nearby < MAX_DROPPED_NEARBY)
    }

    /// Whether pairing over a USB cable needs pairing mode for now (see [`USB_PAIRING_PAUSE`]).
    fn usb_paused(&self, now: Instant) -> bool {
        lock(&self.usb_paused_until).is_some_and(|until| now < until)
    }

    fn pause_usb(&self, now: Instant) {
        tracing::info!("a pairing over USB failed; pairing over USB needs pairing mode for a while");
        *lock(&self.usb_paused_until) = Some(now + USB_PAIRING_PAUSE);
    }

    fn cancel_nearby(&self) {
        if let Some((_, _, tx)) = lock(&self.sas_decision).take() {
            let _ = tx.send(false);
        }
    }

    fn begin_nearby(&self) -> Option<NearbyGuard<'_>> {
        self.nearby_active
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .ok()
            .map(|_| NearbyGuard(self))
    }

    /// Delivers the local user's decision about `peer`'s 6-digit `code`. An
    /// answer to any other comparison than the one open now changes nothing.
    pub(crate) fn answer(&self, peer: &DeviceId, code: &str, matches: bool) -> Result<()> {
        let open = lock(&self.sas_decision).take_if(|(p, c, _)| p == peer && c == code);
        let Some((_, _, tx)) = open else { return Err(Error::NotPairing) };
        let _ = tx.send(matches);
        Ok(())
    }

    /// Drops the comparison of `code` with `peer` unanswered: the other device
    /// is told it was cancelled.
    pub(crate) fn ignore(&self, peer: &DeviceId, code: &str) {
        drop(lock(&self.sas_decision).take_if(|(p, c, _)| p == peer && c == code));
    }

    /// Answers whichever comparison is open.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn decide(&self, matches: bool) -> Result<()> {
        match lock(&self.sas_decision).take() {
            Some((_, _, tx)) => {
                let _ = tx.send(matches);
                Ok(())
            }
            None => Err(Error::NotPairing),
        }
    }

    fn await_decision(&self, peer: DeviceId, code: &str) -> Result<oneshot::Receiver<bool>> {
        let mut slot = lock(&self.sas_decision);
        if slot.is_some() {
            return Err(Error::Denied);
        }
        let (tx, rx) = oneshot::channel();
        *slot = Some((peer, code.to_owned(), tx));
        Ok(rx)
    }

    fn clear_decision(&self) {
        *lock(&self.sas_decision) = None;
    }
}

/// Starts host pairing mode and returns the link to show as a QR code.
pub(crate) async fn start_host(shared: &Arc<Shared>) -> Result<PairingUri> {
    let secret: [u8; SECRET_LEN] = rand::random();
    *lock(&shared.pairing.host) = Some(HostMode {
        secret,
        expires_at: Instant::now() + PAIRING_TTL,
        failures_by_peer: std::collections::HashMap::new(),
        total_failures: 0,
        dropped_nearby: 0,
        nearby_over: false,
        generation: shared.pairing.next_generation(),
        claimed_by: None,
    });
    // Nearby devices can list this one by name while its code is shown.
    shared.announce_name_on_lan();

    // Expire quietly; tell the UI if nobody paired in time.
    let weak = Arc::downgrade(shared);
    tokio::spawn(async move {
        tokio::time::sleep(PAIRING_TTL).await;
        if let Some(shared) = weak.upgrade() {
            let still_ours = lock(&shared.pairing.host).as_ref().is_some_and(|m| m.secret == secret);
            if still_ours {
                shared.pairing.end_host();
                shared.emit(NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Expired)));
            }
            // Even when it isn't (a check found it expired first), the name
            // may still be out.
            shared.announce_name_on_lan();
        }
    });

    let name = local_device(shared).name;
    // The code stays on screen, so by the networks as they are now. Can take a moment.
    let reading = shared.local_nets.settled().await;
    let addrs = shared.direct_addrs().await;
    Ok(PairingUri {
        id: shared.id,
        secret,
        name,
        addrs: link_addrs(addrs, default_route_ip(), &reading.nets),
    })
}

/// Most addresses a pairing link carries; more only make the QR code denser.
const MAX_LINK_ADDRS: usize = 3;

/// Picks the addresses worth putting in a pairing link: the one the default
/// route leaves from (`preferred`), then IPv4 of the other interfaces with a
/// router (`nets` has this device's), then private IPv4 (what a phone on the
/// same network almost always uses), then other IPv4, then at most one IPv6.
/// Among private ranges, home routers' `192.168/16` and `10/8` come before
/// `172.16/12`, where Hyper-V, WSL and Docker put their adapters (#148). A
/// tailnet address comes right after the preferred one: on a network that
/// keeps devices apart it's the only one that works, and VMware's adapters
/// use `192.168/16`, so they'd crowd it out otherwise. A VPN that takes the
/// default route comes after the networks here: a phone beside this device
/// can't reach it there, and with VMware's adapters it left no room for Wi-Fi.
/// Link-local IPv6 is useless without a scope ID. Discovery on the network
/// finds the device even if none of these work.
fn link_addrs(mut addrs: Vec<SocketAddr>, preferred: Option<IpAddr>, nets: &[LocalNet]) -> Vec<SocketAddr> {
    let interface = |ip: IpAddr| nets.iter().find(|n| n.net.addr().to_canonical() == ip.to_canonical());
    let rank = |a: &SocketAddr| match a.ip() {
        ip if crate::session::is_tailnet_ip(ip) => 1,
        IpAddr::V4(ip) if interface(ip.into()).is_some_and(|n| n.tunnel) => 5,
        ip if Some(ip) == preferred => 0,
        IpAddr::V4(v4) if v4.is_loopback() || v4.is_link_local() => 7,
        IpAddr::V4(ip) if interface(ip.into()).is_some_and(|n| n.routed) => 2,
        IpAddr::V4(v4) if v4.is_private() && v4.octets()[0] != 172 => 3,
        IpAddr::V4(v4) if v4.is_private() => 4,
        IpAddr::V4(_) => 5,
        IpAddr::V6(_) => 6,
    };
    let has_non_loopback = addrs.iter().any(|a| match a.ip() {
        IpAddr::V6(v6) => !v6.is_loopback() && !v6.is_unicast_link_local(),
        IpAddr::V4(v4) => !v4.is_loopback(),
    });
    addrs.retain(|a| match a.ip() {
        IpAddr::V6(v6) => !v6.is_loopback() && !v6.is_unicast_link_local(),
        IpAddr::V4(v4) => !has_non_loopback || !v4.is_loopback(),
    });
    addrs.sort_by_key(rank);
    let mut picked = Vec::new();
    let mut has_v6 = false;
    for addr in addrs {
        if addr.is_ipv6() {
            if has_v6 {
                continue;
            }
            has_v6 = true;
        }
        picked.push(addr);
        if picked.len() == MAX_LINK_ADDRS {
            break;
        }
    }
    picked
}

pub(crate) fn cancel(shared: &Shared) {
    shared.pairing.end_host();
    shared.pairing.clear_decision();
    shared.pairing.cancel_ceremonies();
    shared.announce_name_on_lan();
}

/// Runs `step` unless the user cancels pairing first.
async fn until_cancelled<T>(
    ceremony: &CancellationToken,
    step: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        _ = ceremony.cancelled() => Err(Error::Declined),
        result = step => result,
    }
}

// ---- Initiator side ----

/// Joins a host by scanning its pairing link (the phone side of the QR flow).
pub(crate) async fn join_qr(shared: &Arc<Shared>, uri: &PairingUri) -> Result<()> {
    let ceremony = shared.pairing.ceremony();
    // Also with one that's only reached over Bluetooth, which carries no pairing.
    let _any_way = shared.bluetooth_only.pair(uri.id);
    shared.remember_addrs(&uri.id, &uri.addrs);
    let conn = until_cancelled(&ceremony, dial(shared, &uri.id)).await?;
    let exchange = async {
        let (mut send, mut recv) = conn.open_bi().await.map_err(crate::error::net)?;
        let device = local_device(shared);
        let proof = proto::pair_proof(&uri.secret, &shared.id, &uri.id).to_vec();
        send_env(&mut send, Envelope::new(types::PAIR_REQUEST, &PairRequest { device, proof })?).await?;
        let accept: PairAccept = recv_env(&mut recv, STEP_TIMEOUT).await?.expect_body(types::PAIR_ACCEPT)?;
        knows_sleep(shared, &accept.device)?;
        let confirmed = PairConfirmed {
            install_id: accept.device.install_id.clone(),
            account: accept.account,
            computer: accept.computer,
            ..Default::default()
        };
        Ok((send, recv, with_confirmed(accept.device, confirmed)))
    };
    // A cancel counts until `pair.done` goes out; after that the host stores it.
    let result = match until_cancelled(&ceremony, exchange).await {
        Ok((send, recv, device)) => {
            finish_initiator(shared, &conn, send, recv, uri.id).await.map(|()| device)
        }
        Err(e) => Err(e),
    };
    settle_initiator(shared, &conn, uri.id, result).await
}

/// Starts the nearby (numeric comparison) flow with a device in pairing
/// mode. The 6-digit code arrives as [`PairingEvent::SasCode`]; answer with
/// [`crate::Node::pairing_confirm`].
pub(crate) async fn start_nearby(shared: &Arc<Shared>, peer: DeviceId) -> Result<()> {
    let ceremony = shared.pairing.ceremony();
    let nearby = shared.pairing.begin_nearby().ok_or(Error::Denied)?;
    let _any_way = shared.bluetooth_only.pair(peer);
    let conn = match until_cancelled(&ceremony, dial(shared, &peer)).await {
        Ok(conn) => conn,
        Err(e) => {
            drop(nearby);
            return Err(e);
        }
    };
    let exchange = async {
        let (mut send, mut recv) = conn.open_bi().await.map_err(crate::error::net)?;
        let n_a: [u8; NONCE_LEN] = rand::random();
        let commit = PairCommit { device: local_device(shared), c: proto::commitment(&n_a).to_vec() };
        send_env(&mut send, Envelope::new(types::PAIR_COMMIT, &commit)?).await?;
        let nonce: PairNonce = recv_env(&mut recv, STEP_TIMEOUT).await?.expect_body(types::PAIR_NONCE)?;
        if nonce.n_b.len() != NONCE_LEN {
            return Err(Error::Protocol("a pairing nonce of the wrong length".into()));
        }
        // Before the other side can work out the code, let alone show it.
        knows_sleep(shared, &nonce.device)?;
        send_env(&mut send, Envelope::new(types::PAIR_REVEAL, &PairReveal { n_a: n_a.to_vec() })?).await?;

        // We are A (initiator), the host is B.
        let code = proto::sas_code(&n_a, &nonce.n_b, &shared.id, &peer);
        let shown = Comparison { peer, code, device: nonce.device.clone().sanitized(), asked: false };
        let confirmed = exchange_decisions(shared, shown, &mut send, &mut recv, Role::Initiator).await?;
        Ok((send, recv, with_confirmed(nonce.device, confirmed)))
    };
    let result = match until_cancelled(&ceremony, exchange).await {
        Ok((send, recv, device)) => finish_initiator(shared, &conn, send, recv, peer).await.map(|()| device),
        Err(e) => Err(e),
    };
    drop(nearby);
    settle_initiator(shared, &conn, peer, result).await
}

/// Sends `pair.done`, with this device's install ID for `peer` now that the
/// pairing is confirmed, and waits until the host says it stored the pairing: with
/// `pair.stored`, or by closing with [`CLOSE_PAIRED`] (before 0.1.9). Any other
/// outcome fails the pairing here. The host may have stored it all the same when the
/// connection was lost right then; pairing again puts that right.
async fn finish_initiator(
    shared: &Shared,
    conn: &Connection,
    mut send: SendStream,
    mut recv: RecvStream,
    peer: DeviceId,
) -> Result<()> {
    let done = PairConfirmed { reads_stored: true, ..confirmed_for(shared, &peer) };
    send_env(&mut send, Envelope::new(types::PAIR_DONE, &done)?).await?;
    let _ = send.finish();
    let until = tokio::time::Instant::now() + FINISH_TIMEOUT;
    if let Ok(last) = recv_env(&mut recv, FINISH_TIMEOUT).await {
        return Ok(last.expect(types::PAIR_STORED)?);
    }
    // It said nothing more: how it ended the connection tells.
    match tokio::time::timeout_at(until, conn.closed()).await {
        Ok(ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(CLOSE_PAIRED) =>
        {
            Ok(())
        }
        Ok(other) => Err(Error::Network(format!("pairing ended unexpectedly: {other}"))),
        Err(_) => Err(Error::Timeout),
    }
}

async fn settle_initiator(
    shared: &Arc<Shared>,
    conn: &Connection,
    peer: DeviceId,
    result: Result<Paired>,
) -> Result<()> {
    match result {
        Ok(Paired { device, place }) => {
            let here = is_this_device(shared, conn).await;
            // The host waits for this, so its `pair.stored` is sure to have arrived.
            conn.close(VarInt::from_u32(CLOSE_PAIRED), b"paired");
            if here {
                // The host has stored it already; it's told when it connects.
                return Err(fail(shared, Error::Denied));
            }
            shared.complete_pairing(peer, device, &place).await.map_err(|e| {
                tracing::warn!(error = %e, "failed to store pairing");
                fail(shared, e)
            })
        }
        Err(err) => {
            // Reached, but refused because it isn't on its pairing screen:
            // say so, rather than blaming the network (#514).
            if refused_not_pairing(conn) {
                shared.emit(NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::NotPairing)));
                return Err(err);
            }
            let err = ended_there(conn, err);
            conn.close(VarInt::from_u32(CLOSE_FAILED), b"failed");
            Err(fail(shared, err))
        }
    }
}

/// `err`, or [`Error::Cancelled`] when it only says the other device ended the
/// ceremony (Cancel, or its screen closed): it was reached, so the network
/// isn't to blame.
fn ended_there(conn: &Connection, err: Error) -> Error {
    let closed_with = |why: &[u8]| {
        matches!(
            conn.close_reason(),
            Some(ConnectionError::ApplicationClosed(close))
                if close.error_code == VarInt::from_u32(CLOSE_FAILED) && close.reason.as_ref() == why
        )
    };
    if closed_with(NOT_STORED) {
        return Error::Internal("the other device couldn't save the pairing".into());
    }
    let closed = closed_with(b"failed");
    match err {
        // It finished its side in the middle of the ceremony.
        Error::Offline => Error::Cancelled,
        Error::Network(_) | Error::Protocol(_) if closed => Error::Cancelled,
        err => err,
    }
}

/// Whether the host closed this connection because it isn't in pairing mode.
fn refused_not_pairing(conn: &Connection) -> bool {
    matches!(
        conn.close_reason(),
        Some(ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(ErrorCode::Denied.close_code()) && close.reason.as_ref() == NOT_PAIRING
    )
}

/// What the other device is told, with `DENIED`, when the user here cancels
/// while comparing codes, or doesn't answer in time. An older one takes every
/// `DENIED` for codes that didn't match.
pub(crate) const CANCELLED: &str = "pairing cancelled";

/// The reason a host gives when it confirmed the pairing but couldn't save it.
const NOT_STORED: &[u8] = b"storage";

/// The reason a host gives when it refuses pairing outside pairing mode.
const NOT_PAIRING: &[u8] = b"not pairing";

// ---- Host side ----

/// Handles an incoming pairing connection (host side of both flows).
pub(crate) async fn accept(shared: Arc<Shared>, conn: Connection) {
    let peer = crate::device_id(&conn.remote_id());
    // Over a USB tunnel adb opened pairing needs no pairing mode, but any app on the
    // phone can reach the tunnel's port too: one it opened pairs only in pairing mode.
    let is_usb = shared.may_pair_over_usb(&conn) && !shared.pairing.usb_paused(Instant::now());
    let ceremony = shared.pairing.ceremony();
    // The QR code shown when this started, if one was: it may be ended once
    // this pairs, but not a newer one.
    let host_generation = shared.pairing.host_generation();
    if host_generation.is_none() && !is_usb {
        tracing::debug!(peer = %peer.short(), "refusing pairing connection: not in pairing mode");
        conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), NOT_PAIRING);
        return;
    }
    // The first stream must come soon, and not after a cancel.
    let streams = until_cancelled(&ceremony, async {
        tokio::time::timeout(STEP_TIMEOUT, conn.accept_bi())
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(crate::error::net)
    })
    .await;
    let (mut send, mut recv) = match streams {
        Ok(streams) => streams,
        Err(e) => {
            tracing::debug!(peer = %peer.short(), error = %e, "pairing connection ended before its first stream");
            conn.close(VarInt::from_u32(CLOSE_FAILED), b"failed");
            return;
        }
    };
    if is_this_device(&shared, &conn).await {
        tracing::info!(peer = %peer.short(), "refusing to pair with an app on this device");
        conn.close(VarInt::from_u32(CLOSE_FAILED), b"same device");
        return;
    }
    let result = until_cancelled(&ceremony, async {
        let first = recv_env(&mut recv, STEP_TIMEOUT).await?;
        let mut claim = None;
        let mut usb_ceremony = None;
        let device = match first.t.as_str() {
            types::PAIR_REQUEST => {
                let (device, qr) = accept_qr(&shared, peer, first, &mut send).await?;
                claim = Some(qr);
                device
            }
            types::PAIR_COMMIT => {
                if !shared.pairing.takes_nearby() && !is_usb {
                    // Too many comparisons failed: only the QR code pairs now.
                    conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), NOT_PAIRING);
                    return Err(Error::NotPairing);
                }
                let without_pairing_mode = is_usb && !shared.pairing.takes_nearby();
                let attempt = UsbCeremony(without_pairing_mode.then_some(&shared.pairing));
                match accept_nearby(&shared, peer, first, &mut send, &mut recv, is_usb).await {
                    Ok(Some(device)) => {
                        usb_ceremony = Some(attempt);
                        device
                    }
                    Ok(None) => {
                        // Busy, not a ceremony that failed.
                        attempt.done();
                        return Err(Error::Denied);
                    }
                    Err((e, Stage::Started)) => return Err(e),
                    Err((e, Stage::NonceSent)) => {
                        shared.pairing.note_dropped_nearby();
                        return Err(e);
                    }
                    Err((e, Stage::CodeShown)) => {
                        shared.pairing.record_failure(peer);
                        return Err(fail(&shared, ended_there(&conn, e)));
                    }
                }
            }
            other => {
                let reply = Envelope::error(ErrorCode::Unsupported, format!("unexpected {other}"));
                send_env(&mut send, reply).await?;
                return Err(Error::Protocol(format!("unexpected pairing message {other}")));
            }
        };
        // Store only once the initiator acknowledged our last message, and
        // for a QR code only while that code is still shown. The
        // acknowledgement carries its install ID for us.
        let done = recv_env(&mut recv, STEP_TIMEOUT).await?;
        done.expect(types::PAIR_DONE)?;
        let said = PairConfirmed::from_envelope(&done);
        let reads_stored = said.reads_stored;
        let device = with_confirmed(device, said);
        if let Some(qr) = &claim
            && !shared.pairing.host_is(qr.generation)
        {
            return Err(Error::NotPairing);
        }
        if is_this_device(&shared, &conn).await {
            return Err(fail(&shared, Error::Denied));
        }
        shared.pairing.end_host_if(claim.as_ref().map(|qr| qr.generation).or(host_generation));
        if let Some(usb_ceremony) = usb_ceremony {
            usb_ceremony.done();
        }
        Ok((device, reads_stored))
    })
    .await;
    drop(ceremony);
    // Pairing mode may have ended: the name leaves the LAN announcement with it.
    shared.announce_name_on_lan();

    match result {
        Ok((Paired { device, place }, reads_stored)) => {
            match shared.complete_pairing(peer, device, &place).await {
                Ok(()) => {
                    // A close goes out once and may get lost, and the initiator would then
                    // say the pairing failed. A message arrives, unless the connection goes.
                    if reads_stored {
                        let told = send_env(&mut send, Envelope::empty(types::PAIR_STORED)).await;
                        if told.is_ok() {
                            let _ = send.finish();
                            let _ = tokio::time::timeout(FINISH_TIMEOUT, conn.closed()).await;
                        }
                    }
                    conn.close(VarInt::from_u32(CLOSE_PAIRED), b"paired");
                }
                Err(e) => {
                    tracing::warn!(error = %e, "failed to store pairing");
                    conn.close(VarInt::from_u32(CLOSE_FAILED), NOT_STORED);
                    // Its code is over already: without this the screen would go on showing it.
                    fail(&shared, e);
                }
            }
        }
        Err(err) => {
            tracing::info!(peer = %peer.short(), error = %err, "pairing attempt failed");
            // Let the initiator read our error before the connection goes away.
            let _ = send.finish();
            let _ = tokio::time::timeout(LINGER_TIMEOUT, conn.closed()).await;
            conn.close(VarInt::from_u32(CLOSE_FAILED), b"failed");
        }
    }
}

async fn accept_qr<'a>(
    shared: &'a Arc<Shared>,
    peer: DeviceId,
    env: Envelope,
    send: &mut SendStream,
) -> Result<(DeviceInfo, QrClaim<'a>)> {
    let request: PairRequest = env.body()?;
    let Some((secret, generation)) = shared.pairing.host_secret() else {
        send_env(send, Envelope::error(ErrorCode::Denied, "pairing mode ended")).await?;
        return Err(Error::NotPairing);
    };
    if !proto::verify_pair_proof(&secret, &peer, &shared.id, &request.proof) {
        // Not counted: 128 bits can't be guessed, and counting only let a
        // wrong code end pairing for everyone.
        send_env(send, Envelope::error(ErrorCode::Denied, "pairing code mismatch")).await?;
        return Err(Error::Denied);
    }
    refuse_too_old(shared, &request.device, send).await?;
    let Some(claim) = shared.pairing.claim_qr(generation, peer) else {
        send_env(send, Envelope::error(ErrorCode::Busy, "another device is pairing with this code")).await?;
        return Err(Error::Denied);
    };
    shared.pairing.cancel_nearby();
    // The proof holds: the pairing is confirmed here, so our install ID for
    // the phone goes with the answer (where 0.1.6 and older read it too).
    let PairConfirmed { install_id, account, computer, .. } = confirmed_for(shared, &peer);
    let device = DeviceInfo { install_id, ..local_device(shared) };
    send_env(send, Envelope::new(types::PAIR_ACCEPT, &PairAccept { device, account, computer })?).await?;
    Ok((request.device, claim))
}

/// How far a nearby request got before it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The other side learned nothing.
    Started,
    /// It has this device's nonce, so it can work out the code.
    NonceSent,
    /// The code was shown here.
    CodeShown,
}

async fn accept_nearby(
    shared: &Arc<Shared>,
    peer: DeviceId,
    env: Envelope,
    send: &mut SendStream,
    recv: &mut RecvStream,
    is_usb: bool,
) -> std::result::Result<Option<DeviceInfo>, (Error, Stage)> {
    let Some(_nearby) = shared.pairing.begin_nearby() else {
        send_env(send, Envelope::error(ErrorCode::Busy, "another pairing is in progress"))
            .await
            .map_err(|e| (e, Stage::Started))?;
        return Ok(None);
    };
    let commit: PairCommit = env.body().map_err(|e| (Error::from(e), Stage::Started))?;
    let peer_device = commit.device;
    refuse_too_old(shared, &peer_device, send).await.map_err(|e| (e, Stage::Started))?;
    shared.note_discovered(peer, Some(peer_device.clone().sanitized().name));
    let n_b: [u8; NONCE_LEN] = rand::random();
    let nonce = PairNonce { device: local_device(shared), n_b: n_b.to_vec() };
    let nonce_env = Envelope::new(types::PAIR_NONCE, &nonce).map_err(|e| (Error::from(e), Stage::Started))?;
    send_env(send, nonce_env).await.map_err(|e| (e, Stage::NonceSent))?;

    let reveal: PairReveal = recv_env(recv, STEP_TIMEOUT)
        .await
        .map_err(|e| (e, Stage::NonceSent))?
        .expect_body(types::PAIR_REVEAL)
        .map_err(|e| (Error::from(e), Stage::NonceSent))?;
    if reveal.n_a.len() != NONCE_LEN || !proto::verify_commitment(&commit.c, &reveal.n_a) {
        send_env(send, Envelope::error(ErrorCode::Denied, "commitment mismatch"))
            .await
            .map_err(|e| (e, Stage::NonceSent))?;
        return Err((Error::Denied, Stage::NonceSent));
    }
    // The initiator is A, we are B.
    let code = proto::sas_code(&reveal.n_a, &n_b, &peer, &shared.id);
    // Over a USB cable there may be no pairing screen to say it on first.
    let shown = Comparison { peer, code, device: peer_device.clone().sanitized(), asked: !is_usb };
    exchange_decisions(shared, shown, send, recv, Role::Host).await.map_err(|e| (e, Stage::CodeShown))?;
    // Its install ID comes with `pair.done` (see `accept`).
    Ok(Some(peer_device))
}

// ---- Code comparison ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Sends its confirmation as soon as the local user confirms.
    Initiator,
    /// Replies last: only after both the local user and the initiator confirmed.
    Host,
}

/// A code both devices show, and whose it is.
struct Comparison {
    peer: DeviceId,
    code: String,
    device: DeviceInfo,
    /// See [`PairingEvent::SasCode`].
    asked: bool,
}

/// Shows the 6-digit code and exchanges both users' decisions. Watches the
/// peer while waiting for the local user, so a decline on the other device
/// ends the comparison right away. The host's last `pair.confirm`, sent once
/// both confirmed, carries its install ID for the initiator; returns what the
/// peer's `pair.confirm` carried (nothing from an initiator, or from 0.1.6).
async fn exchange_decisions(
    shared: &Arc<Shared>,
    shown: Comparison,
    send: &mut SendStream,
    recv: &mut RecvStream,
    role: Role,
) -> Result<PairConfirmed> {
    let Comparison { peer, code, device, asked } = shown;
    let device = DeviceInfo { app: None, ..device };
    let decision = shared.pairing.await_decision(peer, &code)?;
    shared.emit(NodeEvent::Pairing(PairingEvent::SasCode { peer, code, device, asked }));

    let mut decision = Box::pin(tokio::time::timeout(SAS_DECISION_TIMEOUT, decision));
    // Created once: reading a frame isn't cancel-safe, so it must not be
    // restarted when the other branch wins.
    let mut remote = Box::pin(recv_env(recv, SAS_DECISION_TIMEOUT));
    let (mut local_ok, mut remote_ok) = (false, false);
    let mut confirmed = PairConfirmed::default();
    while !(local_ok && remote_ok) {
        tokio::select! {
            outcome = &mut decision, if !local_ok => {
                if !matches!(outcome, Ok(Ok(true))) {
                    shared.pairing.clear_decision();
                    let why = if matches!(outcome, Ok(Ok(false))) { "codes did not match" } else { CANCELLED };
                    send_env(send, Envelope::error(ErrorCode::Denied, why)).await?;
                    // The one who started closes the connection next, which drops
                    // what's still on its way: the other device would then say
                    // "cancelled" for codes that didn't match.
                    let _ = send.finish();
                    let _ = tokio::time::timeout(LINGER_TIMEOUT, send.stopped()).await;
                    return Err(Error::Declined);
                }
                local_ok = true;
                if role == Role::Initiator {
                    send_env(send, Envelope::empty(types::PAIR_CONFIRM)).await?;
                }
            }
            reply = &mut remote, if !remote_ok => {
                let outcome = reply.and_then(|env| {
                    env.expect(types::PAIR_CONFIRM)?;
                    Ok(PairConfirmed::from_envelope(&env))
                });
                match outcome {
                    Ok(said) => confirmed = said,
                    Err(err) => {
                        shared.pairing.clear_decision();
                        return Err(err);
                    }
                }
                remote_ok = true;
            }
        }
    }
    if role == Role::Host {
        // Both users confirmed: only now does our install ID go.
        let last = confirmed_for(shared, &peer);
        send_env(send, Envelope::new(types::PAIR_CONFIRM, &last)?).await?;
    }
    Ok(confirmed)
}

// ---- Helpers ----

/// This device's description as pairing sends it before anything is
/// confirmed: never with an install ID (the core keeps its secret apart). With the
/// app's version, which says that it knows devices that sleep ([`knows_sleep`]).
fn local_device(shared: &Shared) -> DeviceInfo {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "test-support")]
    if shared.sleep.says_as_0_1_7.load(std::sync::atomic::Ordering::Relaxed) {
        return local.device.clone();
    }
    DeviceInfo { app: Some(local.app_version.clone()), ..local.device.clone() }
}

/// On a device that sleeps, whether `device` knows such devices: only versions that do
/// say their version in pairing, whatever it is. Another one would run its rules for a
/// phone that disconnects (lock the PC) each time this app is closed. Any other device
/// pairs with every version.
fn knows_sleep(shared: &Shared, device: &DeviceInfo) -> Result<()> {
    if !shared.sleeps_here() || device.app.is_some() {
        return Ok(());
    }
    tracing::info!("the other device doesn't know devices that sleep; not pairing with it");
    Err(Error::VersionTooOld { side: crate::Side::Remote })
}

/// [`knows_sleep`] for a device that pairs with this one: it's told, and so is the user
/// here.
async fn refuse_too_old(shared: &Shared, device: &DeviceInfo, send: &mut SendStream) -> Result<()> {
    if let Err(e) = knows_sleep(shared, device) {
        send_env(send, Envelope::error(ErrorCode::VersionTooOld, "update NectarLink on this device")).await?;
        return Err(fail(shared, e));
    }
    Ok(())
}

/// What this device tells `peer` once the pairing is confirmed: its install ID, and
/// the account and computer it runs on, as that peer sees them.
fn confirmed_for(shared: &Shared, peer: &DeviceId) -> PairConfirmed {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    PairConfirmed {
        install_id: local.install_id_for(peer),
        account: local.account_for(peer),
        computer: local.computer_for(peer),
        reads_stored: false,
    }
}

/// A peer a pairing was confirmed with, as it's stored.
#[derive(Debug)]
struct Paired {
    device: DeviceInfo,
    /// Which account on which computer it is.
    place: Place,
}

/// The peer's description with the install ID and place it gave once confirmed. The one
/// value a peer on 0.1.6 or older sent with its description isn't kept: every
/// device it ever paired with knows it, so it can't be what gives a new
/// pairing an old one's settings and queue.
fn with_confirmed(mut device: DeviceInfo, confirmed: PairConfirmed) -> Paired {
    device.install_id = confirmed.install_id;
    let valid = |id: Option<String>| id.filter(|id| nectarlink_protocol::messages::is_valid_install_id(id));
    let place = Place { account: valid(confirmed.account), computer: valid(confirmed.computer) };
    Paired { device: device.sanitized(), place }
}

/// Whether the other end of `conn` is on this device itself, where only other
/// devices may pair ([`crate::NodeConfig::pair_other_devices_only`]). A PC on
/// the USB cable comes in over loopback too, through a tunnel adb opened. A tunnel
/// adb didn't vouch for (a PC on 0.1.6 can't show it did) proves nothing either way:
/// then the other end has to be reached over the network as well.
async fn is_this_device(shared: &Shared, conn: &Connection) -> bool {
    if !shared.pairing.other_devices_only || shared.may_pair_over_usb(conn) {
        return false;
    }
    let own = shared.local_nets.settled().await;
    let peer = crate::device_id(&conn.remote_id());
    let paths: Vec<(IpAddr, bool)> = conn
        .paths()
        .iter()
        .filter_map(|p| match p.remote_addr() {
            iroh::TransportAddr::Ip(addr) => Some((addr.ip(), shared.is_usb_addr_for(&peer, addr))),
            _ => None,
        })
        .collect();
    leads_here(&paths, &own.ips)
}

/// Whether a connection's `paths`, each with whether it's the peer's tunnel, lead to this
/// device itself.
fn leads_here(paths: &[(IpAddr, bool)], own: &[netdev::ipnet::IpNet]) -> bool {
    let over_network = paths.iter().any(|(ip, _)| !is_own_ip(*ip, own));
    paths.iter().any(|(ip, tunnel)| is_own_ip(*ip, own) && !(*tunnel && over_network))
}

/// Whether `conn` has a path through its peer's tunnel.
fn uses_tunnel(shared: &Shared, conn: &Connection) -> bool {
    let peer = crate::device_id(&conn.remote_id());
    conn.paths().iter().any(|p| match p.remote_addr() {
        iroh::TransportAddr::Ip(addr) => shared.is_usb_addr_for(&peer, addr),
        _ => false,
    })
}

/// [`is_this_device`] for a new connection: one through a tunnel gets a moment for its path
/// over the network ([`NETWORK_PATH_WAIT`]).
async fn stays_on_this_device(shared: &Shared, conn: &Connection) -> bool {
    let started = tokio::time::Instant::now();
    while is_this_device(shared, conn).await {
        if !uses_tunnel(shared, conn)
            || started.elapsed() >= NETWORK_PATH_WAIT
            || conn.close_reason().is_some()
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Whether `ip` is this device's: loopback, or one of its networks' addresses.
fn is_own_ip(ip: IpAddr, own: &[netdev::ipnet::IpNet]) -> bool {
    let ip = ip.to_canonical();
    ip.is_loopback() || own.iter().any(|net| net.addr().to_canonical() == ip)
}

/// Connects to `peer` to pair, by every address known and whatever a lookup
/// adds. Over the network it goes on for a while with new dials, as one try by
/// the user: a single failure is reported.
async fn dial(shared: &Arc<Shared>, peer: &DeviceId) -> Result<Connection> {
    let started = tokio::time::Instant::now();
    loop {
        shared.use_sighting(peer);
        let mut addr = EndpointAddr::new(crate::public_key(peer)?);
        // Only other devices may pair here: over a tunnel adb didn't vouch for that can't be
        // told, so it's the network then.
        let usb_target = shared
            .usb_peer_or_pending_addr(peer)
            .filter(|(addr, _)| !shared.pairing.other_devices_only || shared.is_adb_tunnel(addr.port()));
        if let Some((usb_addr, _)) = usb_target {
            addr = addr.with_ip_addr(usb_addr);
        }
        let within = if usb_target.is_some() { USB_DIAL_TIMEOUT } else { DIAL_TRY };
        let connect = async {
            let options = ConnectOptions::new().with_transport_config(shared.pairing_transport.clone());
            let connecting = shared.endpoint.connect_with_opts(addr, ALPN_PAIR, options).await;
            connecting.map_err(crate::error::net)?.await.map_err(crate::error::net)
        };
        let err = match tokio::time::timeout(within, connect).await {
            Ok(Ok(conn)) => {
                if !shared.verify_usb_connection(&conn).await {
                    conn.close(VarInt::from_u32(CLOSE_FAILED), b"usb mismatch");
                    return Err(Error::Denied);
                }
                if let Some((usb_addr, true)) = usb_target
                    && shared.usb_peer_addr(peer) != Some(usb_addr)
                {
                    shared.cancel_pending_usb_port(usb_addr.port());
                    conn.close(VarInt::from_u32(CLOSE_FAILED), b"usb unverified");
                    return Err(Error::Denied);
                }
                if stays_on_this_device(shared, &conn).await {
                    let tunnel = uses_tunnel(shared, &conn);
                    conn.close(VarInt::from_u32(CLOSE_FAILED), b"same device");
                    if tunnel {
                        // Most likely a PC, which the network doesn't reach. No codes were compared.
                        tracing::info!(peer = %peer.short(), "only reached through a tunnel adb didn't open");
                        *lock(&shared.pairing.unreached) = Some(PairingUnreached::NoAnswer);
                        return Err(fail(shared, Error::Timeout));
                    }
                    return Err(fail(shared, Error::Denied));
                }
                return Ok(conn);
            }
            Ok(Err(e)) => e,
            Err(_) => Error::Timeout,
        };
        if let Some((usb_addr, true)) = usb_target {
            shared.cancel_pending_usb_port(usb_addr.port());
            return Err(err);
        }
        if usb_target.is_none() && started.elapsed() < DIAL_FOR {
            tracing::debug!(peer = %peer.short(), error = %err, "couldn't reach it to pair; trying again");
            tokio::time::sleep(DIAL_PAUSE).await;
            continue;
        }
        // The networks as they are now: Wi-Fi may have gone or come since the last read.
        let networks = shared.local_nets.clone();
        let reading =
            tokio::task::spawn_blocking(move || networks.get(crate::usb_net::LIVE_FRESH)).await.ok();
        let why = unreached(
            &shared.known_addrs(peer),
            reading.as_ref().map_or(&[][..], |r| r.nets.as_slice()),
            shared.heard_on_lan(peer, HEARD_LATELY),
        );
        tracing::info!(peer = %peer.short(), error = %err, reason = ?why, "couldn't reach it to pair");
        *lock(&shared.pairing.unreached) = Some(why);
        crate::diag::health::count_unreached(Some(why));
        shared.emit(NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Unreachable)));
        return Err(err);
    }
}

/// What a dial that reached nobody points at, from the other device's `addrs`,
/// this device's `nets`, and whether it was `heard` on this network.
fn unreached(addrs: &[SocketAddr], nets: &[LocalNet], heard: bool) -> PairingUnreached {
    let link_local = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    if heard {
        return PairingUnreached::ShutOut;
    }
    // The OS said nothing: nothing to go by.
    if nets.is_empty() {
        return PairingUnreached::NoAnswer;
    }
    let here: Vec<&LocalNet> = nets.iter().filter(|n| !n.tunnel && !link_local(n.net.addr())).collect();
    if here.is_empty() {
        return PairingUnreached::NoNetwork;
    }
    let mut private = addrs
        .iter()
        .map(|a| a.ip().to_canonical())
        .filter(|ip| ip.is_ipv4() && crate::session::is_private_lan_ip(*ip) && !link_local(*ip))
        .peekable();
    if private.peek().is_some() && private.all(|ip| !here.iter().any(|n| n.net.contains(&ip))) {
        return PairingUnreached::OtherNetwork;
    }
    PairingUnreached::NoAnswer
}

/// Sends one message; a peer that stops reading can't hold it past [`STEP_TIMEOUT`].
async fn send_env(send: &mut SendStream, env: Envelope) -> Result<()> {
    tokio::time::timeout(STEP_TIMEOUT, write_frame(send, &env.to_cbor()))
        .await
        .map_err(|_| Error::Timeout)??;
    Ok(())
}

async fn recv_env(recv: &mut RecvStream, timeout: Duration) -> Result<Envelope> {
    let frame = tokio::time::timeout(timeout, read_frame(recv)).await.map_err(|_| Error::Timeout)??;
    Ok(Envelope::from_cbor(&frame.ok_or(Error::Offline)?)?)
}

/// Reports a failed ceremony to the UI and passes the error through.
fn fail(shared: &Shared, err: Error) -> Error {
    let failure = match &err {
        Error::Denied => PairingFailure::Rejected,
        Error::Declined => PairingFailure::Declined,
        Error::Cancelled => PairingFailure::Cancelled,
        Error::VersionTooOld { side: crate::Side::Remote } => PairingFailure::TooOld,
        Error::Timeout | Error::Offline | Error::Network(_) => PairingFailure::Unreachable,
        other => PairingFailure::Other(other.to_string()),
    };
    if failure == PairingFailure::Unreachable {
        crate::diag::health::count_unreached(None);
    }
    shared.emit(NodeEvent::Pairing(PairingEvent::Failed(failure)));
    err
}

/// This device's address on the default route, the one that most likely
/// reaches the LAN, if there's a default route. Connecting a UDP socket only
/// picks a route; nothing is sent.
fn default_route_ip() -> Option<IpAddr> {
    if crate::loopback::only() {
        return None;
    }
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    // TEST-NET-1 (RFC 5737): never local, so it takes the default route.
    socket.connect(("192.0.2.1", 9)).ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_links_carry_the_useful_addresses() {
        let addrs: Vec<SocketAddr> = [
            "[2001:db8:1::1]:5000",
            "[fe80::1]:5000",
            "100.64.0.1:5000",
            "[2001:db8:1::2]:5000",
            "192.168.1.20:5000",
            "127.0.0.1:5000",
        ]
        .iter()
        .map(|a| a.parse().unwrap())
        .collect();
        let picked: Vec<String> = link_addrs(addrs, None, &[]).iter().map(ToString::to_string).collect();
        assert_eq!(picked, ["100.64.0.1:5000", "192.168.1.20:5000", "[2001:db8:1::1]:5000"]);
        let loopback_only: Vec<SocketAddr> = ["127.0.0.1:5000".parse().unwrap()].into();
        let fallback: Vec<String> =
            link_addrs(loopback_only, None, &[]).iter().map(ToString::to_string).collect();
        assert_eq!(fallback, ["127.0.0.1:5000"]);
        assert!(link_addrs(Vec::new(), None, &[]).is_empty());
    }

    /// Virtual adapters used to fill the slots after Wi-Fi, leaving out Tailscale.
    #[test]
    fn pairing_links_keep_the_tailnet_address_beside_virtual_adapters() {
        let addrs: Vec<SocketAddr> = [
            "172.17.144.1:61845",
            "172.21.192.1:61845",
            "100.67.18.105:61845",
            "192.168.1.123:61845",
            "[fd7a:115c:a1e0::1]:61845",
        ]
        .iter()
        .map(|a| a.parse().unwrap())
        .collect();
        let picked: Vec<String> = link_addrs(addrs, None, &[]).iter().map(ToString::to_string).collect();
        assert_eq!(picked, ["100.67.18.105:61845", "[fd7a:115c:a1e0::1]:61845", "192.168.1.123:61845"]);
    }

    /// VMware's VMnet1 and VMnet8 are `192.168` too, beside the Wi-Fi the route leaves from.
    #[test]
    fn pairing_links_keep_the_tailnet_address_beside_vmware() {
        let addrs: Vec<SocketAddr> =
            ["192.168.56.1:61845", "192.168.80.1:61845", "100.67.18.105:61845", "10.20.30.40:61845"]
                .iter()
                .map(|a| a.parse().unwrap())
                .collect();
        let wifi = "10.20.30.40".parse().ok();
        let picked: Vec<String> = link_addrs(addrs, wifi, &[]).iter().map(ToString::to_string).collect();
        assert_eq!(picked, ["10.20.30.40:61845", "100.67.18.105:61845", "192.168.56.1:61845"]);
    }

    /// #148: three Hyper-V adapters used to fill every slot, leaving out Wi-Fi.
    #[test]
    fn pairing_links_keep_the_lan_address_beside_virtual_adapters() {
        let addrs: Vec<SocketAddr> =
            ["172.17.144.1:61845", "172.21.192.1:61845", "172.27.208.1:61845", "192.168.1.123:61845"]
                .iter()
                .map(|a| a.parse().unwrap())
                .collect();
        let picked = |preferred: Option<&str>| -> Vec<String> {
            link_addrs(addrs.clone(), preferred.map(|p| p.parse().unwrap()), &[])
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        // Without a default route, the home range still comes first.
        assert_eq!(picked(None), ["192.168.1.123:61845", "172.17.144.1:61845", "172.21.192.1:61845"]);
        // The default route's address leads, even in 172.16/12.
        assert_eq!(
            picked(Some("172.21.192.1")),
            ["172.21.192.1:61845", "192.168.1.123:61845", "172.17.144.1:61845"]
        );
        // And a 10/8 LAN beats the adapters too.
        let mut with_ten = addrs.clone();
        with_ten.pop();
        with_ten.push("10.0.0.5:61845".parse().unwrap());
        let picked: Vec<String> = link_addrs(with_ten, None, &[]).iter().map(ToString::to_string).collect();
        assert_eq!(picked[0], "10.0.0.5:61845");
    }

    fn local_net(cidr: &str, tunnel: bool, routed: bool) -> LocalNet {
        LocalNet { net: cidr.parse().unwrap(), index: 1, usb: false, tunnel, routed }
    }

    /// A VPN took the first place and VMware's two adapters the rest.
    #[test]
    fn pairing_links_keep_the_lan_address_beside_a_vpn_and_vmware() {
        let addrs: Vec<SocketAddr> =
            ["10.8.0.2:61845", "192.168.56.1:61845", "192.168.80.1:61845", "192.168.1.20:61845"]
                .iter()
                .map(|a| a.parse().unwrap())
                .collect();
        let nets = [
            local_net("10.8.0.2/24", true, true),
            local_net("192.168.56.1/24", false, false),
            local_net("192.168.80.1/24", false, false),
            local_net("192.168.1.20/24", false, true),
        ];
        let vpn = "10.8.0.2".parse().ok();
        let picked: Vec<String> = link_addrs(addrs, vpn, &nets).iter().map(ToString::to_string).collect();
        assert_eq!(picked, ["192.168.1.20:61845", "192.168.56.1:61845", "192.168.80.1:61845"]);
    }

    #[test]
    fn a_dial_that_reached_nobody_says_what_it_points_at() {
        use PairingUnreached::*;
        let pc: Vec<SocketAddr> = vec!["192.168.1.20:5000".parse().unwrap()];
        let wifi = local_net("192.168.1.7/24", false, true);
        let guest = local_net("10.0.5.7/24", false, true);
        let mobile = local_net("100.90.1.2/30", true, true);
        let link_local = local_net("fe80::7/64", false, false);
        // On the same network: the firewall or the router.
        assert_eq!(unreached(&pc, &[wifi, mobile], false), NoAnswer);
        // It answers mDNS there: not the router.
        assert_eq!(unreached(&pc, &[wifi], true), ShutOut);
        // A guest Wi-Fi, or the neighbours'.
        assert_eq!(unreached(&pc, &[guest, mobile], false), OtherNetwork);
        // Wi-Fi off.
        assert_eq!(unreached(&pc, &[mobile, link_local], false), NoNetwork);
        // Nothing to go by: no claim about networks.
        assert_eq!(unreached(&[], &[guest], false), NoAnswer);
        assert_eq!(unreached(&pc, &[], false), NoAnswer);
        let tailnet: Vec<SocketAddr> = vec!["100.67.18.105:5000".parse().unwrap()];
        assert_eq!(unreached(&tailnet, &[guest], false), NoAnswer);
    }

    #[test]
    #[ignore = "needs the real network"]
    fn the_default_route_address_is_a_real_one() {
        // No default route (an offline test machine) is fine too.
        if let Some(ip) = default_route_ip() {
            assert!(!ip.is_loopback() && !ip.is_unspecified(), "{ip}");
        }
    }

    fn described(install_id: Option<&str>) -> DeviceInfo {
        DeviceInfo {
            name: "Pixel".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: install_id.map(str::to_owned),
            app: None,
        }
    }

    #[test]
    fn the_install_id_given_once_confirmed_is_the_one_kept() {
        const CONFIRMED: &str = "0123456789abcdef0123456789abcdef";
        const LEGACY: &str = "fedcba9876543210fedcba9876543210";
        const ACCOUNT: &str = "00112233445566778899aabbccddeeff";
        let with_confirmed = |device, said| super::with_confirmed(device, said).device;
        let said = PairConfirmed {
            install_id: Some(CONFIRMED.into()),
            account: Some(ACCOUNT.into()),
            computer: Some(ACCOUNT.into()),
            reads_stored: false,
        };
        // A peer on 0.1.7: nothing before, its ID for us once confirmed.
        assert_eq!(with_confirmed(described(None), said.clone()).install_id.as_deref(), Some(CONFIRMED));
        // A peer on 0.1.6 or older: every device it paired with knows its one
        // value, so it isn't kept.
        let legacy = with_confirmed(described(Some(LEGACY)), PairConfirmed::default());
        assert_eq!(legacy.install_id, None);
        // Should both come, the confirmed one wins.
        assert_eq!(with_confirmed(described(Some(LEGACY)), said).install_id.as_deref(), Some(CONFIRMED));
        // Neither: none. A malformed one is dropped.
        assert_eq!(with_confirmed(described(None), PairConfirmed::default()).install_id, None);
        let bad = PairConfirmed {
            install_id: Some("BAD".into()),
            account: Some("BAD".into()),
            computer: Some("BAD".into()),
            reads_stored: false,
        };
        assert_eq!(super::with_confirmed(described(None), bad.clone()).place, Place::default());
        assert_eq!(with_confirmed(described(None), bad).install_id, None);
        // The account comes along.
        let said = PairConfirmed {
            install_id: Some(CONFIRMED.into()),
            account: Some(ACCOUNT.into()),
            computer: Some(ACCOUNT.into()),
            reads_stored: false,
        };
        let place = super::with_confirmed(described(None), said).place;
        assert_eq!((place.account.as_deref(), place.computer.as_deref()), (Some(ACCOUNT), Some(ACCOUNT)));
    }

    #[test]
    fn second_nearby_ceremony_is_refused_without_clobbering_decision() {
        let state = PairingState::default();
        let guard = state.begin_nearby().expect("first nearby starts");
        assert!(state.begin_nearby().is_none(), "concurrent nearby is refused");

        let peer_a = DeviceId([1; 32]);
        let peer_b = DeviceId([2; 32]);
        let mut rx = state.await_decision(peer_a, "123456").expect("first decision registered");
        assert!(matches!(state.await_decision(peer_b, "654321"), Err(Error::Denied)));

        state.decide(true).expect("decision delivered to first ceremony");
        assert_eq!(rx.try_recv(), Ok(true));

        drop(guard);
        assert!(state.begin_nearby().is_some(), "slot released after guard drops");
    }

    #[test]
    fn an_answer_counts_only_for_the_code_and_device_it_was_given_for() {
        let state = PairingState::default();
        let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut rx = state.await_decision(b, "222222").unwrap();
        // Given while another device's code was on screen, or this one's earlier code.
        assert!(matches!(state.answer(&a, "222222", true), Err(Error::NotPairing)));
        assert!(matches!(state.answer(&b, "111111", true), Err(Error::NotPairing)));
        assert!(rx.try_recv().is_err(), "the open comparison still waits");
        state.answer(&b, "222222", true).unwrap();
        assert_eq!(rx.try_recv(), Ok(true));
        assert!(matches!(state.answer(&b, "222222", true), Err(Error::NotPairing)), "once");
    }

    #[test]
    fn nearby_requests_dropped_early_leave_only_the_qr_code() {
        let state = PairingState::default();
        assert!(!state.takes_nearby(), "not without pairing mode");
        let generation = hosting(&state);
        for _ in 0..MAX_DROPPED_NEARBY {
            assert!(state.takes_nearby());
            state.note_dropped_nearby();
        }
        assert!(!state.takes_nearby());
        assert!(state.host_is(generation), "the QR code still pairs");
        hosting(&state);
        assert!(state.takes_nearby(), "a new code starts over");
    }

    #[test]
    fn this_devices_own_addresses_are_told_from_others() {
        let own: Vec<netdev::ipnet::IpNet> =
            vec!["192.168.1.20/24".parse().unwrap(), "2001:db8::5/64".parse().unwrap()];
        for ip in ["127.0.0.1", "::1", "192.168.1.20", "::ffff:192.168.1.20", "2001:db8::5"] {
            assert!(is_own_ip(ip.parse().unwrap(), &own), "{ip}");
        }
        for ip in ["192.168.1.21", "10.0.2.2", "2001:db8::6"] {
            assert!(!is_own_ip(ip.parse().unwrap(), &own), "{ip}");
        }
    }

    #[test]
    fn a_tunnel_counts_as_this_device_unless_the_network_reaches_the_peer_too() {
        let own: Vec<netdev::ipnet::IpNet> = vec!["192.168.1.20/24".parse().unwrap()];
        let here = |paths: &[(&str, bool)]| {
            let paths: Vec<(IpAddr, bool)> =
                paths.iter().map(|(ip, tunnel)| (ip.parse().unwrap(), *tunnel)).collect();
            leads_here(&paths, &own)
        };
        assert!(!here(&[]), "over a relay alone");
        assert!(!here(&[("192.168.1.30", false)]));
        assert!(here(&[("127.0.0.1", true)]), "any app here can open a tunnel");
        assert!(here(&[("127.0.0.1", true), ("192.168.1.20", false)]), "its own address isn't the network");
        assert!(!here(&[("127.0.0.1", true), ("192.168.1.30", false)]));
        assert!(here(&[("127.0.0.1", false), ("192.168.1.30", false)]), "loopback that's no tunnel");
    }

    fn hosting(state: &PairingState) -> u64 {
        let generation = state.next_generation();
        *lock(&state.host) = Some(HostMode {
            secret: [7; SECRET_LEN],
            expires_at: Instant::now() + PAIRING_TTL,
            failures_by_peer: std::collections::HashMap::new(),
            total_failures: 0,
            dropped_nearby: 0,
            nearby_over: false,
            generation,
            claimed_by: None,
        });
        generation
    }

    #[test]
    fn one_qr_code_pairs_one_device_at_a_time() {
        let state = PairingState::default();
        let generation = hosting(&state);
        let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let claim = state.claim_qr(generation, a).expect("the first device claims it");
        assert!(state.claim_qr(generation, b).is_none(), "a second device must wait");
        drop(claim);
        assert!(state.claim_qr(generation, b).is_some(), "a failed ceremony lets the code go");
    }

    #[test]
    fn an_old_ceremony_cant_finish_on_or_end_a_newer_code() {
        let state = PairingState::default();
        let old = hosting(&state);
        let claim = state.claim_qr(old, DeviceId([1; 32])).unwrap();
        let new = hosting(&state);
        assert!(!state.host_is(claim.generation), "the old code's ceremony can't store");
        state.end_host_if(Some(old));
        assert!(state.host_is(new), "and doesn't end the new code");
        state.end_host_if(Some(new));
        assert!(!state.is_hosting());
    }

    #[test]
    fn cancel_stops_ceremonies_running_now_but_not_later_ones() {
        let state = PairingState::default();
        let running = state.ceremony();
        assert!(state.ceremony_active());
        state.cancel_ceremonies();
        assert!(running.is_cancelled());
        assert!(!state.ceremony_active());
        assert!(!state.ceremony().is_cancelled());
    }

    #[test]
    fn failures_are_tracked_per_peer_and_cancel_nearby_dismisses_pending_sas() {
        let state = PairingState::default();
        *lock(&state.host) = Some(HostMode {
            secret: [7; SECRET_LEN],
            expires_at: Instant::now() + PAIRING_TTL,
            failures_by_peer: std::collections::HashMap::new(),
            total_failures: 0,
            dropped_nearby: 0,
            nearby_over: false,
            generation: 1,
            claimed_by: None,
        });
        let peer_a = DeviceId([1; 32]);
        let peer_b = DeviceId([2; 32]);
        for _ in 0..4 {
            state.record_failure(peer_a);
            state.record_failure(peer_b);
        }
        assert!(state.takes_nearby(), "4 failures from two different peers do not end it");
        state.record_failure(peer_a);
        assert!(!state.takes_nearby(), "5th failure from one peer ends nearby pairing");
        assert!(state.is_hosting() && state.claim_qr(1, peer_b).is_some(), "the QR code still works");

        let mut rx = state.await_decision(peer_a, "123456").unwrap();
        state.cancel_nearby();
        assert_eq!(rx.try_recv(), Ok(false));
    }

    #[test]
    fn total_failures_across_peers_leave_only_the_qr_code() {
        let state = PairingState::default();
        hosting(&state);
        for i in 0..(MAX_TOTAL_FAILED_ATTEMPTS - 1) {
            let peer = DeviceId([i as u8 + 10; 32]);
            state.record_failure(peer);
        }
        assert!(state.takes_nearby(), "just below the total failure limit stays open");
        state.record_failure(DeviceId([99; 32]));
        assert!(!state.takes_nearby(), "reaching the total failure limit ends nearby pairing");
        assert!(state.is_hosting());
        hosting(&state);
        assert!(state.takes_nearby(), "a new code starts over");
    }
}
