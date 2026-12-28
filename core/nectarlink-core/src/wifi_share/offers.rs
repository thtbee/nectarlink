// SPDX-License-Identifier: MPL-2.0
//! The Wi-Fi networks on their way between this device and its peers, in memory only, and
//! how many a device may offer.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

use nectarlink_protocol::DeviceId;
use zeroize::Zeroizing;

use super::{WifiOfferId, WifiOffered};

/// How many offers one device may make here within [`OFFERS_WITHIN`].
const MAX_OFFERS: usize = 5;
const OFFERS_WITHIN: Duration = Duration::from_secs(10 * 60);
/// After this many offers in a row that nobody here agreed to, a device can't offer for
/// [`QUIET_FOR`].
const MAX_REFUSED: u32 = 3;
const QUIET_FOR: Duration = Duration::from_secs(60 * 60);

type Key = Option<Zeroizing<String>>;

/// An offer this device made.
pub(super) struct Going {
    pub id: WifiOfferId,
    /// The connection it was made on, the only one that may fetch the password.
    session: usize,
    /// Until it's fetched. The inner one is none for a network without a password.
    key: Option<Key>,
    until: Instant,
}

impl Going {
    pub fn new(id: WifiOfferId, session: usize, key: Key, until: Instant) -> Self {
        Going { id, session, key: Some(key), until }
    }

    /// Whether the other device fetched the password.
    pub fn given(&self) -> bool {
        self.key.is_none()
    }
}

/// An offer another device made here.
pub(super) struct Here {
    offered: WifiOffered,
    session: usize,
    accepted: bool,
    until: Instant,
}

impl Here {
    pub fn new(offered: WifiOffered, session: usize, until: Instant) -> Self {
        Here { offered, session, accepted: false, until }
    }
}

#[derive(Default)]
struct Limit {
    offers: VecDeque<Instant>,
    /// Every ID it used. At five offers in ten minutes there are never many.
    used: HashSet<[u8; 16]>,
    refused: u32,
    quiet_until: Option<Instant>,
}

impl Limit {
    /// An offer ended without a yes: a no, taken back, too old, or cut off.
    fn no(&mut self, now: Instant) {
        self.refused += 1;
        if self.refused >= MAX_REFUSED {
            self.refused = 0;
            self.quiet_until = Some(now + QUIET_FOR);
        }
    }
}

/// At most one offer is open between this device and each other one, whoever made it.
#[derive(Default)]
pub(crate) struct Offers {
    going: HashMap<DeviceId, Going>,
    here: HashMap<DeviceId, Here>,
    limits: HashMap<DeviceId, Limit>,
}

impl Offers {
    fn is_open(&mut self, peer: &DeviceId, now: Instant) -> bool {
        self.going.retain(|_, g| now < g.until);
        let limits = &mut self.limits;
        self.here.retain(|peer, here| {
            let open = now < here.until;
            if !open && !here.accepted {
                limits.entry(*peer).or_default().no(now);
            }
            open
        });
        self.going.contains_key(peer) || self.here.contains_key(peer)
    }

    /// Keeps an offer made here; false while another one is open.
    pub(super) fn send(&mut self, peer: DeviceId, going: Going, now: Instant) -> bool {
        if self.is_open(&peer, now) {
            return false;
        }
        self.going.insert(peer, going);
        true
    }

    /// The password of offer `id`, the first time `peer` asks for it over the connection it
    /// was offered on.
    pub(super) fn give(
        &mut self,
        peer: &DeviceId,
        id: WifiOfferId,
        session: usize,
        now: Instant,
    ) -> Option<Key> {
        let going = self.going.get_mut(peer)?;
        if going.id != id || going.session != session || now >= going.until {
            return None;
        }
        going.key.take()
    }

    /// Whether offer `id` made here still waits.
    pub(super) fn is_sent(&self, peer: &DeviceId, id: WifiOfferId) -> bool {
        self.going.get(peer).is_some_and(|g| g.id == id)
    }

    /// Ends offer `id` made here.
    pub(super) fn take_sent(&mut self, peer: &DeviceId, id: WifiOfferId) -> Option<Going> {
        self.going.get(peer).filter(|g| g.id == id)?;
        self.going.remove(peer)
    }

    /// Keeps an offer from `peer`; false while another one is open, when it made too many, or
    /// for an ID it used before: each stands for one network, the one its user was asked about.
    pub(super) fn receive(&mut self, peer: DeviceId, here: Here, now: Instant) -> bool {
        if self.is_open(&peer, now) {
            return false;
        }
        let limit = self.limits.entry(peer).or_default();
        if limit.quiet_until.is_some_and(|until| now < until) {
            return false;
        }
        limit.quiet_until = None;
        limit.offers.retain(|at| now.duration_since(*at) < OFFERS_WITHIN);
        if limit.offers.len() >= MAX_OFFERS || !limit.used.insert(here.offered.id.0) {
            return false;
        }
        limit.offers.push_back(now);
        self.here.insert(peer, here);
        true
    }

    /// This device's user agreed to offer `id`: what it is, the first time.
    pub(super) fn accept(
        &mut self,
        peer: &DeviceId,
        id: WifiOfferId,
        session: usize,
        now: Instant,
    ) -> Option<WifiOffered> {
        let here = self.here.get_mut(peer)?;
        if here.offered.id != id || here.session != session || here.accepted || now >= here.until {
            return None;
        }
        here.accepted = true;
        Some(here.offered.clone())
    }

    /// Lets go of offer `id` from `peer`, and counts it if its user said no.
    pub(super) fn finish(
        &mut self,
        peer: &DeviceId,
        id: WifiOfferId,
        declined: bool,
        now: Instant,
    ) -> Option<()> {
        self.here.get(peer).filter(|h| h.offered.id == id)?;
        self.here.remove(peer);
        let limit = self.limits.entry(*peer).or_default();
        if declined {
            limit.no(now);
        } else {
            limit.refused = 0;
        }
        Some(())
    }

    /// `peer` took offer `id` back, or it's too old. False when it isn't open, or this
    /// device's user agreed already.
    pub(super) fn take_back(&mut self, peer: &DeviceId, id: WifiOfferId, now: Instant) -> bool {
        let open = self.here.get(peer).is_some_and(|h| h.offered.id == id && !h.accepted);
        if open {
            self.here.remove(peer);
            self.limits.entry(*peer).or_default().no(now);
        }
        open
    }

    /// Ends everything open with `peer`: the offer made to it, and the ID of the one from it
    /// if that wasn't answered. The limits stay, or a new connection would lift them.
    pub(super) fn clear(&mut self, peer: &DeviceId, now: Instant) -> (Option<Going>, Option<WifiOfferId>) {
        let here = self.here.remove(peer).filter(|h| !h.accepted);
        if here.is_some() {
            self.limits.entry(*peer).or_default().no(now);
        }
        (self.going.remove(peer), here.map(|h| h.offered.id))
    }
}

#[cfg(test)]
mod tests {
    use super::super::WifiSecurity;
    use super::*;

    const A: DeviceId = DeviceId([1; 32]);
    const B: DeviceId = DeviceId([2; 32]);
    const TTL: Duration = super::super::OFFER_TTL;

    fn id(n: u8) -> WifiOfferId {
        WifiOfferId([n; 16])
    }

    fn going(n: u8, now: Instant) -> Going {
        Going::new(id(n), 7, Some(Zeroizing::new("correct horse".into())), now + TTL)
    }

    fn here(n: u8, now: Instant) -> Here {
        let offered =
            WifiOffered { id: id(n), ssid: b"Cafe".to_vec(), security: WifiSecurity::Psk, hidden: false };
        Here::new(offered, 7, now + TTL)
    }

    #[test]
    fn the_password_goes_once_to_the_device_and_connection_it_was_offered_on() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        assert!(offers.send(A, going(1, t), t));
        assert!(offers.give(&B, id(1), 7, t).is_none(), "another device");
        assert!(offers.give(&A, id(2), 7, t).is_none(), "another offer");
        assert!(offers.give(&A, id(1), 8, t).is_none(), "another connection");
        assert!(offers.give(&A, id(1), 7, t + TTL).is_none(), "too late");
        let key = offers.give(&A, id(1), 7, t).expect("the first time");
        assert_eq!(key.as_ref().map(|k| k.as_str()), Some("correct horse"));
        assert!(offers.give(&A, id(1), 7, t).is_none(), "only once");
        assert!(offers.take_sent(&A, id(1)).unwrap().given());
    }

    #[test]
    fn a_cancelled_offer_gives_nothing() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        offers.send(A, going(1, t), t);
        assert!(offers.take_sent(&A, id(2)).is_none());
        assert!(!offers.take_sent(&A, id(1)).unwrap().given());
        assert!(offers.give(&A, id(1), 7, t).is_none());
        offers.send(A, going(3, t), t);
        assert!(offers.clear(&A, t).0.is_some());
        assert!(offers.give(&A, id(3), 7, t).is_none());
    }

    #[test]
    fn one_offer_is_open_between_two_devices() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        assert!(offers.send(A, going(1, t), t));
        assert!(!offers.send(A, going(2, t), t) && !offers.receive(A, here(2, t), t));
        assert!(offers.receive(B, here(3, t), t), "another device's is its own");
        assert!(!offers.send(B, going(4, t), t));
        assert!(offers.send(A, going(5, t + TTL), t + TTL), "the first is too old");
    }

    #[test]
    fn a_device_offers_five_in_ten_minutes_at_most() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        for n in 1..=5 {
            assert!(offers.receive(A, here(n, t), t));
            offers.finish(&A, id(n), false, t).unwrap();
        }
        assert!(!offers.receive(A, here(6, t), t));
        offers.clear(&A, t);
        assert!(!offers.receive(A, here(6, t), t), "a new connection doesn't lift it");
        let later = t + OFFERS_WITHIN;
        assert!(offers.receive(A, here(6, later), later));
    }

    #[test]
    fn three_noes_in_a_row_keep_a_device_quiet_for_an_hour() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        let answer = |offers: &mut Offers, n: u8, no: bool, at: Instant| {
            assert!(offers.receive(A, here(n, at), at), "offer {n}");
            offers.finish(&A, id(n), no, at).unwrap();
        };
        let step = OFFERS_WITHIN;
        answer(&mut offers, 1, true, t);
        answer(&mut offers, 2, true, t + step);
        answer(&mut offers, 3, false, t + step * 2);
        answer(&mut offers, 4, true, t + step * 3);
        answer(&mut offers, 5, true, t + step * 4);
        answer(&mut offers, 6, true, t + step * 5);
        let quiet = t + step * 5;
        assert!(!offers.receive(A, here(7, quiet), quiet + QUIET_FOR / 2));
        assert!(offers.receive(B, here(7, quiet), quiet), "another device still may");
        answer(&mut offers, 8, true, quiet + QUIET_FOR);
        assert!(offers.receive(A, here(9, quiet), quiet + QUIET_FOR), "it starts over");
    }

    #[test]
    fn an_offer_nobody_agreed_to_counts_however_it_ended() {
        let t = Instant::now();
        let ends: [fn(&mut Offers, u8, Instant); 3] = [
            |offers, n, now| assert!(offers.take_back(&A, id(n), now)),
            |offers, _, now| assert!(offers.clear(&A, now).1.is_some()),
            |offers, n, now| offers.finish(&A, id(n), true, now).unwrap(),
        ];
        for end in ends {
            let mut offers = Offers::default();
            for n in 1..=3 {
                assert!(offers.receive(A, here(n, t), t));
                end(&mut offers, n, t);
            }
            assert!(!offers.receive(A, here(4, t), t));
        }
        // Too old, one after the other.
        let mut offers = Offers::default();
        for n in 1..=3 {
            let at = t + TTL * u32::from(n);
            assert!(offers.receive(A, here(n, at), at));
        }
        let after = t + TTL * 4;
        assert!(!offers.receive(A, here(4, after), after));
    }

    #[test]
    fn an_id_stands_for_one_offer_ever() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        assert!(offers.receive(A, here(1, t), t));
        assert!(offers.take_back(&A, id(1), t));
        assert!(!offers.receive(A, here(1, t), t), "used by one that was taken back");
        assert!(offers.receive(A, here(2, t), t));
        offers.finish(&A, id(2), false, t).unwrap();
        let later = t + QUIET_FOR * 24;
        assert!(!offers.receive(A, here(2, later), later), "also a day later");
        assert!(offers.receive(B, here(2, later), later), "another device's IDs are its own");
    }

    #[test]
    fn a_yes_counts_once_and_stays_through_a_cancel() {
        let (mut offers, t) = (Offers::default(), Instant::now());
        offers.receive(A, here(1, t), t);
        assert!(offers.accept(&A, id(2), 7, t).is_none());
        assert!(offers.accept(&A, id(1), 8, t).is_none(), "another connection");
        assert!(offers.accept(&A, id(1), 7, t + TTL).is_none(), "too late");
        assert!(offers.accept(&A, id(1), 7, t).is_some());
        assert!(offers.accept(&A, id(1), 7, t).is_none());
        assert!(!offers.take_back(&A, id(1), t));
        assert!(offers.finish(&A, id(1), false, t).is_some());
        assert!(offers.finish(&A, id(1), false, t).is_none());
    }
}
