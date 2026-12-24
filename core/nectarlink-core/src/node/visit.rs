// SPDX-License-Identifier: MPL-2.0
//! What an iPhone does when a PC rings its doorbell (docs/protocol/doorbell.md): its
//! system gives the app about ten seconds, so it doesn't connect as it does when it's
//! opened. It visits: over a protocol name of its own it asks the PC what waits, takes
//! what's small, and goes back to sleep.
//!
//! A visit is no session. The PC goes on showing the iPhone as asleep, and nothing that
//! happens when a device connects or leaves happens for it.

use nectarlink_protocol::{ALPN_VISIT, messages::DoorbellWaiting};

use super::*;
use crate::{QueueItem, QueueKind, QueueStatus};

/// What one visit hands over at most. More takes longer than the system gives the app.
pub const VISIT_BYTES: u64 = 2 * 1024 * 1024;
/// The longest a PC keeps a visit open, whatever the iPhone does.
const HOSTED_FOR: Duration = Duration::from_secs(20);
/// How long a visitor has to say what it wants.
const GREET_WITHIN: Duration = Duration::from_secs(5);
/// Why a PC ends a visit: it handed over all there was.
const VISITED: &[u8] = b"visited";

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The visits going on, by the other device: on a PC its visitors, on an iPhone the
    /// PC it visits. Never among the node's sessions.
    now: Mutex<HashMap<DeviceId, Arc<Session>>>,
    /// Ends the visit this iPhone is making.
    making: Mutex<CancellationToken>,
}

/// What a visit found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Visit {
    /// Texts, links and files that came with it. Each was told as when connected.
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
/// rest.
fn plan(items: &[QueueItem]) -> (Vec<String>, DoorbellWaiting) {
    let mut now = Vec::new();
    let mut waiting = DoorbellWaiting::default();
    let mut room = VISIT_BYTES;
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
    waiting.coming = u32::try_from(now.len()).unwrap_or(u32::MAX);
    (now, waiting)
}

impl Shared {
    /// What files to `peer` go over: its session, or the visit it's making.
    pub(crate) fn carrier(&self, peer: &DeviceId) -> Option<Arc<Session>> {
        self.session(peer).or_else(|| self.visit_with(peer))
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
        let visit = Session::spawn(self, conn, dialer, streams, false, move |ended| {
            if let Some(shared) = weak.upgrade() {
                let mut now = lock(&shared.visits.now);
                if now.get(&ended.peer).is_some_and(|visit| Arc::ptr_eq(visit, &ended)) {
                    now.remove(&ended.peer);
                }
            }
        });
        if let Some(before) = lock(&self.visits.now).insert(visit.peer, visit.clone()) {
            before.close(CLOSE_DUPLICATE, b"another visit");
        }
        visit.start();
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

    /// `peer` was unpaired, or its doorbell taken away: a visit of its ends.
    pub(crate) fn end_visit(&self, peer: &DeviceId) {
        if let Some(visit) = self.visit_with(peer) {
            visit.close(CLOSE_NORMAL, UNPAIRED);
        }
    }
}

type Streams = (iroh::endpoint::SendStream, iroh::endpoint::RecvStream);

// ---- The PC ----

/// Accepts `nectarlink-visit/0` connections of paired iPhones whose doorbell is set up.
#[derive(Debug, Clone)]
pub(super) struct VisitProtocol(pub(super) Weak<Shared>);

impl ProtocolHandler for VisitProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        let peer = crate::device_id(&conn.remote_id());
        if !shared.store.is_paired(&peer).unwrap_or(false) {
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), UNPAIRED);
            return Err(AcceptError::from_err(Error::NotPaired));
        }
        if !shared.doorbell_is_set(&peer) {
            tracing::debug!(peer = %peer.short(), "refusing a visit: no doorbell is set up with this device");
            conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), b"no doorbell");
            return Err(AcceptError::from_err(Error::Denied));
        }
        // The same rules as for a session: not while stopping, not with reconnecting
        // turned off for it, and only over the networks this device may use.
        let Some(_handshake) = shared.begin_handshake(peer, &conn) else {
            return Err(AcceptError::from_err(Error::Declined));
        };
        if !shared.wait_connection_allowed(&conn).await {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), shared.path_refusal());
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
    let (now, mut waiting) = plan(&shared.store.list_send_queue(Some(&peer))?);
    let wants = shared.doorbell_wants(&peer);
    (waiting.ring, waiting.unlock) = (wants.ring, wants.unlock);
    visit.send(Envelope::new(types::DOORBELL_WAITING, &waiting)?.reply_to(env.id)).await?;
    shared.visited(peer);
    shared.emit(NodeEvent::Visited { device: peer });
    let (shared, visit) = (shared.clone(), visit.clone());
    tokio::spawn(async move {
        for id in now {
            // Its app was opened meanwhile: the rest goes over the session.
            if !visit.is_alive() || shared.session(&peer).is_some() {
                break;
            }
            hand_over(&shared, &visit, &id).await;
        }
        visit.close(CLOSE_NORMAL, VISITED);
    });
    Ok(())
}

/// Sends one waiting item. It stays waiting if the visit ends before it's over.
async fn hand_over(shared: &Arc<Shared>, visit: &Arc<Session>, id: &str) {
    // Removed, or sent another way, since the visit began.
    let Ok(Some((item, payload, blob, _))) = shared.store.get_queue_item(id) else { return };
    if item.status != QueueStatus::Waiting {
        return;
    }
    match payload {
        crate::QueuePayload::Files { .. }
        | crate::QueuePayload::Folder { .. }
        | crate::QueuePayload::HandoffDocument { .. }
        | crate::QueuePayload::Recording { .. } => {
            transfer::deliver_queued_files(shared, &item, &payload).await;
        }
        _ => deliver_queued_rpc(shared, visit, &item, &payload, blob).await,
    }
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
            found = tokio::time::timeout_at(until, shared.make_visit(pc)) => found.unwrap_or(Err(Error::Timeout)),
        };
        if let Some(visit) = shared.visit_with(&pc) {
            visit.close(CLOSE_NORMAL, SLEEPING);
        }
        let store = shared.clone();
        let _ = tokio::task::spawn_blocking(move || store.store.checkpoint()).await;
        found
    }
}

impl Shared {
    async fn make_visit(self: &Arc<Self>, pc: DeviceId) -> Result<Visit> {
        let addr = EndpointAddr::new(crate::public_key(&pc)?);
        let conn = self.endpoint.connect(addr, ALPN_VISIT).await.map_err(crate::error::net)?;
        if !self.wait_connection_allowed(&conn).await {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), self.path_refusal());
            return Err(Error::Offline);
        }
        let streams = conn.open_bi().await.map_err(crate::error::net)?;
        let visit = self.begin_visit(conn.clone(), self.id, streams);
        let reply = visit.request(Envelope::empty(types::DOORBELL_VISIT), REQUEST_TIMEOUT).await?;
        let waiting: DoorbellWaiting = reply.expect_body(types::DOORBELL_WAITING)?;
        if !waiting.is_valid() {
            return Err(Error::Protocol("invalid doorbell.waiting".into()));
        }
        // The PC ends the visit once it handed everything over.
        conn.closed().await;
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

    fn item(id: &str, kind: QueueKind, bytes: u64, names: &[&str]) -> QueueItem {
        let file = |name: &&str| crate::QueuedFileSpec {
            path: Default::default(),
            uri: None,
            name: (*name).into(),
            folder: None,
            size: bytes,
            mtime_ms: 0,
            staged: false,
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
        }
    }

    #[test]
    fn a_visit_takes_whats_small_and_tells_of_the_rest() {
        const MB: u64 = 1024 * 1024;
        let failed = QueueItem {
            status: QueueStatus::Failed { error: "no".into() },
            ..item("failed", QueueKind::Link, 0, &[])
        };
        let (now, waiting) = plan(&[
            item("film", QueueKind::Files, 2400 * MB, &["film.mp4"]),
            item("link", QueueKind::Link, 0, &[]),
            failed,
            item("note", QueueKind::Files, MB, &["note.txt"]),
            item("camera", QueueKind::CameraRequest, 0, &[]),
            item("photos", QueueKind::Folder, 40 * MB, &["a.jpg", "b.jpg", "c.jpg"]),
            item("second", QueueKind::Files, MB, &["second.txt"]),
            item("third", QueueKind::Files, 1, &["third.txt"]),
            item("text", QueueKind::Clipboard, 0, &[]),
        ]);
        assert_eq!(now, ["link", "note", "second", "text"]);
        assert_eq!((waiting.coming, waiting.files, waiting.bytes), (4, 5, 2440 * MB + 1));
        assert_eq!(waiting.names, ["film.mp4", "a.jpg", "b.jpg"]);
        assert!(waiting.is_valid());

        let (now, waiting) = plan(&[]);
        assert!(now.is_empty() && waiting == DoorbellWaiting::default());
    }
}
