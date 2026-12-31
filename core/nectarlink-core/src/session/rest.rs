// SPDX-License-Identifier: MPL-2.0
//! A link that rests (docs/protocol/v0.md §7.1.1, #1729).
//!
//! QUIC's keep-alive, every 5 s, is a packet to the phone each time, and each wakes a phone
//! that sleeps: over 700 an hour on a link nobody uses. While a phone's screen is off
//! and nothing runs over the link, both ends keep it with a packet every 50 s instead. What
//! either side sends still goes out at once, and an answer that stays out is noticed as fast
//! as on any link ([`super::streams`]). Only a phone that leaves without a word shows as
//! connected for longer, up to about 70 s.
//!
//! The phone says when its screen goes off and comes on (`link.rest`), to a peer whose hello
//! offered it. Each end then decides for itself when its side rests, and needs no agreement
//! on that: a side's own keep-alive comes well before its own limit for silence, so it
//! never gives up a link only because the other side is quieter than it is.
//!
//! So a side that has to know soon when the other is gone just doesn't rest: a PC with
//! something that waits for that ([`crate::Node::set_waits_for_disconnect`]), and a phone
//! that keeps its notifications quiet because its user is at the PC.

use super::*;
use iroh::endpoint::{ConnectionStats, PathRest};

/// How often the device whose screen is on sends a packet over a resting link. Under a minute,
/// after which some firewalls forget a silent UDP flow.
pub(crate) const REST_KEEP_ALIVE: Duration = Duration::from_secs(50);
/// The same for the phone that sleeps: later, so the other side's packet always comes first.
/// Its own would wake it a second time for the answer.
pub(crate) const REST_KEEP_ALIVE_ASLEEP: Duration = Duration::from_secs(75);
/// How long a resting path may be silent. Two of the slower keep-alives fit in it.
pub(crate) const REST_IDLE: Duration = Duration::from_secs(180);
/// How long telling the peer about the screen may take.
const TELL_WITHIN: Duration = Duration::from_secs(4);
const _: () = assert!(REST_KEEP_ALIVE.as_secs() < REST_KEEP_ALIVE_ASLEEP.as_secs());
const _: () = assert!(2 * REST_KEEP_ALIVE_ASLEEP.as_secs() < REST_IDLE.as_secs());

/// The most packets, both ways, in one look ([`EVIDENCE_WINDOW`]) at a link nothing runs
/// over: a few keep-alives and small messages. A transfer, sound or a picture has hundreds.
const QUIET_PACKETS: u64 = 20;
/// How long an active link must be quiet before `warm_link` sends a ping.
const WARM_QUIET: Duration = Duration::from_secs(15);
/// Minimum quiet period on a resting link before `warm_link` sends another ping,
/// so lingering near a taskbar does not repeatedly wake a sleeping peer.
const WARM_RESTING_QUIET: Duration = Duration::from_secs(10);

pub(crate) fn should_warm(resting: bool, quiet_for: Duration) -> bool {
    let threshold = if resting { WARM_RESTING_QUIET } else { WARM_QUIET };
    quiet_for >= threshold
}

/// Whether and why a session's link rests.
#[derive(Default)]
pub(crate) struct Rest {
    /// The peer's hello on this connection offered `link.rest`, so its QUIC limits allow it.
    offered: bool,
    /// What this device last told the peer: its screen is off.
    told_off: AtomicBool,
    /// The peer's screen is off, as it last said.
    peer_off: AtomicBool,
    /// This side of the link rests now.
    on: AtomicBool,
    /// Phone side: the PC shows this phone's notifications for it (`pc_active`), so they
    /// make no sound here. If the PC is gone, the phone has to notice soon.
    quieted: AtomicBool,
    /// One of these changed, or what [`Shared::waits_for_disconnect`] says: the heartbeat
    /// looks at once.
    changed: tokio::sync::Notify,
}

impl Rest {
    pub(super) fn new(offered: bool) -> Self {
        Rest { offered, ..Default::default() }
    }

    /// Whether a screen is off on either end, as far as they told each other.
    fn screen_off(&self) -> bool {
        self.offered && (self.told_off.load(Ordering::Relaxed) || self.peer_off.load(Ordering::Relaxed))
    }
}

/// What a connection carried so far.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Carried {
    sent: u64,
    received: u64,
    /// What went out that the other side answers: all but acknowledgements.
    asked: u64,
}

impl Carried {
    pub(super) fn of(session: &Session) -> Self {
        Self::from_stats(&session.conn.stats())
    }

    fn from_stats(stats: &ConnectionStats) -> Self {
        // Anything else that gets lost is followed by a probe with one of these.
        let frames = &stats.frame_tx;
        Carried {
            sent: stats.udp_tx.datagrams,
            received: stats.udp_rx.datagrams,
            asked: frames.ping + frames.immediate_ack + frames.stream + frames.datagram,
        }
    }

    pub(super) fn heard_since(self, before: Carried) -> bool {
        self.received > before.received
    }

    /// Whether an answer is due. An acknowledgement gets none. A phone just awake answers a ping
    /// after its own acknowledgement of it, and counting this side's of that answer had the
    /// PC ask again 14 s later, several times over (#1729).
    pub(super) fn asked_since(self, before: Carried) -> bool {
        self.asked > before.asked
    }

    /// Few enough packets since `before` that nothing runs over the link.
    pub(super) fn quiet_since(self, before: Carried) -> bool {
        let packets = self
            .sent
            .saturating_sub(before.sent)
            .saturating_add(self.received.saturating_sub(before.received));
        packets <= QUIET_PACKETS
    }
}

/// What a look without a packet from the peer means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Silence {
    /// Nothing was asked either: a resting link.
    Expected,
    /// Something that gets an answer was sent, maybe only just now: it has until the next look.
    Waiting,
    /// Ask with a ping.
    Probe,
}

/// `asked` since the last look, and whether that one was already [`Silence::Waiting`].
pub(super) fn silence(resting: bool, asked: bool, waiting: bool) -> Silence {
    match (resting, asked, waiting) {
        (false, ..) | (true, _, true) => Silence::Probe,
        (true, true, false) => Silence::Waiting,
        (true, false, false) => Silence::Expected,
    }
}

impl Session {
    /// This device's screen went on or off, which the heartbeat tells the peer, or what
    /// keeps the link lively changed.
    pub(crate) fn look_at_rest(&self) {
        self.rest.changed.notify_one();
    }

    /// The PC took over this phone's notification sounds (`pc_active`), or gave them back.
    pub(crate) fn set_quieted(&self, on: bool) {
        self.rest.quieted.store(on, Ordering::Relaxed);
        self.rest.changed.notify_one();
    }

    pub(crate) fn is_quieted(&self) -> bool {
        self.rest.quieted.load(Ordering::Relaxed)
    }

    /// The peer said whether its screen is off (`link.rest`).
    pub(super) fn peer_screen(&self, off: bool) {
        self.rest.peer_off.store(off, Ordering::Relaxed);
        self.rest.changed.notify_one();
    }

    pub(super) async fn rest_changed(&self) {
        self.rest.changed.notified().await;
    }

    /// Tells the peer about this device's screen, if that's news and it can use it.
    pub(super) async fn tell_screen(&self, shared: &Shared) {
        let off = !shared.screen_interactive();
        if !self.rest.offered || self.rest.told_off.load(Ordering::Relaxed) == off {
            return;
        }
        let Ok(env) = Envelope::new(types::LINK_REST, &LinkRest { screen_off: off }) else { return };
        // Not for long: the heartbeat waits for this. The next look tries again.
        if let Ok(Ok(())) = tokio::time::timeout(TELL_WITHIN, self.send(env)).await {
            self.rest.told_off.store(off, Ordering::Relaxed);
        }
    }

    /// Whether this side may rest once the link is quiet.
    pub(super) fn may_rest(&self, shared: &Shared) -> bool {
        self.rest.screen_off()
            && !self.rest.quieted.load(Ordering::Relaxed)
            && !shared.waits_for_disconnect(&self.peer)
    }

    pub(crate) fn is_resting(&self) -> bool {
        self.rest.on.load(Ordering::Relaxed)
    }

    /// Whether a pre-warm ping is worthwhile before a pointer handoff.
    pub(crate) fn needs_warm(&self) -> bool {
        should_warm(self.is_resting(), self.quiet_for())
    }

    /// Rests this side of the link, or ends that, by what the last look found (`quiet`).
    /// Only on the local network: a cable charges the phone, Bluetooth has its own ways to
    /// save, and a router on the way to the internet forgets a link this quiet.
    pub(super) fn settle_rest(&self, shared: &Shared, quiet: bool) {
        let rest = quiet
            && self.may_rest(shared)
            && self.path() == ConnectionPath::Lan
            && !shared.has_stream_with(&self.peer);
        self.set_rest(rest);
    }

    /// Returns whether that changed anything.
    pub(super) fn set_rest(&self, on: bool) -> bool {
        if self.rest.on.swap(on, Ordering::Relaxed) == on {
            return false;
        }
        let asleep = self.rest.told_off.load(Ordering::Relaxed);
        self.conn.set_rest(on.then_some(PathRest {
            keep_alive: if asleep { REST_KEEP_ALIVE_ASLEEP } else { REST_KEEP_ALIVE },
            max_idle: REST_IDLE,
        }));
        tracing::debug!(peer = %self.peer.short(), on, "the link rests");
        true
    }
}

impl Shared {
    /// Whether a screen, camera, microphone or call's sound runs between this device and
    /// `peer`, also while its picture stands still and sends nothing. Only streams that are
    /// open: a mirroring that was asked for may never open one, and nothing tells when it
    /// doesn't.
    fn has_stream_with(&self, peer: &DeviceId) -> bool {
        fn any<T>(set: &Mutex<T>, found: impl FnOnce(&T) -> bool) -> bool {
            found(&set.lock().unwrap_or_else(|e| e.into_inner()))
        }
        any(&self.mirror_sends, |s| s.contains_key(peer))
            || any(&self.mirror_stops, |s| s.keys().any(|(from, ..)| from == peer))
            || any(&self.webcam_stops, |s| s.contains_key(peer))
            || any(&self.mic_stops, |s| s.contains_key(peer))
            || any(&self.call_audio_stops, |s| s.contains_key(peer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resting_link_is_probed_only_when_an_answer_stays_out() {
        // As ever while it doesn't rest: a silent look is probed.
        assert_eq!(silence(false, false, false), Silence::Probe);
        assert_eq!(silence(false, true, false), Silence::Probe);
        // Resting: silence is expected until something goes out, and then has one more look.
        assert_eq!(silence(true, false, false), Silence::Expected);
        assert_eq!(silence(true, true, false), Silence::Waiting);
        assert_eq!(silence(true, false, true), Silence::Probe);
        assert_eq!(silence(true, true, true), Silence::Probe);
    }

    /// The connection of a version before 0.1.8 ends after 15 s of silence, so it never rests.
    #[test]
    fn a_peer_that_didnt_offer_it_never_rests() {
        for (offered, rests) in [(false, false), (true, true)] {
            let rest = Rest::new(offered);
            assert!(!rest.screen_off());
            rest.peer_off.store(true, Ordering::Relaxed);
            assert_eq!(rest.screen_off(), rests);
        }
    }

    #[test]
    fn keep_alives_and_a_message_are_quiet_and_a_stream_is_not() {
        let at = |sent, received| Carried { sent, received, asked: 0 };
        let before = at(1000, 5000);
        assert!(at(1000, 5000).quiet_since(before));
        assert!(at(1006, 5006).quiet_since(before));
        // Sound: 50 packets a second.
        assert!(!at(1000, 5350).quiet_since(before));
        assert!(!at(1350, 5020).quiet_since(before));
        assert!(at(1000, 5001).heard_since(before) && !at(1001, 5000).heard_since(before));
    }

    /// The phone's answer to a ping came in, and all that goes out after is this side's
    /// acknowledgement of it: nothing to wait for, or it would ping again (#1729).
    #[test]
    fn an_acknowledgement_waits_for_no_answer() {
        let mut stats = ConnectionStats::default();
        let answered = Carried::from_stats(&stats);
        stats.udp_tx.datagrams += 1;
        stats.frame_tx.path_acks += 1;
        let acknowledged = Carried::from_stats(&stats);
        assert_eq!(silence(true, acknowledged.asked_since(answered), false), Silence::Expected);

        // A keep-alive and a message do get one.
        stats.frame_tx.ping += 1;
        let pinged = Carried::from_stats(&stats);
        assert_eq!(silence(true, pinged.asked_since(acknowledged), false), Silence::Waiting);
        stats.frame_tx.stream += 1;
        let told = Carried::from_stats(&stats);
        assert_eq!(silence(true, told.asked_since(pinged), false), Silence::Waiting);
    }

    #[test]
    fn warm_link_pings_only_when_resting_or_quiet() {
        assert!(!should_warm(false, Duration::ZERO));
        assert!(!should_warm(false, Duration::from_secs(14)));
        assert!(should_warm(false, Duration::from_secs(15)));
        assert!(!should_warm(true, Duration::from_secs(9)));
        assert!(should_warm(true, Duration::from_secs(10)));
    }
}
