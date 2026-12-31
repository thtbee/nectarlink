// SPDX-License-Identifier: MPL-2.0
//! The link test (#726): the round trip and throughput to a paired device on
//! the path the connection uses now, for `nectarlink link-test` and the
//! Connection Doctor's **Test the connection**.
//!
//! The round trip is pings on the control stream, one at a time, at most
//! every [`PING_EVERY`]. Throughput is a `diag` stream each way
//! (docs/protocol/diag.md §4): zeros for [`THROUGHPUT_FOR`] or
//! [`diag::LINK_TEST_MAX_BYTES`], whichever comes first, so a test moves
//! a bounded amount and takes a few seconds. It runs only when asked, and
//! not over a relay unless asked for (that's mobile data on one side or the
//! other) or over Bluetooth (no streams there).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iroh::endpoint::{RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{LinkTestAsk, LinkTestDone, Ping, StreamHeader, diag, types},
    read_frame, write_frame,
};

use crate::{Error, Result, events::ConnectionPath, node::Shared, session::Session};

/// Most pings sent.
pub const PINGS: u32 = 50;
/// Least time from one ping to the next.
pub const PING_EVERY: Duration = Duration::from_millis(20);
/// Pings stop after this long, however many went: a slow link gets fewer.
const PINGS_AT_MOST: Duration = Duration::from_secs(3);
/// A ping not answered in this long counts as lost.
const PING_TIMEOUT: Duration = Duration::from_secs(2);
/// How long each direction sends for.
pub const THROUGHPUT_FOR: Duration = Duration::from_secs(2);
/// How long to wait for the other side to agree, and for its count at the end.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// A receiving side gives up this long after the sender's time is up.
const GRACE: Duration = Duration::from_secs(2);
const STOPPED: u32 = diag::LINK_TEST_STOPPED;
/// How often throughput checks the connection hasn't moved to a relay.
const PATH_CHECK_EVERY: Duration = Duration::from_millis(100);
/// What's sent: zeros, this much per write.
static ZEROS: [u8; 64 * 1024] = [0; 64 * 1024];

// A test stays light: within what a receiver takes, and seconds, not minutes.
const _: () = assert!(THROUGHPUT_FOR.as_millis() <= diag::LINK_TEST_MAX_MS as u128);
const _: () = assert!(PING_EVERY.as_millis() * PINGS as u128 <= PINGS_AT_MOST.as_millis());
const _: () = assert!(THROUGHPUT_FOR.as_millis() * 2 + PINGS_AT_MOST.as_millis() <= 10_000);

/// What a link test measured.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkTest {
    /// The path the connection used when the test began.
    pub path: ConnectionPath,
    /// Pings answered.
    pub samples: u32,
    /// Pings sent and not answered in time.
    pub lost: u32,
    /// Median round trip, in milliseconds.
    pub rtt_p50_ms: f64,
    /// 95th percentile round trip, in milliseconds.
    pub rtt_p95_ms: f64,
    /// From this device to the other, in megabits per second.
    pub up_mbps: Option<f64>,
    /// From the other device to this one, in megabits per second.
    pub down_mbps: Option<f64>,
    /// Why throughput is missing, when it is.
    pub skipped: Option<ThroughputSkipped>,
}

/// Why a link test measured only the round trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThroughputSkipped {
    /// The connection goes through a relay, and that wasn't asked for:
    /// one side may be on mobile data.
    Relay,
    /// The connection goes straight over the internet (to a mobile data
    /// address, say), and that wasn't asked for, as with [`Self::Relay`].
    Internet,
    /// Over Bluetooth only light messages go.
    Bluetooth,
    /// The other device's app is older than the link test.
    Unsupported,
    /// The other device is already answering a link test from here.
    Busy,
    /// A throughput stream broke off (the connection moved or dropped).
    Failed,
}

/// Runs the link test with `peer`. `over_relay` lets throughput run through
/// a relay too.
pub(crate) async fn run(shared: &Arc<Shared>, peer: DeviceId, over_relay: bool) -> Result<LinkTest> {
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    let path = session.carried_by();
    let (rtts, sent) = round_trips(&session).await;
    let samples = u32::try_from(rtts.len()).unwrap_or(u32::MAX);
    let lost = sent.saturating_sub(samples);
    let Some((rtt_p50_ms, rtt_p95_ms)) = rtt_summary(rtts) else {
        return Err(Error::Timeout);
    };
    // The path now, not when the pings began: the session can move to a
    // relay in between (Wi-Fi lost with away mode on).
    let on_this_network = session.selected_direct_addr().map(|addr| shared.is_lan_peer_ip(&peer, addr.ip()));
    let skipped = match path_skip(session.carried_by(), on_this_network, over_relay) {
        Some(why) => Some(why),
        None if !shared.offers(&peer, diag::LINK_TEST)? => Some(ThroughputSkipped::Unsupported),
        None => None,
    };
    let (up_mbps, down_mbps, skipped) = match skipped {
        Some(why) => (None, None, Some(why)),
        None => {
            let mut guard = PathGuard::new(&session, over_relay);
            let up = upload(&session, &mut guard).await;
            let down = if up.is_ok() { download(&session, &mut guard).await } else { Err(Error::Offline) };
            match (up, down) {
                // Moved to a relay mid-test: stopped there, like one that began on it.
                _ if guard.tripped => (None, None, Some(ThroughputSkipped::Relay)),
                (Ok(up), Ok(down)) => {
                    // Nothing at all moved one way: as good as broken off.
                    let failed = (up.is_none() || down.is_none()).then_some(ThroughputSkipped::Failed);
                    (up, down, failed)
                }
                (Err(Error::Denied), _) | (_, Err(Error::Denied)) => {
                    (None, None, Some(ThroughputSkipped::Busy))
                }
                (Err(Error::Unsupported), _) => (None, None, Some(ThroughputSkipped::Unsupported)),
                (up, down) => {
                    tracing::info!(
                        peer = %peer.short(),
                        up = ?up.as_ref().err(),
                        down = ?down.as_ref().err(),
                        "link test throughput broke off"
                    );
                    (up.ok().flatten(), down.ok().flatten(), Some(ThroughputSkipped::Failed))
                }
            }
        }
    };
    tracing::info!(
        peer = %peer.short(),
        ?path,
        samples,
        lost,
        rtt_p50_ms,
        rtt_p95_ms,
        ?up_mbps,
        ?down_mbps,
        ?skipped,
        "link test"
    );
    Ok(LinkTest { path, samples, lost, rtt_p50_ms, rtt_p95_ms, up_mbps, down_mbps, skipped })
}

/// Pings, one in flight at a time: the round trips answered, and how many
/// pings went out.
async fn round_trips(session: &Session) -> (Vec<Duration>, u32) {
    let mut rtts = Vec::with_capacity(PINGS as usize);
    let mut sent = 0;
    let started = Instant::now();
    let mut tick = tokio::time::interval(PING_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while sent < PINGS && started.elapsed() < PINGS_AT_MOST {
        tick.tick().await;
        let ts = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let Ok(ping) = Envelope::new(types::PING, &Ping { ts }) else { break };
        let at = Instant::now();
        sent += 1;
        match session.request(ping, PING_TIMEOUT).await {
            Ok(reply) if reply.t == types::PONG => rtts.push(at.elapsed()),
            Ok(_) | Err(Error::Timeout) => {}
            // Offline, or not allowed on this path: no point in more.
            Err(_) => break,
        }
    }
    (rtts, sent)
}

/// The median and 95th percentile of `rtts`, in milliseconds; `None` when
/// nothing was answered.
pub(crate) fn rtt_summary(mut rtts: Vec<Duration>) -> Option<(f64, f64)> {
    rtts.sort_unstable();
    let ms: Vec<f64> = rtts.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    Some((percentile(&ms, 50.0)?, percentile(&ms, 95.0)?))
}

/// The nearest-rank `p`th percentile of `sorted` (ascending), `None` when
/// it's empty.
pub(crate) fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (p / 100.0 * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.clamp(1, sorted.len()) - 1])
}

/// Megabits per second for `bytes` in `elapsed`; `None` when nothing moved
/// or no time passed.
pub(crate) fn mbps(bytes: u64, elapsed: Duration) -> Option<f64> {
    let secs = elapsed.as_secs_f64();
    (bytes > 0 && secs > 0.0).then(|| bytes as f64 * 8.0 / secs / 1_000_000.0)
}

/// Opens a link test stream, asks for `ms` of sending, and waits for the
/// other side to agree.
async fn open(session: &Session, op: &str, ms: u32) -> Result<(SendStream, RecvStream)> {
    let (mut send, mut recv) = session.conn.open_bi().await.map_err(crate::error::net)?;
    let header = StreamHeader { svc: diag::SERVICE.into(), op: op.into(), v: diag::VERSION };
    write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    write_frame(&mut send, &Envelope::new(types::DIAG_LINK_ASK, &LinkTestAsk { ms })?.to_cbor()).await?;
    read_envelope(&mut recv).await?.expect(types::OK)?;
    Ok((send, recv))
}

async fn read_envelope(recv: &mut RecvStream) -> Result<Envelope> {
    match tokio::time::timeout(REPLY_TIMEOUT, read_frame(recv)).await {
        Ok(Ok(Some(bytes))) => Ok(Envelope::from_cbor(&bytes)?),
        Ok(Ok(None)) => Err(Error::Offline),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err(Error::Timeout),
    }
}

/// Stops throughput once the connection moves to a relay nobody asked for:
/// the same session can migrate while the test runs. Looks at most every
/// [`PATH_CHECK_EVERY`]; the answering side, which can't tell, has none.
struct PathGuard<'a> {
    session: Option<&'a Session>,
    checked: Instant,
    /// It moved, and throughput stopped.
    tripped: bool,
}

impl<'a> PathGuard<'a> {
    fn new(session: &'a Session, over_relay: bool) -> Self {
        PathGuard { session: (!over_relay).then_some(session), checked: Instant::now(), tripped: false }
    }

    fn none() -> Self {
        PathGuard { session: None, checked: Instant::now(), tripped: false }
    }

    /// Whether to stop now.
    fn moved(&mut self) -> bool {
        let Some(session) = self.session else { return false };
        if self.tripped {
            return true;
        }
        if self.checked.elapsed() >= PATH_CHECK_EVERY {
            self.checked = Instant::now();
            self.tripped = session.carried_by() == ConnectionPath::Relay;
        }
        self.tripped
    }
}

/// This device sends; the other counts what arrived.
async fn upload(session: &Session, guard: &mut PathGuard<'_>) -> Result<Option<f64>> {
    let ms = THROUGHPUT_FOR.as_millis() as u32;
    let (mut send, mut recv) = open(session, diag::OP_SINK, ms).await?;
    let started = Instant::now();
    send_zeros(&mut send, started + THROUGHPUT_FOR, guard).await?;
    send.finish().map_err(crate::error::net)?;
    let done: LinkTestDone = read_envelope(&mut recv).await?.expect_body(types::DIAG_LINK_DONE)?;
    Ok(mbps(done.bytes.min(diag::LINK_TEST_MAX_BYTES), started.elapsed()))
}

/// The other device sends; this one counts.
async fn download(session: &Session, guard: &mut PathGuard<'_>) -> Result<Option<f64>> {
    if guard.moved() {
        return Err(Error::Offline);
    }
    let ms = THROUGHPUT_FOR.as_millis() as u32;
    let (_send, mut recv) = open(session, diag::OP_SOURCE, ms).await?;
    let started = Instant::now();
    let bytes = count_bytes(&mut recv, started + THROUGHPUT_FOR + GRACE, guard).await?;
    Ok(mbps(bytes, started.elapsed()))
}

/// Writes zeros until `until` or the byte cap: how many bytes were written.
/// The receiver's count is the one that matters (some may still be in flight).
/// The stream is reset if `guard` says the connection moved to a relay.
async fn send_zeros(send: &mut SendStream, until: Instant, guard: &mut PathGuard<'_>) -> Result<u64> {
    let mut sent: u64 = 0;
    while sent < diag::LINK_TEST_MAX_BYTES {
        if guard.moved() {
            let _ = send.reset(VarInt::from_u32(STOPPED));
            return Err(Error::Offline);
        }
        let n = ZEROS.len().min((diag::LINK_TEST_MAX_BYTES - sent) as usize);
        match tokio::time::timeout_at(until.into(), send.write_all(&ZEROS[..n])).await {
            Ok(written) => written.map_err(crate::error::net)?,
            Err(_) => break,
        }
        sent += n as u64;
    }
    Ok(sent)
}

/// Reads and drops what arrives until the stream ends or `until`: how many
/// bytes came. A sender going past the byte cap is stopped there, and so is
/// one whose connection `guard` says moved to a relay.
async fn count_bytes(recv: &mut RecvStream, until: Instant, guard: &mut PathGuard<'_>) -> Result<u64> {
    let mut bytes: u64 = 0;
    loop {
        if guard.moved() {
            let _ = recv.stop(VarInt::from_u32(STOPPED));
            return Err(Error::Offline);
        }
        match tokio::time::timeout_at(until.into(), recv.read_chunk(ZEROS.len())).await {
            Ok(Ok(Some(chunk))) => {
                bytes = bytes.saturating_add(chunk.len() as u64);
                if bytes > diag::LINK_TEST_MAX_BYTES {
                    let _ = recv.stop(VarInt::from_u32(STOPPED));
                    return Ok(diag::LINK_TEST_MAX_BYTES);
                }
            }
            Ok(Ok(None)) => return Ok(bytes),
            Ok(Err(e)) => return Err(crate::error::net(e)),
            Err(_) => {
                let _ = recv.stop(VarInt::from_u32(STOPPED));
                return Ok(bytes);
            }
        }
    }
}

// ---- Answering a link test from a paired device ----

/// Marks a link test with `peer` as under way until dropped.
struct Running<'a> {
    shared: &'a Shared,
    peer: DeviceId,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.shared.link_tests.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.peer);
    }
}

/// A link test stream arrived (header already read): `sink` reads and
/// counts, `source` sends.
pub(crate) async fn receive(
    shared: Arc<Shared>,
    peer: DeviceId,
    sink: bool,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let ask = read_envelope(&mut recv)
        .await
        .and_then(|e| e.expect_body::<LinkTestAsk>(types::DIAG_LINK_ASK).map_err(Error::from));
    let ask = match ask {
        Ok(ask) if ask.is_valid() => ask,
        _ => return refuse(send, ErrorCode::BadMessage, "invalid diag.link.ask").await,
    };
    if !shared.we_offer(diag::LINK_TEST) {
        return refuse(send, ErrorCode::Unsupported, "no link test").await;
    }
    if !shared.link_tests.lock().unwrap_or_else(|e| e.into_inner()).insert(peer) {
        return refuse(send, ErrorCode::Busy, "a link test is under way").await;
    }
    let _running = Running { shared: &shared, peer };
    if write_frame(&mut send, &Envelope::empty(types::OK).to_cbor()).await.is_err() {
        return;
    }
    let for_ms = Duration::from_millis(u64::from(ask.ms));
    if sink {
        let Ok(bytes) = count_bytes(&mut recv, Instant::now() + for_ms + GRACE, &mut PathGuard::none()).await
        else {
            return;
        };
        if let Ok(done) = Envelope::new(types::DIAG_LINK_DONE, &LinkTestDone { bytes }) {
            let _ = write_frame(&mut send, &done.to_cbor()).await;
        }
        let _ = send.finish();
    } else {
        // The opener sends nothing more: whatever it does is ignored.
        let _ = recv.stop(VarInt::from_u32(STOPPED));
        if send_zeros(&mut send, Instant::now() + for_ms, &mut PathGuard::none()).await.is_ok() {
            let _ = send.finish();
        }
    }
}

async fn refuse(mut send: SendStream, code: ErrorCode, msg: &str) {
    let _ = write_frame(&mut send, &Envelope::error(code, msg).to_cbor()).await;
    let _ = send.finish();
}

/// Why throughput isn't tested on `path`, if it isn't. `on_this_network`:
/// whether the direct path in use reaches the peer on this network (`None`
/// with none selected).
fn path_skip(
    path: ConnectionPath,
    on_this_network: Option<bool>,
    over_relay: bool,
) -> Option<ThroughputSkipped> {
    match path {
        ConnectionPath::Bluetooth => Some(ThroughputSkipped::Bluetooth),
        ConnectionPath::Relay if !over_relay => Some(ThroughputSkipped::Relay),
        ConnectionPath::Lan if !over_relay && on_this_network == Some(false) => {
            Some(ThroughputSkipped::Internet)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throughput_stays_off_the_internet_unless_asked() {
        assert_eq!(path_skip(ConnectionPath::Lan, Some(true), false), None);
        assert_eq!(path_skip(ConnectionPath::Lan, None, false), None, "no path picked yet");
        assert_eq!(path_skip(ConnectionPath::Lan, Some(false), false), Some(ThroughputSkipped::Internet));
        assert_eq!(path_skip(ConnectionPath::Lan, Some(false), true), None, "asked for");
        assert_eq!(path_skip(ConnectionPath::Relay, None, false), Some(ThroughputSkipped::Relay));
        assert_eq!(path_skip(ConnectionPath::Relay, None, true), None);
        assert_eq!(path_skip(ConnectionPath::Bluetooth, None, true), Some(ThroughputSkipped::Bluetooth));
        assert_eq!(path_skip(ConnectionPath::Usb, None, false), None);
        assert_eq!(path_skip(ConnectionPath::UsbNetwork, Some(false), false), None);
    }

    fn ms(values: &[u64]) -> Vec<Duration> {
        values.iter().map(|&v| Duration::from_micros(v)).collect()
    }

    #[test]
    fn percentiles_by_nearest_rank() {
        let sorted: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!(percentile(&sorted, 50.0), Some(10.0));
        assert_eq!(percentile(&sorted, 95.0), Some(19.0));
        assert_eq!(percentile(&sorted, 100.0), Some(20.0));
        assert_eq!(percentile(&sorted, 0.0), Some(1.0));
        assert_eq!(percentile(&[7.5], 95.0), Some(7.5));
        assert_eq!(percentile(&[], 50.0), None);
    }

    #[test]
    fn round_trips_summarise_in_milliseconds_whatever_the_order() {
        // 1.2 ms most of the time, one slow answer: the median ignores it, p95 sees it.
        let mut rtts = ms(&[1_200; 19]);
        rtts.insert(3, Duration::from_millis(30));
        let (p50, p95) = rtt_summary(rtts).unwrap();
        assert!((p50 - 1.2).abs() < 1e-9, "{p50}");
        assert!((p95 - 1.2).abs() < 1e-9, "one in twenty is the 95th percentile's edge: {p95}");
        let (p50, p95) = rtt_summary(ms(&[9_000, 1_000, 3_000, 2_000])).unwrap();
        assert!((p50 - 2.0).abs() < 1e-9 && (p95 - 9.0).abs() < 1e-9, "{p50} {p95}");
        assert_eq!(rtt_summary(Vec::new()), None, "nothing answered");
    }

    #[test]
    fn throughput_in_megabits() {
        // 125 MB in 2 s is 500 Mbit/s.
        let rate = mbps(125_000_000, Duration::from_secs(2)).unwrap();
        assert!((rate - 500.0).abs() < 1e-9, "{rate}");
        let rate = mbps(diag::LINK_TEST_MAX_BYTES, Duration::from_millis(500)).unwrap();
        assert!((rate - 2147.483648).abs() < 1e-6, "the byte cap reached early still gives a rate: {rate}");
        assert_eq!(mbps(0, Duration::from_secs(2)), None);
        assert_eq!(mbps(1_000, Duration::ZERO), None);
    }
}
