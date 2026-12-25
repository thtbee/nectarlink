// SPDX-License-Identifier: MPL-2.0
//! A phone's stylus as the pen tablet of a PC whose screen it views
//! (`docs/protocol/mirror.md` §4.2): pen reports going out from the phone,
//! and coming in on the PC.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

use bytes::Bytes;
pub use nectarlink_protocol::pen::{PenContact, PenSample, PenTool};
use nectarlink_protocol::{
    DeviceId,
    messages::mirror,
    pen::{self, PenReport, PenSequence},
};

use crate::{Error, NodeEvent, Result, node::Shared, remote::TokenBucket, session::Session};

/// Most pen datagrams a PC takes from one phone each second, and at once. A
/// pen reports a few hundred times a second, each report its own datagram.
const DATAGRAM_RATE_PER_SEC: f64 = 1000.0;
const DATAGRAM_BURST: f64 = 250.0;

/// Pens on their way to PCs, and coming in from phones, by peer.
#[derive(Debug, Default)]
pub(crate) struct Pens {
    outgoing: HashMap<DeviceId, Outgoing>,
    incoming: HashMap<DeviceId, Incoming>,
    /// Numbers each [`Outgoing`], so a repeating task knows its own.
    next_generation: u64,
}

impl Pens {
    pub fn remove_peer(&mut self, peer: &DeviceId) {
        self.outgoing.remove(peer);
        self.incoming.remove(peer);
    }
}

fn lock(pens: &Mutex<Pens>) -> MutexGuard<'_, Pens> {
    pens.lock().unwrap_or_else(|e| e.into_inner())
}

/// What this phone has sent one PC.
#[derive(Debug)]
struct Outgoing {
    /// Which one this is: a task repeating an earlier one, for a PC that
    /// went and came back, stops instead of repeating alongside the new one.
    generation: u64,
    /// The number the next sample gets.
    next_seq: u32,
    /// The samples sent last, oldest first, to send again with new ones.
    recent: VecDeque<PenSample>,
    /// The newest report, to repeat while nothing new comes.
    newest: Bytes,
    sent_at: Instant,
    /// Whether the newest sample has the pen near the screen.
    near: bool,
    /// How many more times to repeat a report of the pen going away.
    away_repeats_left: u8,
    /// Whether a task is repeating the newest report.
    repeating: bool,
}

impl Outgoing {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            next_seq: 0,
            recent: VecDeque::with_capacity(pen::MAX_SAMPLES),
            newest: Bytes::new(),
            sent_at: Instant::now(),
            near: false,
            away_repeats_left: 0,
            repeating: false,
        }
    }

    /// The report for `new` samples (at most [`NEW_PER_REPORT`]), with the
    /// ones sent just before them.
    fn report(&mut self, new: &[PenSample]) -> Bytes {
        for &sample in new {
            if self.recent.len() == pen::MAX_SAMPLES {
                self.recent.pop_front();
            }
            self.recent.push_back(sample);
        }
        let carried = (new.len() + pen::REPEATED_SAMPLES).min(self.recent.len());
        let samples = self.recent.iter().skip(self.recent.len() - carried).copied().collect();
        let new_count = new.len() as u32;
        let seq = self.next_seq.wrapping_add(new_count - 1);
        self.next_seq = self.next_seq.wrapping_add(new_count);
        self.newest = Bytes::from(PenReport { seq, samples }.to_datagram());
        self.newest.clone()
    }

    fn needs_repeating(&self) -> bool {
        self.near || self.away_repeats_left > 0
    }
}

/// New samples in one report, leaving room for the ones it repeats.
const NEW_PER_REPORT: usize = pen::MAX_SAMPLES - pen::REPEATED_SAMPLES;

/// Sends `samples` (oldest first) to `session`'s PC without waiting, each
/// report carrying the few samples sent before it. While the pen stays near
/// the screen, the newest report is repeated so the PC knows it's still there.
pub(crate) fn send(shared: &Arc<Shared>, session: &Arc<Session>, samples: &[PenSample]) -> Result<()> {
    let Some(newest) = samples.last() else {
        return Ok(());
    };
    if !samples.iter().all(PenSample::is_valid) {
        return Err(Error::Protocol("invalid pen sample".into()));
    }
    if !shared.store.peer_has_cap(&session.peer, mirror::PEN)? {
        return Err(Error::Unsupported);
    }
    let (sent, start_repeating) = {
        let mut pens = lock(&shared.pens);
        let Pens { outgoing, next_generation, .. } = &mut *pens;
        let out = outgoing.entry(session.peer).or_insert_with(|| {
            *next_generation += 1;
            Outgoing::new(*next_generation)
        });
        let reports: Vec<Bytes> = samples.chunks(NEW_PER_REPORT).map(|new| out.report(new)).collect();
        // Where the pen is now, even if a report doesn't go: the repeats
        // carry the newest, and stop once the pen is away.
        out.sent_at = Instant::now();
        out.near = newest.is_near();
        out.away_repeats_left = if out.near { 0 } else { pen::AWAY_REPEATS };
        let start = out.needs_repeating() && !out.repeating;
        out.repeating |= start;
        // Sent under the lock, so reports from two callers go in order.
        let sent = reports.into_iter().try_for_each(|report| session.send_datagram(report));
        (sent, start.then_some(out.generation))
    };
    if let Some(generation) = start_repeating {
        spawn_repeats(shared, session.peer, generation);
    }
    sent
}

/// Repeats the newest report to `peer` whenever nothing new went out for
/// [`pen::REPEAT_EVERY`], until the pen is away and that was repeated too, or
/// what was sent to `peer` started over (`generation` is no longer its own).
fn spawn_repeats(shared: &Arc<Shared>, peer: DeviceId, generation: u64) {
    let weak = Arc::downgrade(shared);
    shared.runtime.spawn(async move {
        let mut wait = pen::REPEAT_EVERY;
        loop {
            tokio::time::sleep(wait).await;
            let Some(shared) = weak.upgrade() else { return };
            wait = pen::REPEAT_EVERY;
            let repeat = {
                let mut pens = lock(&shared.pens);
                let Some(out) = pens.outgoing.get_mut(&peer).filter(|out| out.generation == generation)
                else {
                    return;
                };
                if !out.needs_repeating() {
                    out.repeating = false;
                    return;
                }
                let since_sent = out.sent_at.elapsed();
                if since_sent < pen::REPEAT_EVERY {
                    // Due a repeat from when the newest went, not from now.
                    wait = pen::REPEAT_EVERY - since_sent;
                    None
                } else {
                    if !out.near {
                        out.away_repeats_left -= 1;
                    }
                    out.sent_at = Instant::now();
                    Some(out.newest.clone())
                }
            };
            if let Some(report) = repeat
                && let Some(session) = shared.session(&peer)
            {
                let _ = session.send_datagram(report);
            }
        }
    });
}

/// What a PC knows of one phone's pen.
#[derive(Debug)]
struct Incoming {
    sequence: PenSequence,
    limit: TokenBucket,
}

/// Whether this PC takes input from `peer` for its `fresh` pen samples.
/// Asks the user, once, when the input is off and the pen came near: a pen
/// that only went away (the phone saying it has one) asks nothing.
fn takes_input_from(shared: &Shared, peer: &DeviceId, fresh: &[PenSample]) -> bool {
    if shared.toggle_on(peer, crate::remote::TOGGLE) {
        return true;
    }
    if fresh.iter().any(PenSample::is_near) {
        let first_time = shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(*peer);
        if first_time {
            shared.emit(NodeEvent::RemoteInputRequested { device: *peer });
        }
    }
    false
}

/// Hands a pen datagram that came over `session` to the platform: the
/// samples it hasn't had, or none when the phone only repeated itself.
/// Samples are counted even while the input is off, so those refused aren't
/// played once it's on.
pub(crate) fn handle_datagram(shared: &Arc<Shared>, session: &Arc<Session>, bytes: &[u8]) {
    let peer = session.peer;
    // One still coming over a connection that was replaced would number the
    // new one's samples from the old count.
    let current = shared.session(&peer).is_some_and(|current| Arc::ptr_eq(&current, session));
    if !current || !shared.we_offer(mirror::PEN) || !crate::mirror::pc_mirror_allowed(shared, &peer) {
        return;
    }
    // A phone's or tablet's stylus; another PC has none to send.
    if shared.is_desktop(&peer) {
        return;
    }
    let Ok(report) = PenReport::from_datagram(bytes) else {
        return;
    };
    let fresh = {
        let mut pens = lock(&shared.pens);
        let now = Instant::now();
        let incoming = pens.incoming.entry(peer).or_insert_with(|| Incoming {
            sequence: PenSequence::default(),
            limit: TokenBucket::new(DATAGRAM_BURST, DATAGRAM_RATE_PER_SEC, now),
        });
        if !incoming.limit.take(now) {
            return;
        }
        incoming.sequence.fresh(&report).to_vec()
    };
    if !takes_input_from(shared, &peer, &fresh) {
        return;
    }
    shared.platform.mirror_pen(&peer, &fresh);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> PenSample {
        PenSample {
            x,
            y: 0.5,
            contact: PenContact::Hover,
            tool: PenTool::Pen,
            pressure: 0.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            buttons: 0,
            time_us: (x * 1_000_000.0) as u64,
        }
    }

    fn decode(bytes: &Bytes) -> PenReport {
        PenReport::from_datagram(bytes).unwrap()
    }

    #[test]
    fn reports_carry_the_samples_before_them() {
        let mut out = Outgoing::new(1);
        let first = decode(&out.report(&[at(0.1)]));
        assert_eq!(first.seq, 0);
        assert_eq!(first.samples, [at(0.1)]);

        let second = decode(&out.report(&[at(0.2), at(0.3)]));
        assert_eq!(second.seq, 2);
        assert_eq!(second.samples, [at(0.1), at(0.2), at(0.3)]);

        for x in [0.4, 0.5, 0.6] {
            out.report(&[at(x)]);
        }
        let steady = decode(&out.report(&[at(0.7)]));
        assert_eq!(steady.seq, 6);
        assert_eq!(steady.samples, [at(0.4), at(0.5), at(0.6), at(0.7)]);

        let burst: Vec<PenSample> = (0..NEW_PER_REPORT).map(|i| at(i as f32 / 10.0)).collect();
        let full = decode(&out.report(&burst));
        assert_eq!(full.samples.len(), pen::MAX_SAMPLES);
        assert_eq!(full.seq, 6 + NEW_PER_REPORT as u32);
    }

    #[test]
    fn a_receiver_gets_every_sample_once_even_with_one_report_lost() {
        let mut out = Outgoing::new(1);
        let mut sequence = PenSequence::default();
        let mut got = Vec::new();
        for (i, x) in [0.1, 0.2, 0.3, 0.4, 0.5].into_iter().enumerate() {
            let report = decode(&out.report(&[at(x)]));
            if i == 2 {
                continue;
            }
            got.extend(sequence.fresh(&report).iter().map(|s| s.x));
        }
        assert_eq!(got, [0.1, 0.2, 0.3, 0.4, 0.5]);
    }
}
