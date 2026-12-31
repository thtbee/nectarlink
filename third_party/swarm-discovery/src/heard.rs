//! What a packet says about others on the network, and who is known from it
//! (NectarLink patch, see NECTARLINK.md).

use crate::Peer;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Most DNS-SD entries kept. Anything on the network can announce any number of names.
pub const MAX_DNS_SD: usize = 256;

/// Most DNS-SD entries taken from one packet. A device announces one.
pub const MAX_DNS_SD_PER_PACKET: usize = 8;

/// Most members of a swarm kept, for the same reason. Those who are known stay. Of anyone
/// else is told each time they're heard, though nobody notices when they're gone.
pub const MAX_SWARM: usize = 4096;

/// The longest a DNS-SD entry is kept without being heard again: what Bonjour gives a
/// device's own records.
pub const MAX_LIFETIME: Duration = Duration::from_secs(120);

/// What one packet says.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    /// Members of the swarm: they take turns answering, and how many there are sets the pace.
    pub swarm: BTreeMap<String, Peer>,
    /// Entries of a system's own DNS-SD service (Bonjour, Avahi). Each of them answers
    /// every query and knows nothing of turns.
    pub dns_sd: Vec<DnsSd>,
}

/// One entry of a system's own DNS-SD service.
#[derive(Clone, Debug)]
pub struct DnsSd {
    pub id: String,
    /// Where it is and how long that holds, or `None` when it said goodbye.
    pub entry: Option<(Peer, Duration)>,
}

/// Everyone heard and not yet gone.
#[derive(Debug, Default)]
pub struct Known {
    swarm: BTreeMap<String, Peer>,
    /// Until when each holds.
    dns_sd: BTreeMap<String, Instant>,
}

impl Known {
    /// How many members the swarm has, which sets everyone's pace. DNS-SD entries don't
    /// count: they'd make the swarm ask and answer less often without taking part in it.
    pub fn swarm_size(&self) -> usize {
        self.swarm.len()
    }

    pub fn is_empty(&self) -> bool {
        self.swarm.is_empty() && self.dns_sd.is_empty()
    }

    /// Takes in a packet and tells `callback` what it says.
    pub fn heard(&mut self, heard: Heard, now: Instant, callback: &mut dyn FnMut(&str, &Peer)) {
        for (id, peer) in heard.swarm {
            callback(&id, &peer);
            if self.swarm.len() < MAX_SWARM || self.swarm.contains_key(&id) {
                self.swarm.insert(id, peer);
            }
        }
        for DnsSd { id, entry } in heard.dns_sd {
            let Some((peer, lifetime)) = entry else {
                self.left(&id, callback);
                continue;
            };
            if !self.dns_sd.contains_key(&id) && self.dns_sd.len() >= MAX_DNS_SD {
                let next = self.dns_sd.iter().min_by_key(|(_, until)| **until);
                if let Some(next) = next.map(|(id, _)| id.clone()) {
                    self.left(&next, callback);
                }
            }
            callback(&id, &peer);
            self.dns_sd.insert(id, now + lifetime.min(MAX_LIFETIME));
        }
    }

    fn left(&mut self, id: &str, callback: &mut dyn FnMut(&str, &Peer)) {
        if self.dns_sd.remove(id).is_some() && !self.swarm.contains_key(id) {
            callback(id, &expired(Instant::now()));
        }
    }

    /// Lets go of whoever wasn't heard for too long, for a swarm with cadence `tau` and
    /// response rate `phi`.
    pub fn collect(
        &mut self,
        now: Instant,
        tau: Duration,
        phi: f32,
        callback: &mut dyn FnMut(&str, &Peer),
    ) {
        let over: Vec<String> = self
            .dns_sd
            .iter()
            .filter(|(_, until)| **until <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in over {
            self.left(&id, callback);
        }
        if self.swarm.is_empty() {
            return;
        }
        // we send min(swarmsize, ceil(tau * phi)) per cadence
        let expected_frequency =
            (tau.as_secs_f32() * phi).ceil().min(self.swarm.len() as f32) / tau.as_secs_f32();
        let frequency_per_peer = expected_frequency / self.swarm.len() as f32;
        // take per-peer cadence times three to account for jitter
        let per_peer_grace_period = Duration::from_secs_f32(3.0 / frequency_per_peer);
        self.swarm.retain(|peer_id, peer| {
            let age = now
                .checked_duration_since(peer.last_seen)
                .unwrap_or_default();
            let keep = age < per_peer_grace_period;
            if !keep {
                callback(peer_id, &expired(peer.last_seen));
            }
            keep
        });
    }
}

fn expired(last_seen: Instant) -> Peer {
    Peer {
        last_seen,
        addrs: vec![],
        txt: Default::default(),
    }
}
