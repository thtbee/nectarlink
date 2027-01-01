// SPDX-License-Identifier: MPL-2.0
//! Sending straight from an iPhone's share sheet (docs/protocol/send-helper.md). The share
//! sheet is a process of its own that can't use the app's key, so the app gives it one: a
//! second key its paired PC takes through a door of its own, for handing things over and
//! nothing else.
//!
//! Sessions and pairing never look here, and this never looks at the paired devices' own
//! keys. What comes in arrives as the iPhone's, under its switches.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::{Duration, Instant},
};

use iroh::{
    TransportAddr,
    endpoint::{Accepting, Connection, RecvStream, SendStream, VarInt},
    protocol::{AcceptError, ProtocolHandler},
};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{ClipSet, LinkOpen, SendHelperSet, SendNote, StreamHeader, files, send_helper, types},
    read_frame, write_frame,
};
use tokio::sync::Semaphore;

use crate::{
    Error, Result,
    node::{Shared, accept_in_time},
    session::{CLOSE_NORMAL, REQUEST_TIMEOUT, Session},
};

mod sender;

pub use sender::{HelperKey, ShareSender, SharedFile};

/// Offered by a PC that takes such a key.
pub const CAP: &str = send_helper::CAP;

/// How long a key holds without the app connecting again.
const HOLDS_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Things handed over at the same time.
const STREAMS: usize = 4;
/// Texts and links in a minute.
const NOTES_A_MINUTE: usize = 10;
/// How long the PC may take for a text or a link.
const NOTE_WITHIN: Duration = Duration::from_secs(20);
/// Where a share sheet looks for its PC.
const MAX_ADDRS: usize = 8;
/// How long a stream has to say what it brings.
const HEADER_WITHIN: Duration = Duration::from_secs(10);
/// How long an answer has to leave: whoever takes none of it mustn't hold anything up.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// How often a connection's key is looked up besides for each stream, and how long it may
/// bring nothing.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// Why this side closes such a connection.
const UNKNOWN: &[u8] = b"unknown key";
const NOT_HERE: &[u8] = b"not on this network";
const GONE: &[u8] = b"key taken away";
const IDLE: &[u8] = b"nothing to send";

/// A key a paired device's share sheet has.
#[derive(Clone, Copy)]
struct Grant {
    peer: DeviceId,
    /// Unix seconds of when the app last sent it.
    renewed: i64,
}

#[derive(Default)]
pub(crate) struct State {
    /// By the key itself.
    grants: Mutex<HashMap<DeviceId, Grant>>,
    /// The one connection each key may have.
    connections: Mutex<HashMap<DeviceId, Connection>>,
    /// The texts and links of each device that carry an ID are taken one after another, so
    /// that the same one from the share sheet and from its app is taken once.
    turns: Mutex<HashMap<DeviceId, Arc<tokio::sync::Mutex<()>>>>,
    /// On an iPhone: one word at a time to each PC about its key, or an older one could
    /// arrive last.
    telling: Mutex<HashMap<DeviceId, Arc<tokio::sync::Mutex<()>>>>,
    /// When each device's last texts and links came from its share sheet.
    notes: Mutex<HashMap<DeviceId, VecDeque<Instant>>>,
}

/// Never prints a key.
impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a key last renewed at `renewed` still holds at `now` (Unix seconds).
fn holds(renewed: i64, now: i64) -> bool {
    now.saturating_sub(renewed) < HOLDS_FOR.as_secs() as i64
}

/// Notes a text or link at `now`; false when there were too many in the last minute.
fn may_note(notes: &mut VecDeque<Instant>, now: Instant) -> bool {
    while notes.front().is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60)) {
        notes.pop_front();
    }
    let may = notes.len() < NOTES_A_MINUTE;
    if may {
        notes.push_back(now);
    }
    may
}

// ---- The PC ----

impl Shared {
    /// Reads the keys kept from before.
    pub(crate) fn load_send_helpers(&self) -> Result<()> {
        let kept = self.store.send_helpers()?;
        *lock(&self.send_helpers.grants) =
            kept.into_iter().map(|(peer, key, renewed)| (key, Grant { peer, renewed })).collect();
        Ok(())
    }

    /// Whose share sheet has `key`, if anyone's and it still holds. Only memory is read:
    /// anyone on the network can ask.
    fn send_helper_of(&self, key: &DeviceId) -> Option<DeviceId> {
        let grant = *lock(&self.send_helpers.grants).get(key)?;
        // A device may have been paired since whose own key this is: it has its session.
        let known = holds(grant.renewed, crate::now_unix())
            && self.store.is_paired(&grant.peer).ok()?
            && !self.store.is_paired(key).ok()?;
        (known && self.we_offer(CAP) && self.reconnects(&grant.peer)).then_some(grant.peer)
    }

    /// `peer`'s app gives its share sheet `key`.
    pub(crate) fn set_send_helper(&self, peer: DeviceId, key: DeviceId) -> std::result::Result<(), Envelope> {
        let refuse = |why| Err(Envelope::error(ErrorCode::Denied, why));
        // Another device's own key would let that device in here as this one.
        if key == self.id || crate::public_key(&key).is_err() || self.store.is_paired(&key).unwrap_or(true) {
            return refuse("not a key for this");
        }
        let now = crate::now_unix();
        let replaced = {
            let mut grants = lock(&self.send_helpers.grants);
            // One that isn't paired any more has no claim: it can be this same device from
            // before it was installed again.
            grants.retain(|_, grant| self.store.is_paired(&grant.peer).unwrap_or(true));
            if grants.get(&key).is_some_and(|grant| grant.peer != peer) {
                return refuse("not a key for this");
            }
            if let Err(e) = self.store.set_send_helper(&peer, Some((&key, now))) {
                tracing::warn!(error = %e, "can't keep a share sheet's key");
                return Err(Envelope::error(ErrorCode::Internal, "can't keep it"));
            }
            let replaced: Vec<DeviceId> = grants
                .iter()
                .filter(|(k, grant)| grant.peer == peer && **k != key)
                .map(|(k, _)| *k)
                .collect();
            for old in &replaced {
                grants.remove(old);
            }
            grants.insert(key, Grant { peer, renewed: now });
            replaced
        };
        self.close_send_helpers(&replaced);
        Ok(())
    }

    /// Takes the share sheet's key of `peer` away, and ends what it's handing over.
    pub(crate) fn drop_send_helper(&self, peer: &DeviceId) {
        let gone: Vec<DeviceId> = {
            let mut grants = lock(&self.send_helpers.grants);
            let gone = grants.iter().filter(|(_, grant)| grant.peer == *peer).map(|(key, _)| *key).collect();
            grants.retain(|_, grant| grant.peer != *peer);
            gone
        };
        if let Err(e) = self.store.set_send_helper(peer, None) {
            tracing::warn!(error = %e, "can't remove a share sheet's key");
        }
        lock(&self.send_helpers.notes).remove(peer);
        self.close_send_helpers(&gone);
    }

    fn close_send_helpers(&self, keys: &[DeviceId]) {
        for key in keys {
            let connection = lock(&self.send_helpers.connections).remove(key);
            if let Some(connection) = connection {
                connection.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), GONE);
            }
        }
    }

    /// Closes the connections of share sheets that aren't allowed any more, now that a switch
    /// changed: "USB only", or "Stop reconnecting" for their device.
    pub(crate) fn recheck_send_helpers(&self) {
        let connections: Vec<_> =
            lock(&self.send_helpers.connections).iter().map(|(key, conn)| (*key, conn.clone())).collect();
        for (key, conn) in connections {
            let allowed = self
                .send_helper_of(&key)
                .is_some_and(|peer| self.is_connection_of_still_allowed(peer, &conn));
            if !allowed {
                conn.close(VarInt::from_u32(CLOSE_NORMAL), NOT_HERE);
            }
        }
    }

    /// Whether `conn` runs straight over a network this device is on: never a relay, the
    /// internet or a tailnet, whatever is allowed for sessions.
    async fn is_on_this_network(&self, peer: &DeviceId, conn: &Connection) -> bool {
        let direct = || {
            // "USB only" and the like count here too.
            if !self.is_connection_of_still_allowed(*peer, conn) {
                return false;
            }
            let paths = conn.paths();
            paths.iter().find(|path| path.is_selected()).is_some_and(|path| match path.remote_addr() {
                TransportAddr::Ip(addr) => self.is_unlock_local_ip(peer, addr.ip()),
                _ => false,
            })
        };
        // A connection that just began may not have settled on its path yet.
        for _ in 0..20 {
            // By the networks as they are now, not as they were before a change.
            self.local_nets.settled_for_unlock().await;
            if direct() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        direct()
    }
}

/// Handles `send.helper.*` on a session. Returns false for other types.
pub(crate) async fn handle(shared: &Shared, session: &Session, env: &Envelope) -> Result<bool> {
    let reply = match env.t.as_str() {
        types::SEND_HELPER_SET | types::SEND_HELPER_CLEAR if !shared.we_offer(CAP) => {
            Envelope::error(ErrorCode::Unsupported, "this device takes no key for a share sheet")
        }
        types::SEND_HELPER_SET => match env.body::<SendHelperSet>() {
            Ok(SendHelperSet { key }) => match shared.set_send_helper(session.peer, DeviceId(key)) {
                Ok(()) => Envelope::empty(types::OK),
                Err(refusal) => refusal,
            },
            Err(_) => Envelope::error(ErrorCode::BadMessage, "invalid key"),
        },
        types::SEND_HELPER_CLEAR => {
            shared.drop_send_helper(&session.peer);
            Envelope::empty(types::OK)
        }
        _ => return Ok(false),
    };
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

/// Accepts `nectarlink-send/0` connections, of known keys only.
#[derive(Debug, Clone)]
pub(crate) struct SendProtocol(pub(crate) Weak<Shared>);

impl ProtocolHandler for SendProtocol {
    async fn on_accepting(&self, accepting: Accepting) -> std::result::Result<Connection, AcceptError> {
        accept_in_time(accepting).await
    }

    async fn accept(&self, conn: Connection) -> std::result::Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        let key = crate::device_id(&conn.remote_id());
        // Before anything else is done for it.
        let Some(peer) = shared.send_helper_of(&key) else {
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), UNKNOWN);
            // Not as an error: iroh's router writes a warning for each, and anyone can
            // cause as many as they like.
            return Ok(());
        };
        if !shared.is_on_this_network(&peer, &conn).await {
            tracing::debug!(peer = %peer.short(), "refusing a share sheet that isn't on this network");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), NOT_HERE);
            return Err(AcceptError::from_err(Error::Offline));
        }
        let before = lock(&shared.send_helpers.connections).insert(key, conn.clone());
        if let Some(before) = before {
            before.close(VarInt::from_u32(CLOSE_NORMAL), b"replaced");
        }
        serve(&shared, &conn, key, peer).await;
        let mut connections = lock(&shared.send_helpers.connections);
        if connections.get(&key).is_some_and(|now| now.stable_id() == conn.stable_id()) {
            connections.remove(&key);
        }
        Ok(())
    }
}

async fn serve(shared: &Arc<Shared>, conn: &Connection, key: DeviceId, peer: DeviceId) {
    let room = Arc::new(Semaphore::new(STREAMS));
    loop {
        let streams = tokio::select! {
            () = shared.cancel.cancelled() => {
                conn.close(VarInt::from_u32(CLOSE_NORMAL), GONE);
                return;
            }
            streams = tokio::time::timeout(LOOK_AGAIN, conn.accept_bi()) => streams,
        };
        // Looked up again each time: it can be taken away, replaced or run out meanwhile,
        // and then what's under way ends too.
        if shared.send_helper_of(&key) != Some(peer) {
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), GONE);
            return;
        }
        // A connection can move to another path while it lasts.
        if !shared.is_on_this_network(&peer, conn).await {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), NOT_HERE);
            return;
        }
        match streams {
            Ok(Ok((mut send, recv))) => match room.clone().try_acquire_owned() {
                Ok(permit) => {
                    let shared = shared.clone();
                    tokio::spawn(async move {
                        take(&shared, key, peer, send, recv).await;
                        drop(permit);
                    });
                }
                Err(_) => refuse(&mut send, ErrorCode::Busy, "too many at once").await,
            },
            Ok(Err(_)) => return,
            Err(_) if room.available_permits() == STREAMS => {
                conn.close(VarInt::from_u32(CLOSE_NORMAL), IDLE);
                return;
            }
            Err(_) => {}
        }
    }
}

/// Takes one thing `peer`'s share sheet hands over.
async fn take(
    shared: &Arc<Shared>,
    key: DeviceId,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let header = async {
        let bytes = read_frame(&mut recv).await.ok()??;
        Envelope::from_cbor(&bytes).ok()?.expect_body::<StreamHeader>(types::STREAM).ok()
    };
    let Ok(Some(header)) = tokio::time::timeout(HEADER_WITHIN, header).await else {
        return refuse(&mut send, ErrorCode::BadMessage, "invalid stream header").await;
    };
    let is = |svc: &str, op: &str, v: u32| header.svc == svc && header.op == op && header.v == v;
    if is(files::SERVICE, files::OP_SEND, files::VERSION) {
        crate::transfer::receive_shared(shared.clone(), peer, send, recv).await;
    } else if is(send_helper::SERVICE, send_helper::OP_NOTE, send_helper::VERSION) {
        answer_note(shared, peer, send, recv, Some(key)).await;
    } else {
        refuse(&mut send, ErrorCode::Unsupported, "not taken from a share sheet").await;
    }
}

/// The same stream in the session of the device's app, which finishes what its share sheet
/// didn't.
pub(crate) async fn receive_note(
    shared: &Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    recv: RecvStream,
) {
    if !shared.we_offer(CAP) {
        return refuse(&mut send, ErrorCode::Unsupported, "not taken here").await;
    }
    answer_note(shared, peer, send, recv, None).await;
}

/// `key` is the share sheet's, or `None` from the app's session.
async fn answer_note(
    shared: &Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
    key: Option<DeviceId>,
) {
    let reply = take_note(shared, peer, &mut recv, key).await;
    say(&mut send, &reply).await;
    // Let the answer reach the other side before the stream goes.
    let _ = tokio::time::timeout(ANSWER_WITHIN, send.stopped()).await;
}

/// The last word on a stream. One that isn't taken in time is given up, with the stream.
async fn say(send: &mut SendStream, reply: &Envelope) {
    match tokio::time::timeout(ANSWER_WITHIN, write_frame(send, &reply.to_cbor())).await {
        Ok(_) => drop(send.finish()),
        Err(_) => drop(send.reset(VarInt::from_u32(CLOSE_NORMAL))),
    }
}

/// Takes a text for the clipboard or a link to open, once, as from the device's session.
async fn take_note(
    shared: &Arc<Shared>,
    peer: DeviceId,
    recv: &mut RecvStream,
    key: Option<DeviceId>,
) -> Envelope {
    let both = async {
        let mut next = async || Envelope::from_cbor(&read_frame(recv).await.ok()??).ok();
        Some((next().await?, next().await?))
    };
    let Ok(Some((note, env))) = tokio::time::timeout(HEADER_WITHIN, both).await else {
        return Envelope::error(ErrorCode::BadMessage, "invalid message");
    };
    let Some(note) = note.expect_body::<SendNote>(types::SEND_NOTE).ok().filter(SendNote::is_valid) else {
        return Envelope::error(ErrorCode::BadMessage, "invalid ID");
    };
    if !matches!(env.t.as_str(), types::CLIP_SET | types::LINK_OPEN) {
        return Envelope::error(ErrorCode::Unsupported, "only a text or a link");
    }
    // Its own, so that one device's slow links hold up nobody else's.
    let turns = lock(&shared.send_helpers.turns).entry(peer).or_default().clone();
    let _turn = turns.lock().await;
    // Its key or its pairing can have gone while it waited.
    let still_may = || match key {
        Some(key) => shared.send_helper_of(&key) == Some(peer),
        None => shared.store.is_paired(&peer).unwrap_or(false),
    };
    let gone = || Envelope::error(ErrorCode::Unpaired, "taken away");
    if !still_may() {
        return gone();
    }
    // Kept beside the finished transfers, whose IDs have no `/`.
    let kept_as = format!("note/{}", note.id);
    if shared.store.is_transfer_finished(&peer, &kept_as).unwrap_or(false) {
        tracing::debug!(peer = %peer.short(), t = %env.t, "taken before");
        return Envelope::empty(types::OK);
    }
    if key.is_some() && !may_note(lock(&shared.send_helpers.notes).entry(peer).or_default(), Instant::now()) {
        return Envelope::error(ErrorCode::Busy, "too many at once");
    }
    let reply = if env.t == types::CLIP_SET {
        crate::clipboard::take_text(shared, peer, &env).await
    } else {
        crate::actions::open_sent_link(shared, peer, &env, still_may).await.unwrap_or_else(gone)
    };
    if reply.t == types::OK
        && let Err(e) = shared.store.record_finished_transfer(&peer, &kept_as, crate::now_unix())
    {
        tracing::warn!(error = %e, "can't note a text or link that was taken");
    }
    if key.is_some() {
        tracing::info!(peer = %peer.short(), t = %env.t, state = %reply.t, via = VIA, "taken from a share sheet");
    }
    reply
}

/// Hands `note` over by its `id` on a stream that was just opened, and waits for the answer.
async fn hand_over(send: &mut SendStream, recv: &mut RecvStream, id: &str, note: &Envelope) -> Result<()> {
    let by = SendNote { id: id.to_owned() };
    if !by.is_valid() {
        return Err(Error::Protocol("invalid ID".into()));
    }
    let header = StreamHeader {
        svc: send_helper::SERVICE.into(),
        op: send_helper::OP_NOTE.into(),
        v: send_helper::VERSION,
    };
    for env in [&Envelope::new(types::STREAM, &header)?, &Envelope::new(types::SEND_NOTE, &by)?, note] {
        write_frame(send, &env.to_cbor()).await?;
    }
    let _ = send.finish();
    let reply = read_frame(recv).await?.ok_or(Error::Offline)?;
    Ok(Envelope::from_cbor(&reply)?.expect(types::OK)?)
}

fn text_note(text: &str) -> Result<Envelope> {
    let clip = ClipSet { text: text.to_owned(), html: None, rtf: None, sensitive: false, no_history: false };
    if !clip.is_valid() {
        return Err(Error::TooLarge);
    }
    Ok(Envelope::new(types::CLIP_SET, &clip)?)
}

fn link_note(url: &str, title: Option<&str>) -> Result<Envelope> {
    let link = LinkOpen { url: url.to_owned(), title: title.map(str::to_owned) };
    Ok(Envelope::new(types::LINK_OPEN, &link)?)
}

/// How the activity log tells what came this way from what the app sent.
pub(crate) const VIA: &str = "share_sheet";

async fn refuse(send: &mut SendStream, code: ErrorCode, why: &str) {
    say(send, &Envelope::error(code, why)).await;
}

// ---- The iPhone's app ----

impl Shared {
    /// Hands `pc` a text or link its share sheet began to send, in the session.
    async fn finish_note(&self, pc: &DeviceId, id: &str, note: Envelope) -> Result<()> {
        if !self.store.is_paired(pc)? {
            return Err(Error::NotPaired);
        }
        let session = self.session(pc).ok_or(Error::Offline)?;
        if !self.offers(pc, CAP)? {
            return Err(Error::Unsupported);
        }
        let run = async {
            let (mut send, mut recv) = session.conn.open_bi().await.map_err(crate::error::net)?;
            hand_over(&mut send, &mut recv, id, &note).await
        };
        tokio::time::timeout(NOTE_WITHIN, run).await.unwrap_or(Err(Error::Timeout))
    }

    pub(crate) async fn finish_text(&self, pc: &DeviceId, id: &str, text: &str) -> Result<()> {
        if !self.toggle_on(pc, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        self.finish_note(pc, id, text_note(text)?).await
    }

    pub(crate) async fn finish_link(
        &self,
        pc: &DeviceId,
        id: &str,
        url: &str,
        title: Option<&str>,
    ) -> Result<()> {
        self.finish_note(pc, id, link_note(url, title)?).await
    }

    /// Where `pc` answers on this network, for a share sheet, which can't look for it: where
    /// it's connected first, then where it was.
    pub(crate) fn addrs_for_share_sheet(&self, pc: &DeviceId) -> Vec<std::net::SocketAddr> {
        let mut addrs = Vec::new();
        let now = self.session(pc).map(|session| session.remote_ip_addrs()).unwrap_or_default();
        for addr in now.into_iter().chain(self.known_addrs(pc)) {
            if !addrs.contains(&addr) && self.is_unlock_local_ip(pc, addr.ip()) {
                addrs.push(addr);
            }
        }
        addrs.truncate(MAX_ADDRS);
        addrs
    }

    /// Tells `session`'s PC of the key this app's share sheet has for it, or that it has
    /// none any more. At each connection, which is what keeps the key from running out.
    pub(crate) async fn tell_send_helper(&self, session: &Session) {
        let pc = session.peer;
        if !self.offers(&pc, CAP).unwrap_or(false) {
            return;
        }
        let telling = lock(&self.send_helpers.telling).entry(pc).or_default().clone();
        let _turn = telling.lock().await;
        // Read only now: whatever changed while this waited is what the PC has to hear.
        let env = match self.store.own_send_helper(&pc) {
            Ok(Some(Some(key))) => Envelope::new(types::SEND_HELPER_SET, &SendHelperSet { key: key.0 }),
            Ok(Some(None)) => Ok(Envelope::empty(types::SEND_HELPER_CLEAR)),
            Ok(None) => return,
            Err(e) => {
                tracing::warn!(error = %e, "can't read whether the share sheet has a key");
                return;
            }
        };
        let Ok(env) = env else { return };
        #[cfg(feature = "test-support")]
        self.holds.pass("share_key.read").await;
        let clears = env.t == types::SEND_HELPER_CLEAR;
        let told = match session.request(env, REQUEST_TIMEOUT).await {
            Ok(reply) => reply.expect(types::OK).map_err(Error::from),
            Err(e) => Err(e),
        };
        match told {
            Ok(()) if clears => {
                #[cfg(feature = "test-support")]
                self.holds.pass("share_key.cleared").await;
                if let Err(e) = self.store.forget_own_send_helper(&pc) {
                    tracing::debug!(error = %e, "can't note that a PC dropped a key");
                }
            }
            Ok(()) => {}
            Err(e) => {
                tracing::warn!(peer = %pc.short(), error = %e, "a PC didn't take the share sheet's key")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_holds_for_30_days_after_the_app_connected() {
        const DAY: i64 = 24 * 60 * 60;
        assert!(holds(1000, 1000) && holds(1000, 1000 + 30 * DAY - 1));
        assert!(!holds(1000, 1000 + 30 * DAY));
        // A clock that was set back takes nothing away.
        assert!(holds(1000 + DAY, 1000));
    }

    #[test]
    fn ten_texts_and_links_a_minute() {
        let start = Instant::now();
        let mut notes = VecDeque::new();
        for i in 0..NOTES_A_MINUTE {
            assert!(may_note(&mut notes, start + Duration::from_secs(i as u64)));
        }
        assert!(!may_note(&mut notes, start + Duration::from_secs(59)));
        assert!(may_note(&mut notes, start + Duration::from_secs(60)), "the first is a minute old");
        assert!(!may_note(&mut notes, start + Duration::from_secs(60)));
    }
}
