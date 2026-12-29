// SPDX-License-Identifier: MPL-2.0
//! Giving a paired device one Wi-Fi network (`docs/protocol/wifi.md`, #1781).
//!
//! The user picks one network and it's offered to one device, without its password. The
//! user there agrees, and only then that device fetches the password, once. It's held in
//! memory until then and wiped after; an offer ends with its connection and is never
//! queued. There's no way to ask a device for its networks, or which ones it has.
//!
//! Neither the name nor the password may reach a log, an error or an event's `Debug`.

mod network;
mod offers;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, ProtocolError,
    messages::{WifiKey, WifiOffer, WifiOfferId as WireId, WifiResult, types, wifi},
};
pub use network::{WifiNetwork, WifiRefusal, WifiSecurity, shown_ssid};
pub(crate) use offers::Offers;
use offers::{Going, Here};

use crate::{Error, NodeEvent, Result, node::Shared, session::Session};

/// Offered by devices that show their user a network another device sends, and add it
/// when they agree. Never by a server without a screen.
pub const JOIN: &str = wifi::JOIN;
/// The switch per device, on until turned off: nothing goes either way without a tap on
/// each device.
pub const TOGGLE: &str = "wifi_share";

/// How long an offer waits for its answer.
pub const OFFER_TTL: Duration = Duration::from_secs(5 * 60);
/// How long the other device has to take a message: nobody is asked before it answers.
const ANSWER_LIMIT: Duration = Duration::from_secs(15);

/// Which offer something is about: random, new for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WifiOfferId(pub [u8; 16]);

impl WifiOfferId {
    /// One for a new offer. Made before it's sent, so it can be taken back while it is.
    #[allow(clippy::new_without_default, reason = "each is another one")]
    pub fn new() -> Self {
        WifiOfferId(rand::random())
    }
}

impl std::fmt::Display for WifiOfferId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&data_encoding::HEXLOWER.encode(&self.0))
    }
}

impl std::str::FromStr for WifiOfferId {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let bytes = data_encoding::HEXLOWER.decode(s.as_bytes()).ok();
        bytes.and_then(|b| b.try_into().ok()).map(WifiOfferId).ok_or(Error::NotFound)
    }
}

/// A network another device offers this one. Its password comes with
/// [`Node::wifi_accept`](crate::Node::wifi_accept).
#[derive(Clone, PartialEq, Eq)]
pub struct WifiOffered {
    pub id: WifiOfferId,
    /// Bytes, not always text: show it with [`shown_ssid`].
    pub ssid: Vec<u8>,
    pub security: WifiSecurity,
    pub hidden: bool,
}

impl std::fmt::Debug for WifiOffered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiOffered")
            .field("id", &self.id)
            .field("security", &self.security)
            .finish_non_exhaustive()
    }
}

/// What became of a network on the device it was offered to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiOutcome {
    Joined,
    Saved,
    /// Its user got the password to type in themselves.
    Shown,
    /// It was there already; nothing changed.
    Exists,
    Declined,
    Failed,
}

impl WifiOutcome {
    fn as_wire(self) -> &'static str {
        match self {
            WifiOutcome::Joined => wifi::JOINED,
            WifiOutcome::Saved => wifi::SAVED,
            WifiOutcome::Shown => wifi::SHOWN,
            WifiOutcome::Exists => wifi::EXISTS,
            WifiOutcome::Declined => wifi::DECLINED,
            WifiOutcome::Failed => wifi::FAILED,
        }
    }

    fn from_wire(result: &str) -> Self {
        match result {
            wifi::JOINED => WifiOutcome::Joined,
            wifi::SAVED => WifiOutcome::Saved,
            wifi::EXISTS => WifiOutcome::Exists,
            wifi::DECLINED => WifiOutcome::Declined,
            wifi::FAILED => WifiOutcome::Failed,
            // One a later version may add.
            _ => WifiOutcome::Shown,
        }
    }
}

/// How an offer this device made ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiShareEnd {
    /// What the other device says, and whether it fetched the password (`given`). It can say
    /// anything; that it has the password is known here.
    Answered { outcome: WifiOutcome, given: bool },
    /// Nobody answered in time; the password stayed here.
    NoAnswer,
    /// The password went over, and the connection ended (joining a network can do that) or
    /// the time ran out before the other device said what it did.
    Unheard,
    /// The connection ended, or the switch went off, with the password still here.
    Closed,
}

/// The state, whatever happened to another thread that held it.
fn lock(offers: &Mutex<Offers>) -> std::sync::MutexGuard<'_, Offers> {
    offers.lock().unwrap_or_else(|e| e.into_inner())
}

/// Offers `network` to `peer` as `id`. Its answer comes as [`NodeEvent::WifiShareEnded`].
pub(crate) async fn offer(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    id: WifiOfferId,
    network: WifiNetwork,
) -> Result<()> {
    let peer = session.peer;
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !shared.offers(&peer, JOIN)? {
        return Err(Error::Unsupported);
    }
    let body = WifiOffer {
        offer: id.0,
        ssid: network.ssid().to_vec(),
        sec: network.security().as_wire().to_owned(),
        hidden: network.hidden(),
    };
    let env = Envelope::new(types::WIFI_OFFER, &body)?;
    let security = network.security();
    let going = Going::new(id, session.conn.stable_id(), network.into_key(), Instant::now() + OFFER_TTL);
    // Before it's sent: the other device may ask for the password right after its answer.
    if !lock(&shared.wifi_offers).send(peer, going, Instant::now()) {
        return Err(Error::Busy);
    }
    // Taken back if this stops half way, the app closing its window included.
    let mut unsent = Unsent { shared, peer, id, armed: true };
    let answer = session.request(env, ANSWER_LIMIT).await;
    let answered = answer.is_ok();
    let answer = answer.and_then(|reply| reply.expect(types::OK).map_err(Error::of_answer));
    if let Err(error) = answer {
        let over = lock(&shared.wifi_offers).take_sent(&peer, id);
        unsent.armed = false;
        let end = over.and_then(|going| not_taken(&going, answered));
        if let Some(end) = end {
            tracing::info!(peer = %peer.short(), ?end, "a Wi-Fi network this device offered is over");
            shared.emit(NodeEvent::WifiShareEnded { device: peer, offer: id, end });
        }
        if matches!(error, Error::Timeout) {
            // It may be on that screen by now.
            let _ = session.send(Envelope::new(types::WIFI_CANCEL, &WireId { offer: id.0 })?).await;
        }
        return if end.is_some() { Ok(()) } else { Err(error) };
    }
    if !lock(&shared.wifi_offers).is_sent(&peer, id) {
        // Taken back meanwhile, or answered already.
        unsent.armed = false;
        return Ok(());
    }
    unsent.armed = false;
    tracing::info!(peer = %peer.short(), kind = security.as_wire(), "offered a Wi-Fi network");
    let weak = Arc::downgrade(shared);
    shared.runtime.spawn(async move {
        tokio::time::sleep(OFFER_TTL).await;
        let Some(shared) = weak.upgrade() else { return };
        let over = lock(&shared.wifi_offers).take_sent(&peer, id);
        if let Some(going) = over {
            sent_ended(&shared, peer, &going, WifiShareEnd::NoAnswer);
        }
    });
    Ok(())
}

/// How an offer the other device didn't take ended, if its password had left by then: with a
/// refusal (`answered`), or without a word. None while it's still here.
fn not_taken(going: &Going, answered: bool) -> Option<WifiShareEnd> {
    going.given().then_some(if answered {
        WifiShareEnd::Answered { outcome: WifiOutcome::Failed, given: true }
    } else {
        WifiShareEnd::Unheard
    })
}

struct Unsent<'a> {
    shared: &'a Shared,
    peer: DeviceId,
    id: WifiOfferId,
    armed: bool,
}

impl Drop for Unsent<'_> {
    fn drop(&mut self) {
        if self.armed {
            lock(&self.shared.wifi_offers).take_sent(&self.peer, self.id);
        }
    }
}

/// Says how an offer made here ended, `otherwise` while the password never left.
fn sent_ended(shared: &Shared, device: DeviceId, going: &Going, otherwise: WifiShareEnd) {
    let end = if going.given() { WifiShareEnd::Unheard } else { otherwise };
    tracing::info!(peer = %device.short(), ?end, "a Wi-Fi network this device offered is over");
    shared.emit(NodeEvent::WifiShareEnded { device, offer: going.id, end });
}

/// Takes back an offer made here, also one still being sent. Says whether the other device
/// had fetched the password by then.
pub(crate) async fn cancel(shared: &Shared, peer: DeviceId, id: WifiOfferId) -> bool {
    let Some(going) = lock(&shared.wifi_offers).take_sent(&peer, id) else { return false };
    if let Some(session) = shared.session(&peer)
        && let Ok(env) = Envelope::new(types::WIFI_CANCEL, &WireId { offer: id.0 })
    {
        let _ = session.send(env).await;
    }
    going.given()
}

/// This device's user agreed to `id`: fetches its password. Works once; after it, the app
/// says how it went with [`finish`].
pub(crate) async fn accept(shared: &Shared, session: &Session, id: WifiOfferId) -> Result<WifiNetwork> {
    let peer = session.peer;
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let accepted = lock(&shared.wifi_offers).accept(&peer, id, session.conn.stable_id(), Instant::now());
    let offered = accepted.ok_or(Error::NotFound)?;
    let env = Envelope::new(types::WIFI_KEY, &WireId { offer: id.0 })?;
    let fetched = fetch(session, env, offered).await;
    if fetched.is_err() {
        finish(shared, peer, id, WifiOutcome::Failed).await;
    }
    fetched
}

async fn fetch(session: &Session, env: Envelope, offered: WifiOffered) -> Result<WifiNetwork> {
    let reply = session.request(env, ANSWER_LIMIT).await?;
    reply.expect(types::WIFI_KEY).map_err(Error::of_answer)?;
    // What's wrong with an answer isn't told: the reader's own words may quote the password.
    let unusable = || Error::Protocol("the other device gave no usable Wi-Fi password".into());
    let WifiKey { key } = reply.body().map_err(|_| unusable())?;
    let key = key.map(zeroize::Zeroizing::new);
    if key.is_some() != offered.security.has_key() {
        return Err(unusable());
    }
    WifiNetwork::new(offered.ssid, offered.security, offered.hidden, key).map_err(|_| unusable())
}

/// Tells the device that offered `id` what became of it here, and lets go of the offer.
pub(crate) async fn finish(shared: &Shared, peer: DeviceId, id: WifiOfferId, outcome: WifiOutcome) {
    let declined = outcome == WifiOutcome::Declined;
    if lock(&shared.wifi_offers).finish(&peer, id, declined, Instant::now()).is_none() {
        return;
    }
    tracing::info!(peer = %peer.short(), ?outcome, "answered a Wi-Fi network offered here");
    if let Some(session) = shared.session(&peer) {
        send_result(&session, id, outcome).await;
    }
}

async fn send_result(session: &Session, id: WifiOfferId, outcome: WifiOutcome) {
    let result = WifiResult { offer: id.0, result: outcome.as_wire().to_owned() };
    if let Ok(env) = Envelope::new(types::WIFI_RESULT, &result) {
        let _ = session.send(env).await;
    }
}

/// Handles `wifi.*`. An error in a body never carries what was in it.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    let malformed = |_: ProtocolError| Envelope::error(ErrorCode::BadMessage, "malformed Wi-Fi message");
    match env.t.as_str() {
        types::WIFI_OFFER => {
            let taken = env.body::<WifiOffer>().map_err(malformed).and_then(|o| take_in(shared, session, o));
            let (reply, offered) = match taken {
                Ok(offered) => (Envelope::empty(types::OK), Some(offered)),
                Err(refusal) => (refusal, None),
            };
            session.send(reply.reply_to(env.id)).await?;
            if let Some(offer) = offered {
                show(shared, peer, offer);
            }
        }
        types::WIFI_KEY => {
            let reply = match env.body::<WireId>() {
                Err(e) => malformed(e),
                Ok(WireId { offer }) => give_key(shared, session, WifiOfferId(offer))?,
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::WIFI_RESULT => {
            let Ok(WifiResult { offer, result }) = env.body() else { return Ok(true) };
            let id = WifiOfferId(offer);
            if let Some(going) = lock(&shared.wifi_offers).take_sent(&peer, id) {
                let outcome = WifiOutcome::from_wire(&result);
                let end = WifiShareEnd::Answered { outcome, given: going.given() };
                tracing::info!(peer = %peer.short(), ?end, "a Wi-Fi network this device offered is over");
                shared.emit(NodeEvent::WifiShareEnded { device: peer, offer: id, end });
            }
        }
        types::WIFI_CANCEL => {
            let Ok(WireId { offer }) = env.body() else { return Ok(true) };
            // Once its user agreed here, it's theirs to finish.
            if lock(&shared.wifi_offers).take_back(&peer, WifiOfferId(offer), Instant::now()) {
                shared.emit(NodeEvent::WifiOfferEnded { device: peer, offer: WifiOfferId(offer) });
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Checks an offer and keeps it, or says why not.
fn take_in(shared: &Shared, session: &Session, offer: WifiOffer) -> Result<WifiOffered, Envelope> {
    let peer = session.peer;
    if !shared.we_offer(JOIN) {
        return Err(Envelope::error(ErrorCode::Unsupported, "this device takes no Wi-Fi networks"));
    }
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Envelope::error(ErrorCode::Denied, "Wi-Fi sharing is off"));
    }
    if !offer.is_valid() {
        return Err(Envelope::error(ErrorCode::BadMessage, "invalid network name"));
    }
    let Some(security) = WifiSecurity::from_wire(&offer.sec) else {
        return Err(Envelope::error(ErrorCode::Unsupported, "unknown kind of network"));
    };
    let offered =
        WifiOffered { id: WifiOfferId(offer.offer), ssid: offer.ssid, security, hidden: offer.hidden };
    let now = Instant::now();
    let here = Here::new(offered.clone(), session.conn.stable_id(), now + OFFER_TTL);
    if !lock(&shared.wifi_offers).receive(peer, here, now) {
        return Err(Envelope::error(ErrorCode::Busy, "too many Wi-Fi networks"));
    }
    Ok(offered)
}

/// Asks this device's user about an offer, until it's too old.
fn show(shared: &Arc<Shared>, peer: DeviceId, offer: WifiOffered) {
    let id = offer.id;
    shared.emit(NodeEvent::WifiOffered { device: peer, offer });
    let weak = Arc::downgrade(shared);
    shared.runtime.spawn(async move {
        tokio::time::sleep(OFFER_TTL).await;
        let Some(shared) = weak.upgrade() else { return };
        if lock(&shared.wifi_offers).take_back(&peer, id, Instant::now()) {
            shared.emit(NodeEvent::WifiOfferEnded { device: peer, offer: id });
        }
    });
}

/// The password of an offer this device made to `session`'s, once.
fn give_key(shared: &Shared, session: &Session, id: WifiOfferId) -> Result<Envelope> {
    let gone = || Envelope::error(ErrorCode::NotFound, "no such offer");
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Ok(gone());
    }
    let given = lock(&shared.wifi_offers).give(&session.peer, id, session.conn.stable_id(), Instant::now());
    let Some(key) = given else { return Ok(gone()) };
    Ok(Envelope::new(types::WIFI_KEY, &WifiKey { key: key.map(|key| key.as_str().to_owned()) })?)
}

/// The connection to `peer` ended or was replaced, or it's unpaired: so are the offers on it.
pub(crate) fn session_over(shared: &Shared, peer: &DeviceId) {
    let (going, here) = lock(&shared.wifi_offers).clear(peer, Instant::now());
    if let Some(going) = going {
        sent_ended(shared, *peer, &going, WifiShareEnd::Closed);
    }
    if let Some(offer) = here {
        shared.emit(NodeEvent::WifiOfferEnded { device: *peer, offer });
    }
}

/// The switch for `peer` went off here: ends what's open, and tells it.
pub(crate) fn turned_off(shared: &Arc<Shared>, peer: DeviceId) {
    let (going, here) = lock(&shared.wifi_offers).clear(&peer, Instant::now());
    let sent = going.as_ref().map(|g| g.id);
    if let Some(going) = going {
        sent_ended(shared, peer, &going, WifiShareEnd::Closed);
    }
    if let Some(offer) = here {
        shared.emit(NodeEvent::WifiOfferEnded { device: peer, offer });
    }
    let Some(session) = shared.session(&peer).filter(|_| sent.is_some() || here.is_some()) else { return };
    shared.runtime.spawn(async move {
        if let Some(id) = sent
            && let Ok(env) = Envelope::new(types::WIFI_CANCEL, &WireId { offer: id.0 })
        {
            let _ = session.send(env).await;
        }
        if let Some(id) = here {
            send_result(&session, id, WifiOutcome::Declined).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offers_id_reads_back() {
        let id = WifiOfferId::new();
        assert_eq!(id.to_string().parse::<WifiOfferId>().unwrap(), id);
        for bad in ["", "ab", "zz", &"a".repeat(34)] {
            assert!(bad.parse::<WifiOfferId>().is_err());
        }
    }

    #[test]
    fn outcomes_keep_their_words_and_a_new_one_counts_as_shown() {
        use WifiOutcome::{Declined, Exists, Failed, Joined, Saved, Shown};
        for outcome in [Joined, Saved, Shown, Exists, Declined, Failed] {
            assert_eq!(WifiOutcome::from_wire(outcome.as_wire()), outcome);
        }
        assert_eq!(WifiOutcome::from_wire("later"), Shown);
    }

    #[test]
    fn an_offer_that_isnt_taken_says_when_its_password_left() {
        let (peer, id, now) = (DeviceId([1; 32]), WifiOfferId::new(), Instant::now());
        let end = |fetched: bool, answered: bool| {
            let mut offers = Offers::default();
            let key = Some("correct horse".to_owned().into());
            assert!(offers.send(peer, Going::new(id, 7, key, now + OFFER_TTL), now));
            if fetched {
                assert!(offers.give(&peer, id, 7, now).is_some());
            }
            not_taken(&offers.take_sent(&peer, id).unwrap(), answered)
        };
        assert_eq!(end(false, true), None);
        assert_eq!(end(false, false), None);
        let refused = WifiShareEnd::Answered { outcome: WifiOutcome::Failed, given: true };
        assert_eq!(end(true, true), Some(refused));
        assert_eq!(end(true, false), Some(WifiShareEnd::Unheard));
    }

    #[test]
    fn an_offer_prints_no_name() {
        let offered = WifiOffered {
            id: WifiOfferId::new(),
            ssid: b"Cafe Lumen".to_vec(),
            security: WifiSecurity::Psk,
            hidden: false,
        };
        let event = format!("{:?}", NodeEvent::WifiOffered { device: DeviceId([1; 32]), offer: offered });
        assert!(!event.contains("Lumen") && !event.contains("67, 97"), "{event}");
    }
}
