// SPDX-License-Identifier: MPL-2.0
//! What an iPhone does when a PC rings its doorbell (docs/protocol/doorbell.md): its
//! system gives the app about ten seconds, so it doesn't connect as it does when it's
//! opened. It visits: over a protocol name of its own it asks the PC what waits, takes
//! what's small, and goes back to sleep.
//!
//! A visit is no session. The PC goes on showing the iPhone as asleep, and nothing that
//! happens when a device connects or leaves happens for it.

use std::time::Instant;

use nectarlink_protocol::{
    ALPN_VISIT,
    messages::{DoorbellVisit, DoorbellWaiting, Ping},
};

use super::*;
use crate::{
    QueueItem, QueueKind, QueueStatus,
    session::rules::{InVisit, rules_of},
};

/// What one visit hands over at most. More takes longer than the system gives the app.
pub const VISIT_BYTES: u64 = 2 * 1024 * 1024;
/// What an iPhone answers to a transfer that's more than that: it goes on waiting.
pub(crate) const LATER: &str = "DOORBELL_LATER";
/// The longest a PC keeps a visit open, whatever the iPhone does.
const HOSTED_FOR: Duration = Duration::from_secs(20);
/// How long a visitor has to say what it wants.
const GREET_WITHIN: Duration = Duration::from_secs(5);
/// The visits a PC takes from one iPhone in a minute. It rings far less often.
const VISITS_A_MINUTE: usize = 6;
/// How long an iPhone that leaves waits for the PC to stop.
const ENOUGH_WITHIN: Duration = Duration::from_millis(500);
/// How long the iPhone has to say that it got everything.
const LAST_WORD_WITHIN: Duration = Duration::from_secs(2);
/// Why a PC ends a visit: it handed over all there was.
const VISITED: &[u8] = b"visited";

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The visits going on, by the other device: on a PC its visitors, on an iPhone the
    /// PC it visits. Never among the node's sessions.
    now: Mutex<HashMap<DeviceId, Arc<Session>>>,
    /// Ends the visit this iPhone is making.
    making: Mutex<CancellationToken>,
    /// On a PC: what each visitor is getting.
    handing: Mutex<HashMap<DeviceId, Arc<Handing>>>,
    /// On a PC: when each iPhone's last ones began.
    lately: Mutex<HashMap<DeviceId, std::collections::VecDeque<Instant>>>,
}

/// What a PC hands over in one visit.
#[derive(Debug, Default)]
struct Handing {
    /// The transfer that's on its way now.
    transfer: Mutex<Option<String>>,
    /// The iPhone wants nothing more.
    enough: std::sync::atomic::AtomicBool,
    /// Held while a text, link or note is out and its answer isn't here: cut off then, nobody
    /// could tell whether it arrived.
    unanswered: tokio::sync::Mutex<()>,
}

/// Notes a visit at `now`; false when there were too many in the last minute.
fn may_visit(lately: &mut std::collections::VecDeque<Instant>, now: Instant) -> bool {
    while lately.front().is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60)) {
        lately.pop_front();
    }
    let may = lately.len() < VISITS_A_MINUTE;
    if may {
        lately.push_back(now);
    }
    may
}

/// What a visit found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Visit {
    /// Texts, links, notes and files that came with it. Each was told as when connected.
    pub received: u32,
    /// Files that still wait, too big for a visit, and their size together.
    pub files: u32,
    pub bytes: u64,
    /// The names of the first of them.
    pub names: Vec<String>,
    /// The PC's user looks for this iPhone.
    pub ring: bool,
    /// The PC's lock screen waits for this iPhone.
    pub unlock: bool,
}

/// Which of the waiting `items`, in their order, go along now, and what to say of the
/// rest. The chat's notes, of these sizes, go first.
fn plan(items: &[QueueItem], notes: &[u64]) -> (Vec<String>, DoorbellWaiting) {
    let mut now = Vec::new();
    let mut waiting = DoorbellWaiting::default();
    let mut room = VISIT_BYTES;
    let mut fitting = 0;
    // They go in order, so the first that doesn't fit holds up the others.
    while let Some(left) = notes.get(fitting).and_then(|bytes| room.checked_sub(*bytes)) {
        room = left;
        fitting += 1;
    }
    for item in items.iter().filter(|item| item.status == QueueStatus::Waiting) {
        // It needs the app on screen.
        if item.kind == QueueKind::CameraRequest {
            continue;
        }
        // One that's too big holds up none of the small ones behind it.
        if item.bytes_total <= room {
            room -= item.bytes_total;
            now.push(item.id.clone());
            continue;
        }
        waiting.files = waiting.files.saturating_add(item.files_total.max(1));
        waiting.bytes = waiting.bytes.saturating_add(item.bytes_total);
        let free = DoorbellWaiting::MAX_NAMES.saturating_sub(waiting.names.len());
        waiting.names.extend(item.files.iter().take(free).map(|file| transfer::safe_file_name(&file.name)));
    }
    waiting.coming = u32::try_from(now.len() + fitting).unwrap_or(u32::MAX);
    (now, waiting)
}

impl Shared {
    /// What the transfer `id` to `peer` goes over: its session, or the visit it's making if
    /// that's what the visit hands over now.
    pub(crate) fn carrier(&self, peer: &DeviceId, id: &str) -> Option<Arc<Session>> {
        self.session(peer).or_else(|| {
            let handing = lock(&self.visits.handing).get(peer).cloned();
            let handed = handing.is_some_and(|now| lock(&now.transfer).as_deref() == Some(id));
            self.visit_with(peer).filter(|_| handed)
        })
    }

    fn visit_with(&self, peer: &DeviceId) -> Option<Arc<Session>> {
        lock(&self.visits.now).get(peer).filter(|visit| visit.is_alive()).cloned()
    }

    /// Whether what `peer` sends now comes with a visit, where more than
    /// [`VISIT_BYTES`] can't arrive.
    pub(crate) fn is_visiting(&self, peer: &DeviceId) -> bool {
        self.session(peer).is_none() && self.visit_with(peer).is_some()
    }

    fn begin_visit(self: &Arc<Self>, conn: Connection, dialer: DeviceId, streams: Streams) -> Arc<Session> {
        let weak = Arc::downgrade(self);
        let visit = Session::spawn(self, conn, dialer, streams, false, false, move |ended| {
            if let Some(shared) = weak.upgrade() {
                let mut now = lock(&shared.visits.now);
                if now.get(&ended.peer).is_some_and(|visit| Arc::ptr_eq(visit, &ended)) {
                    now.remove(&ended.peer);
                    lock(&shared.visits.handing).remove(&ended.peer);
                }
            }
        });
        let before = {
            let mut now = lock(&self.visits.now);
            lock(&self.visits.handing).remove(&visit.peer);
            now.insert(visit.peer, visit.clone())
        };
        if let Some(before) = before {
            before.close(CLOSE_DUPLICATE, b"another visit");
        }
        visit.start_visit();
        visit
    }

    /// Ends every visit: this device's app is on screen now, or the node stops.
    pub(super) fn end_visits(&self) {
        lock(&self.visits.making).cancel();
        let visits: Vec<_> = lock(&self.visits.now).values().cloned().collect();
        for visit in visits {
            visit.close(CLOSE_NORMAL, self.stopping_reason());
        }
    }

    /// On a PC: ends the visits that aren't allowed any more, now that "USB only" is on.
    pub(super) fn recheck_visits(&self) {
        let visits: Vec<_> = lock(&self.visits.now).values().cloned().collect();
        for visit in visits.iter().filter(|visit| !self.is_connection_still_allowed(&visit.conn)) {
            visit.close(CLOSE_NORMAL, USB_ONLY);
        }
    }

    /// On an iPhone: ends the visit it's making, now that its app is on screen or its time is
    /// up. Asks the PC first to stop, so that no text or link is cut off before the PC heard
    /// that it arrived: it would neither send it again nor know.
    pub(super) async fn leave_visits(&self) {
        let visits: Vec<_> = lock(&self.visits.now).values().cloned().collect();
        for visit in visits {
            let _ = visit.request(Envelope::empty(types::DOORBELL_ENOUGH), ENOUGH_WITHIN).await;
        }
        self.end_visits();
    }

    /// Whether this device takes message `t` in a visit.
    pub(crate) fn visit_takes(&self, t: &str) -> bool {
        visit_takes(t, self.sleeps_here())
    }

    /// The same for a stream of service `svc`.
    pub(crate) fn visit_takes_stream(&self, svc: &str) -> bool {
        use nectarlink_protocol::messages::{clip, files};
        self.sleeps_here() && (svc == files::SERVICE || svc == clip::SERVICE)
    }

    /// `peer` was unpaired, or its doorbell taken away: a visit of its ends.
    pub(crate) fn end_visit(&self, peer: &DeviceId) {
        lock(&self.visits.lately).remove(peer);
        if let Some(visit) = self.visit_with(peer) {
            visit.close(CLOSE_NORMAL, UNPAIRED);
        }
    }
}

/// Whether a side takes message `t` in a visit: a PC only the question what waits, an
/// iPhone (`sleeps`) only what can be queued for it. Each still goes through its own checks.
pub(crate) fn visit_takes(t: &str, sleeps: bool) -> bool {
    match rules_of(t).map_or(InVisit::Nobody, |rules| rules.visit) {
        InVisit::Nobody => false,
        InVisit::Pc => !sleeps,
        InVisit::IPhone => sleeps,
        InVisit::Both => true,
    }
}

type Streams = (iroh::endpoint::SendStream, iroh::endpoint::RecvStream);

// ---- The PC ----

/// Accepts `nectarlink-visit/0` connections of paired iPhones whose doorbell is set up.
#[derive(Debug, Clone)]
pub(super) struct VisitProtocol(pub(super) Weak<Shared>);

impl ProtocolHandler for VisitProtocol {
    async fn on_accepting(&self, accepting: Accepting) -> Result<Connection, AcceptError> {
        accept_in_time(accepting).await
    }

    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        let peer = crate::device_id(&conn.remote_id());
        if !shared.store.is_paired(&peer).unwrap_or(false) {
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), UNPAIRED);
            // Not as an error: iroh's router writes a warning for each, and anyone can
            // cause as many as they like.
            return Ok(());
        }
        if !shared.doorbell_is_set(&peer) {
            tracing::debug!(peer = %peer.short(), "refusing a visit: no doorbell is set up with this device");
            conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), b"no doorbell");
            return Err(AcceptError::from_err(Error::Denied));
        }
        if !may_visit(lock(&shared.visits.lately).entry(peer).or_default(), Instant::now()) {
            tracing::warn!(peer = %peer.short(), "refusing a visit: too many in a minute");
            conn.close(VarInt::from_u32(ErrorCode::Busy.close_code()), b"too often");
            return Err(AcceptError::from_err(Error::Denied));
        }
        // The same rules as for a session: not while stopping, not with reconnecting
        // turned off for it, and only over the networks this device may use.
        let Some(_handshake) = shared.begin_handshake(peer, &conn) else {
            return Err(AcceptError::from_err(Error::Declined));
        };
        if !shared.wait_connection_allowed(&conn).await {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), shared.path_refusal(&peer));
            return Err(AcceptError::from_err(Error::Offline));
        }
        let Ok(Ok(streams)) = tokio::time::timeout(GREET_WITHIN, conn.accept_bi()).await else {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), b"nothing asked");
            return Err(AcceptError::from_err(Error::Timeout));
        };
        tracing::info!(peer = %peer.short(), "a visit from an iPhone whose doorbell rang");
        let visit = shared.begin_visit(conn.clone(), peer, streams);
        if tokio::time::timeout(HOSTED_FOR, conn.closed()).await.is_err() {
            visit.close(CLOSE_NORMAL, b"too long");
        }
        Ok(())
    }
}

/// Answers `doorbell.visit`: what waits, then what's small, one after another.
pub(crate) async fn answer(shared: &Arc<Shared>, visit: &Arc<Session>, env: &Envelope) -> Result<()> {
    let peer = visit.peer;
    let is_visit = shared.visit_with(&peer).is_some_and(|now| Arc::ptr_eq(&now, visit));
    if !is_visit || !shared.doorbell_is_set(&peer) {
        let refusal = Envelope::error(ErrorCode::Unsupported, "not a visit");
        return visit.send(refusal.reply_to(env.id)).await;
    }
    // Older ones ask without a body.
    let takes_notes = env.body::<DoorbellVisit>().unwrap_or_default().notes;
    let notes = if takes_notes { shared.store.waiting_note_sizes(&peer)? } else { Vec::new() };
    let mut items = shared.store.list_send_queue(Some(&peer))?;
    items.retain(|item| !shared.store.is_send_paused(&item.id).unwrap_or(false));
    let (now, mut waiting) = plan(&items, &notes);
    let wants = shared.doorbell_wants(&peer);
    (waiting.ring, waiting.unlock) = (wants.ring, wants.unlock);
    // Before the answer: the iPhone may leave right after it.
    let handing = Arc::new(Handing::default());
    let asked_before = match lock(&shared.visits.handing).entry(peer) {
        std::collections::hash_map::Entry::Vacant(free) => {
            free.insert(handing.clone());
            false
        }
        std::collections::hash_map::Entry::Occupied(_) => true,
    };
    if asked_before {
        // Each question would set another round of handing over going.
        let refusal = Envelope::error(ErrorCode::Busy, "asked already");
        return visit.send(refusal.reply_to(env.id)).await;
    }
    visit.send(Envelope::new(types::DOORBELL_WAITING, &waiting)?.reply_to(env.id)).await?;
    shared.visited(&peer);
    let (shared, visit) = (shared.clone(), visit.clone());
    tokio::spawn(async move {
        let notes = if takes_notes { hand_over_notes(&shared, &visit, &handing).await } else { Notes::Went };
        let mut ended = notes == Notes::Ended;
        for id in &now {
            if ended || !goes_on(&shared, &visit) {
                break;
            }
            ended = !hand_over(&shared, &visit, &handing, id).await;
        }
        let waits = |id: &String| {
            let item = shared.store.get_queue_item(id);
            matches!(item, Ok(Some((item, ..))) if item.status == QueueStatus::Waiting)
        };
        let note_waits =
            || takes_notes && shared.store.waiting_note_sizes(&peer).is_ok_and(|n| !n.is_empty());
        let cut_off = ended || !visit.is_alive();
        if (cut_off && now.iter().any(waits)) || ((cut_off || notes == Notes::TooMany) && note_waits()) {
            shared.visit_broke_off(&peer);
        }
        if ended {
            // The iPhone closes it.
            return;
        }
        // Closing doesn't wait for what's still on its way out, the answer above included:
        // once this one is answered the iPhone has it all.
        if let Ok(last) = Envelope::new(types::PING, &Ping { ts: 0 }) {
            let _ = visit.request(last, LAST_WORD_WITHIN).await;
        }
        visit.close(CLOSE_NORMAL, VISITED);
    });
    Ok(())
}

/// Whether a visit may be handed more. Not once its app was opened, so the rest goes over the
/// session; or its doorbell or its pairing ended; or the connection is one that isn't allowed
/// any more.
fn goes_on(shared: &Shared, visit: &Session) -> bool {
    visit.is_alive()
        && shared.session(&visit.peer).is_none()
        && shared.doorbell_is_set(&visit.peer)
        && shared.is_connection_still_allowed(&visit.conn)
}

/// What came of handing over the chat's notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Notes {
    /// All that could go now went.
    Went,
    /// More than a visit takes: the next one goes on.
    TooMany,
    /// The iPhone wants nothing more.
    Ended,
}

/// Sends the notes that wait, one after another, each after the answer to the one before,
/// and the deletes the iPhone is owed. One that gets no answer goes on waiting and is sent
/// again under the same ID (`crate::chat`).
async fn hand_over_notes(shared: &Arc<Shared>, visit: &Arc<Session>, handing: &Handing) -> Notes {
    // The task that found nobody to send to may still be about to end.
    let _turn = loop {
        if !goes_on(shared, visit) {
            return Notes::Went;
        }
        if let Some(turn) = crate::chat::Turn::take(shared, visit.peer) {
            break turn;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let mut room = VISIT_BYTES;
    while goes_on(shared, visit) {
        let _unanswered = handing.unanswered.lock().await;
        if handing.enough.load(std::sync::atomic::Ordering::Acquire) {
            return Notes::Ended;
        }
        match crate::chat::send_next(shared, visit).await {
            Ok(Some(bytes)) => match room.checked_sub(bytes) {
                Some(left) => room = left,
                None => return Notes::TooMany,
            },
            Ok(None) => return Notes::Went,
            Err(error) => {
                tracing::debug!(peer = %visit.peer.short(), %error, "a note goes on waiting");
                return Notes::Went;
            }
        }
    }
    Notes::Went
}

/// Answers `doorbell.enough` once no text, link or note is without its answer. A transfer goes on
/// later from where it stopped, so it isn't waited for.
pub(crate) fn enough(shared: &Arc<Shared>, visit: &Arc<Session>, env: &Envelope) {
    let handing = lock(&shared.visits.handing).get(&visit.peer).cloned();
    let (visit, id) = (visit.clone(), env.id);
    // The answer that's waited for comes through the same reader as this did.
    tokio::spawn(async move {
        if let Some(handing) = handing {
            handing.enough.store(true, std::sync::atomic::Ordering::Release);
            let _ = handing.unanswered.lock().await;
        }
        let _ = visit.send(Envelope::empty(types::OK).reply_to(id)).await;
    });
}

/// Sends one waiting item. It stays waiting if the visit ends before it's over. False when
/// the iPhone wants nothing more.
async fn hand_over(shared: &Arc<Shared>, visit: &Arc<Session>, handing: &Handing, id: &str) -> bool {
    let unanswered = handing.unanswered.lock().await;
    if handing.enough.load(std::sync::atomic::Ordering::Acquire) {
        return false;
    }
    // Removed, or sent another way, since the visit began.
    let Ok(Some((item, ..))) = shared.store.get_queue_item(id) else { return true };
    // The queue's own worker is on it: its app was opened this moment.
    let Some(mut lane) = hold_lane(shared, visit.peer, item.kind) else { return true };
    let Ok(Some((item, payload, blob, _))) = shared.store.get_queue_item(id) else { return true };
    if item.status != QueueStatus::Waiting {
        return true;
    }
    match payload {
        crate::QueuePayload::Files { .. }
        | crate::QueuePayload::Folder { .. }
        | crate::QueuePayload::HandoffDocument { .. }
        | crate::QueuePayload::Recording { .. } => {
            drop(unanswered);
            *lock(&handing.transfer) = Some(item.id.clone());
            transfer::deliver_queued_files(shared, &item, &payload, &mut lane).await;
            *lock(&handing.transfer) = None;
        }
        _ => deliver_queued_rpc(shared, visit, &item, &payload, blob).await,
    }
    true
}

// ---- The iPhone ----

impl Node {
    /// On an iPhone whose app its system woke because `pc` rang: asks `pc` what waits,
    /// takes what's small and returns, all within `within`. For a node that's suspended,
    /// which it stays; one that isn't is connected already or about to be
    /// ([`Error::Declined`]). [`Node::resume`] ends it at once ([`Error::Cancelled`]):
    /// what was on its way goes on over the session.
    pub async fn visit(&self, pc: DeviceId, within: Duration) -> Result<Visit> {
        let shared = &self.shared;
        let until = tokio::time::Instant::now() + within;
        if !shared.store.is_paired(&pc)? {
            return Err(Error::NotPaired);
        }
        let stopped = {
            let mut making = lock(&shared.visits.making);
            making.cancel();
            *making = CancellationToken::new();
            making.clone()
        };
        if !shared.wake_for_a_visit().await {
            return Err(Error::Declined);
        }
        let found = tokio::select! {
            () = stopped.cancelled() => Err(Error::Cancelled),
            found = shared.make_visit(pc, until) => found,
        };
        shared.leave_visits().await;
        let store = shared.clone();
        let _ = tokio::task::spawn_blocking(move || store.store.checkpoint()).await;
        found
    }
}

impl Shared {
    async fn make_visit(self: &Arc<Self>, pc: DeviceId, until: tokio::time::Instant) -> Result<Visit> {
        let ask = async {
            let addr = EndpointAddr::new(crate::public_key(&pc)?);
            let conn = self.endpoint.connect(addr, ALPN_VISIT).await.map_err(crate::error::net)?;
            if !self.wait_connection_allowed(&conn).await {
                conn.close(VarInt::from_u32(CLOSE_NORMAL), self.path_refusal(&pc));
                return Err(Error::Offline);
            }
            let streams = conn.open_bi().await.map_err(crate::error::net)?;
            let visit = self.begin_visit(conn, self.id, streams);
            let ask = Envelope::new(types::DOORBELL_VISIT, &DoorbellVisit { notes: true })?;
            let reply = visit.request(ask, REQUEST_TIMEOUT).await?;
            let waiting: DoorbellWaiting = reply.expect_body(types::DOORBELL_WAITING)?;
            if !waiting.is_valid() {
                return Err(Error::Protocol("invalid doorbell.waiting".into()));
            }
            Ok((visit, waiting))
        };
        let (visit, waiting) = tokio::time::timeout_at(until, ask).await.unwrap_or(Err(Error::Timeout))?;
        // The PC ends the visit once it handed everything over. When time is up first, the
        // rest comes later, and what the PC said is still worth telling.
        let _ = tokio::time::timeout_at(until, visit.conn.closed()).await;
        Ok(Visit {
            received: if visit.closed_because(VISITED) { waiting.coming } else { 0 },
            files: waiting.files,
            bytes: waiting.bytes,
            names: waiting.names,
            ring: waiting.ring,
            unlock: waiting.unlock,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_visits_a_minute() {
        let start = Instant::now();
        let mut lately = Default::default();
        for i in 0..VISITS_A_MINUTE as u64 {
            assert!(may_visit(&mut lately, start + Duration::from_secs(i)));
        }
        assert!(!may_visit(&mut lately, start + Duration::from_secs(59)));
        assert!(may_visit(&mut lately, start + Duration::from_secs(60)));
    }

    fn item(id: &str, kind: QueueKind, bytes: u64, names: &[&str]) -> QueueItem {
        let file = |name: &&str| crate::QueuedFileSpec {
            path: Default::default(),
            uri: None,
            name: (*name).into(),
            folder: None,
            size: bytes,
            mtime_ms: 0,
            staged: false,
            resolved: false,
            blake3: None,
        };
        QueueItem {
            id: id.into(),
            seq: 0,
            peer: DeviceId([2; 32]),
            peer_name: "iPhone".into(),
            kind,
            status: QueueStatus::Waiting,
            created_at: 0,
            expires_at: 0,
            attempts: 0,
            title: String::new(),
            detail: String::new(),
            bytes_total: bytes,
            bytes_done: 0,
            files_total: names.len() as u32,
            files_done: 0,
            files: names.iter().map(file).collect(),
            started: false,
        }
    }

    #[test]
    fn a_visit_takes_whats_small_and_tells_of_the_rest() {
        const MB: u64 = 1024 * 1024;
        let failed = QueueItem {
            status: QueueStatus::Failed { why: "no".into() },
            ..item("failed", QueueKind::Link, 0, &[])
        };
        let items = [
            item("film", QueueKind::Files, 2400 * MB, &["film.mp4"]),
            item("link", QueueKind::Link, 0, &[]),
            failed,
            item("note", QueueKind::Files, MB, &["note.txt"]),
            item("camera", QueueKind::CameraRequest, 0, &[]),
            item("photos", QueueKind::Folder, 40 * MB, &["a.jpg", "b.jpg", "c.jpg"]),
            item("second", QueueKind::Files, MB, &["second.txt"]),
            item("third", QueueKind::Files, 1, &["third.txt"]),
            item("text", QueueKind::Clipboard, 0, &[]),
        ];
        let (now, waiting) = plan(&items, &[]);
        assert_eq!(now, ["link", "note", "second", "text"]);
        assert_eq!((waiting.coming, waiting.files, waiting.bytes), (4, 5, 2440 * MB + 1));
        assert_eq!(waiting.names, ["film.mp4", "a.jpg", "b.jpg"]);
        assert!(waiting.is_valid());

        let (now, waiting) = plan(&[], &[]);
        assert!(now.is_empty() && waiting == DoorbellWaiting::default());

        // Notes go first, and take their room from what comes after them.
        let (now, waiting) = plan(&items, &[100, 20]);
        assert_eq!(
            (now.as_slice(), waiting.coming),
            (&["link", "note", "third", "text"].map(String::from)[..], 6)
        );
        // More of them than a visit takes: the rest stays, in order.
        let (now, waiting) = plan(&items[1..2], &[MB, MB, 1, 1]);
        assert_eq!((now.len(), waiting.coming, waiting.files), (1, 3, 0));
    }
}
