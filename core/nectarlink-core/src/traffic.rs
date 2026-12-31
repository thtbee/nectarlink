// SPDX-License-Identifier: MPL-2.0
//! What each connection carries on its control stream, by message type, and
//! a guard against the same state being sent over and over.
//!
//! A device that streamed something at idle (a report of ~600 kbps going one
//! way for as long as a third device stayed connected) left nothing in the
//! log to say what it was. Each session now counts messages and bytes by
//! type both ways, and once a minute logs what moved: at debug level (the
//! detailed log) whenever anything did, and at info level when it was a lot.
//! Only message types and counts go in the log, never what a message says.
//!
//! The guard is for full-state messages (a phone's players, its quick
//! settings, its wallpaper, a whole notification list): each replaces what
//! the other side had, so the same one again, on the same session, changes
//! nothing. Two devices that kept answering each other with them would
//! otherwise run at the speed of the link. A copy identical to one sent
//! [`REPEAT_LIMIT`] times in the last [`REPEAT_WINDOW`] is left out, and that
//! is logged.

use std::{
    collections::{HashMap, VecDeque},
    hash::{Hash, Hasher},
    sync::Mutex,
    time::{Duration, Instant},
};

use nectarlink_protocol::messages::{proximity, types};

/// How often each session logs what it carried.
pub(crate) const REPORT_EVERY: Duration = Duration::from_secs(60);

/// Bytes either way on the control stream in one [`REPORT_EVERY`] that make
/// the minute's summary an info line rather than a debug one: about 140 kbps,
/// far above what an idle link carries, below what a runaway loop does.
pub(crate) const BUSY_BYTES: u64 = 1024 * 1024;

/// How many times the same full-state message may go out on one session
/// within [`REPEAT_WINDOW`] before more copies are left out.
pub(crate) const REPEAT_LIMIT: usize = 4;
pub(crate) const REPEAT_WINDOW: Duration = Duration::from_secs(10);

/// Counted for each stream either side opens on the connection (mirroring,
/// sound, files): how many, not their bytes, which the connection's own
/// totals in the summary take in.
pub(crate) const STREAM: &str = "stream";
/// Counted for QUIC datagrams (live sound, remote input), with their bytes.
pub(crate) const DATAGRAM: &str = "datagram";

/// Distinct message types counted per session; any more count as [`OTHER`].
const MAX_KINDS: usize = 96;
/// The name counted for a type that isn't a plain protocol name, or past [`MAX_KINDS`].
const OTHER: &str = "other";
/// The longest type name counted as itself.
const MAX_KIND_LEN: usize = 48;
/// Types logged with each summary, busiest first, one line each.
const TOP_KINDS: usize = 6;

/// Full-state messages: each replaces what the other side had of it, so an
/// identical one sent again on the same session changes nothing there.
/// Requests and replies are never among them.
const FULL_STATE: &[&str] = &[
    types::MEDIA_STATE,
    types::NOTIFY_SNAPSHOT,
    types::NOTIFY_HOLD,
    types::NOTIFY_HIDE,
    types::PHONE_TOGGLES,
    types::WALLPAPER_IMAGE,
    types::HELLO_UPDATE,
    types::EVENT_BATTERY,
    types::BRIDGE_STATE,
    types::DECK_LAYOUT,
    types::DECK_STATE,
    proximity::STATE,
    proximity::BEACON_STATE,
    proximity::WATCH,
];

/// Messages and bytes of one type, each way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KindTraffic {
    /// The message type (the envelope's `t`), or `other`.
    pub kind: String,
    pub sent: u64,
    pub sent_bytes: u64,
    pub received: u64,
    pub received_bytes: u64,
}

impl KindTraffic {
    fn bytes(&self) -> u64 {
        self.sent_bytes.saturating_add(self.received_bytes)
    }
}

/// One session's counts: since it started, and since the last summary.
#[derive(Default)]
pub(crate) struct Traffic {
    inner: Mutex<Counts>,
}

#[derive(Default)]
struct Counts {
    total: HashMap<String, KindTraffic>,
    minute: HashMap<String, KindTraffic>,
}

/// `t` as it's counted: a protocol name as is, anything else (a peer can send
/// any string) as [`OTHER`], so a log line holds nothing but type names.
fn counted_kind<'a>(t: &'a str, known: &HashMap<String, KindTraffic>) -> &'a str {
    let plain = !t.is_empty()
        && t.len() <= MAX_KIND_LEN
        && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'));
    if plain && (known.contains_key(t) || known.len() < MAX_KINDS) { t } else { OTHER }
}

fn add(map: &mut HashMap<String, KindTraffic>, kind: &str, sent: bool, bytes: usize) {
    let entry = map
        .entry(kind.to_owned())
        .or_insert_with(|| KindTraffic { kind: kind.to_owned(), ..Default::default() });
    let bytes = bytes as u64;
    if sent {
        entry.sent += 1;
        entry.sent_bytes = entry.sent_bytes.saturating_add(bytes);
    } else {
        entry.received += 1;
        entry.received_bytes = entry.received_bytes.saturating_add(bytes);
    }
}

impl Traffic {
    fn lock(&self) -> std::sync::MutexGuard<'_, Counts> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A message of type `t` that went out, `bytes` long on the wire.
    pub(crate) fn sent(&self, t: &str, bytes: usize) {
        self.record(t, true, bytes);
    }

    /// A message of type `t` that came in, `bytes` long on the wire.
    pub(crate) fn received(&self, t: &str, bytes: usize) {
        self.record(t, false, bytes);
    }

    fn record(&self, t: &str, sent: bool, bytes: usize) {
        let mut counts = self.lock();
        let kind = counted_kind(t, &counts.total).to_owned();
        add(&mut counts.total, &kind, sent, bytes);
        add(&mut counts.minute, &kind, sent, bytes);
    }

    /// Everything counted since the session started, busiest first.
    pub(crate) fn totals(&self) -> Vec<KindTraffic> {
        busiest(self.lock().total.values().cloned().collect())
    }

    /// What was counted since the last call, busiest first; starts the next count.
    pub(crate) fn take_minute(&self) -> Vec<KindTraffic> {
        busiest(std::mem::take(&mut self.lock().minute).into_values().collect())
    }
}

fn busiest(mut kinds: Vec<KindTraffic>) -> Vec<KindTraffic> {
    kinds.sort_by(|a, b| b.bytes().cmp(&a.bytes()).then_with(|| a.kind.cmp(&b.kind)));
    kinds
}

/// One minute's control-stream bytes, sent and received, and the busiest
/// types to log one line each for (a type in the `t` field and counts only,
/// which the activity log writes as they are).
pub(crate) fn summary(kinds: &[KindTraffic]) -> (u64, u64, &[KindTraffic]) {
    let sent: u64 = kinds.iter().map(|k| k.sent_bytes).sum();
    let received: u64 = kinds.iter().map(|k| k.received_bytes).sum();
    (sent, received, &kinds[..kinds.len().min(TOP_KINDS)])
}

/// Whether any of a minute's byte counts (control stream or whole connection,
/// either way) is worth an info line.
pub(crate) fn is_busy(bytes: &[u64]) -> bool {
    bytes.iter().any(|b| *b >= BUSY_BYTES)
}

/// Leaves out a full-state message sent too often unchanged (see the module
/// docs). One per session, used by its writer only.
#[derive(Default)]
pub(crate) struct RepeatGuard {
    /// When each recent full-state message went out, by type and fingerprint.
    sent: HashMap<(&'static str, u64), VecDeque<Instant>>,
    /// Types already logged as left out in the current window.
    warned: HashMap<&'static str, Instant>,
}

impl RepeatGuard {
    /// Whether the message of type `t` (a request or reply when `rpc`) whose
    /// encoded frame is `frame` should go out now.
    pub(crate) fn allow(&mut self, t: &str, rpc: bool, frame: &[u8], now: Instant) -> bool {
        if rpc {
            return true;
        }
        let Some(kind) = FULL_STATE.iter().copied().find(|k| *k == t) else { return true };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        frame.hash(&mut hasher);
        let key = (kind, hasher.finish());
        // Forget what's out of the window, so the map stays small.
        self.sent.retain(|_, times| {
            while times.front().is_some_and(|at| now.saturating_duration_since(*at) >= REPEAT_WINDOW) {
                times.pop_front();
            }
            !times.is_empty()
        });
        let times = self.sent.entry(key).or_default();
        if times.len() >= REPEAT_LIMIT {
            let warn =
                self.warned.get(kind).is_none_or(|at| now.saturating_duration_since(*at) >= REPEAT_WINDOW);
            if warn {
                self.warned.insert(kind, now);
                tracing::warn!(
                    t = kind,
                    limit = REPEAT_LIMIT,
                    window_s = REPEAT_WINDOW.as_secs(),
                    "the same state kept going out unchanged; leaving out copies"
                );
            }
            return false;
        }
        times.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_go_by_type_and_way() {
        let traffic = Traffic::default();
        traffic.sent(types::MEDIA_STATE, 100);
        traffic.sent(types::MEDIA_STATE, 50);
        traffic.received(types::MEDIA_STATE, 7);
        traffic.received(types::PING, 3);
        let totals = traffic.totals();
        assert_eq!(
            totals[0],
            KindTraffic {
                kind: types::MEDIA_STATE.into(),
                sent: 2,
                sent_bytes: 150,
                received: 1,
                received_bytes: 7
            }
        );
        assert_eq!(totals[1].kind, types::PING);
        // The minute's count starts again; the totals don't.
        assert_eq!(traffic.take_minute().len(), 2);
        assert!(traffic.take_minute().is_empty());
        assert_eq!(traffic.totals().len(), 2);
    }

    #[test]
    fn a_type_that_is_not_a_plain_name_counts_as_other() {
        let traffic = Traffic::default();
        traffic.received("Someone's name", 10);
        traffic.received(&"a".repeat(MAX_KIND_LEN + 1), 10);
        traffic.received("", 10);
        let totals = traffic.totals();
        assert_eq!(totals.len(), 1);
        assert_eq!(totals[0].kind, OTHER);
        assert_eq!(totals[0].received, 3);
    }

    #[test]
    fn past_the_most_types_the_rest_count_as_other() {
        let traffic = Traffic::default();
        for i in 0..MAX_KINDS + 10 {
            traffic.received(&format!("t{i}"), 1);
        }
        let totals = traffic.totals();
        assert_eq!(totals.len(), MAX_KINDS + 1);
        assert_eq!(totals.iter().find(|k| k.kind == OTHER).map(|k| k.received), Some(10));
        // A type already counted still counts as itself.
        traffic.received("t0", 1);
        assert_eq!(traffic.totals().iter().find(|k| k.kind == "t0").map(|k| k.received), Some(2));
    }

    #[test]
    fn a_summary_adds_up_the_bytes_and_names_the_busiest_types_only() {
        assert_eq!(summary(&[]), (0, 0, &[][..]));
        let kinds: Vec<KindTraffic> = (0..TOP_KINDS + 3)
            .map(|i| KindTraffic {
                kind: format!("t{i}"),
                sent: 1,
                sent_bytes: 10,
                received: 1,
                received_bytes: 5,
            })
            .collect();
        let (sent, received, top) = summary(&kinds);
        assert_eq!((sent, received), (10 * kinds.len() as u64, 5 * kinds.len() as u64));
        assert_eq!(top, &kinds[..TOP_KINDS]);
        assert!(!is_busy(&[20, 0, 4096, 4096]));
        // The control stream, or the connection as a whole (a stream left running).
        assert!(is_busy(&[BUSY_BYTES, 0, 0, 0]));
        assert!(is_busy(&[0, 0, 0, BUSY_BYTES]));
    }

    #[test]
    fn the_same_state_goes_a_few_times_and_then_is_left_out_until_the_window_passes() {
        let mut guard = RepeatGuard::default();
        let t0 = Instant::now();
        for i in 0..REPEAT_LIMIT {
            assert!(guard.allow(types::PHONE_TOGGLES, false, b"same", t0 + Duration::from_millis(i as u64)));
        }
        assert!(!guard.allow(types::PHONE_TOGGLES, false, b"same", t0 + Duration::from_millis(50)));
        // Something else, or the same type with a different body, still goes.
        assert!(guard.allow(types::PHONE_TOGGLES, false, b"changed", t0 + Duration::from_millis(60)));
        assert!(guard.allow(types::MEDIA_STATE, false, b"same", t0 + Duration::from_millis(60)));
        // Once the first copies are out of the window, it goes again.
        assert!(guard.allow(
            types::PHONE_TOGGLES,
            false,
            b"same",
            t0 + REPEAT_WINDOW + Duration::from_millis(1)
        ));
    }

    #[test]
    fn two_states_that_take_turns_are_each_held_to_the_limit() {
        let mut guard = RepeatGuard::default();
        let t0 = Instant::now();
        let mut sent = 0;
        for i in 0..100u64 {
            let body: &[u8] = if i % 2 == 0 { b"on" } else { b"off" };
            if guard.allow(types::PHONE_TOGGLES, false, body, t0 + Duration::from_millis(i)) {
                sent += 1;
            }
        }
        assert_eq!(sent, 2 * REPEAT_LIMIT);
    }

    #[test]
    fn requests_replies_and_other_types_are_never_held() {
        let mut guard = RepeatGuard::default();
        let t0 = Instant::now();
        for _ in 0..50 {
            assert!(guard.allow(types::PHONE_TOGGLES, true, b"same", t0));
            assert!(guard.allow(types::NOTIFY_POSTED, false, b"same", t0));
            assert!(guard.allow(types::PING, false, b"same", t0));
        }
    }
}
