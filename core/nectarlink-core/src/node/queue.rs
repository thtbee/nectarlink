// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Waits until `check` returns `Some`, checking again each time `notify` wakes
/// its waiters, and gives up (`None`) at `deadline` or on `cancel`.
///
/// The wake-up is registered before each check, so a `notify_waiters` that
/// lands between a failed check and the wait is not lost.
pub(crate) async fn wait_until_notified<T>(
    notify: &Notify,
    deadline: tokio::time::Instant,
    cancel: &CancellationToken,
    mut check: impl FnMut() -> Option<T>,
) -> Option<T> {
    loop {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(found) = check() {
            return Some(found);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::select! {
            () = &mut notified => {}
            () = cancel.cancelled() => return None,
            () = tokio::time::sleep_until(deadline) => {}
        }
    }
}

impl Shared {
    /// Drops what waited in the send queue as long as it may, and tells the apps.
    /// Returns how many items that were.
    pub(crate) fn expire_queue(&self, now_ms: i64) -> Result<usize> {
        let expired = self.store.expire_queue_items(now_ms)?;
        if expired.is_empty() {
            return Ok(0);
        }
        self.emit(NodeEvent::QueueChanged);
        let count = expired.len();
        lock(&self.dropped_unheard).extend(expired.into_iter().filter(|e| e.sleeps));
        // Nobody listens yet right after the start.
        if self.events.receiver_count() > 0 {
            self.tell_unheard_drops();
        }
        Ok(count)
    }

    /// Of a device that sleeps, the user hears what never reached it: it may not have
    /// been opened for all that time. For the others the queue shows it.
    pub(super) fn tell_unheard_drops(&self) {
        let dropped = std::mem::take(&mut *lock(&self.dropped_unheard));
        for crate::store::ExpiredItem { item, link, sleeps } in dropped {
            // Stale by nature, and nobody waits for them.
            let passing = matches!(item.kind, crate::QueueKind::TaskNotify | crate::QueueKind::CameraRequest);
            if sleeps && !passing {
                self.emit(NodeEvent::QueueDropped { item, link });
            }
        }
    }
}

/// Holds a lane of `peer`'s queue while something but its own worker takes from it (a visit).
/// `None` while it's worked on.
pub(super) fn hold_lane(shared: &Arc<Shared>, peer: DeviceId, kind: crate::QueueKind) -> Option<LaneTurn> {
    let lane = kind.lane();
    lock(&shared.queue_active_peers)
        .insert((peer, lane))
        .then(|| LaneTurn::taken(Arc::downgrade(shared), peer, lane))
}

/// A worker's turn on one lane of a device's queue. A paused send gives it to the ones after it
/// ([`Self::give`]) and takes it again when it goes on ([`Self::wait`]), so files still go one
/// after another.
pub(crate) struct LaneTurn {
    weak: Weak<Shared>,
    peer: DeviceId,
    lane: crate::store::QueueLane,
    held: bool,
    /// The paused send, which no other worker may take up ([`Shared::queue_aside`]).
    aside: Option<String>,
}

impl LaneTurn {
    /// For a lane that was just put into [`Shared::queue_active_peers`].
    fn taken(weak: Weak<Shared>, peer: DeviceId, lane: crate::store::QueueLane) -> Self {
        Self { weak, peer, lane, held: true, aside: None }
    }

    /// Lets others go while the send `id` is paused.
    pub(crate) fn give(&mut self, shared: &Shared, id: &str) {
        if !std::mem::take(&mut self.held) {
            return;
        }
        // First, or another worker could begin this one a second time.
        lock(&shared.queue_aside).insert(id.to_owned());
        self.aside = Some(id.to_owned());
        lock(&shared.queue_active_peers).remove(&(self.peer, self.lane));
        shared.queue_notify.notify_waiters();
    }

    /// Takes the turn again if nobody has it. Whether it's held.
    pub(crate) fn take(&mut self, shared: &Shared) -> bool {
        if !self.held && lock(&shared.queue_active_peers).insert((self.peer, self.lane)) {
            self.held = true;
            if let Some(id) = self.aside.take() {
                lock(&shared.queue_aside).remove(&id);
            }
        }
        self.held
    }

    /// Takes the turn again: at once, or right after the send that's on. `false` when something
    /// has to be looked at first: a cancel, another pause, or the node's end.
    pub(crate) async fn wait(
        &mut self,
        shared: &Arc<Shared>,
        cancel: &CancellationToken,
        pause_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> bool {
        if self.take(shared) {
            return true;
        }
        let _next = NextInLane::note(shared, (self.peer, self.lane));
        loop {
            let notified = shared.queue_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.take(shared) {
                return true;
            }
            tokio::select! {
                () = cancel.cancelled() => return false,
                () = shared.cancel.cancelled() => return false,
                Ok(()) = pause_rx.changed() => return false,
                () = &mut notified => {}
                // A worker that stops with nothing left to send doesn't say so.
                () = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
    }
}

impl Drop for LaneTurn {
    fn drop(&mut self) {
        if let Some(shared) = self.weak.upgrade() {
            if self.held {
                lock(&shared.queue_active_peers).remove(&(self.peer, self.lane));
            }
            if let Some(id) = self.aside.take() {
                lock(&shared.queue_aside).remove(&id);
            }
            if shared.session(&self.peer).is_some()
                && shared.store.has_active_queue_for_peer(&self.peer).unwrap_or(false)
            {
                shared.queue_notify.notify_waiters();
            }
        }
    }
}

/// A send that goes on and has the lane's next turn, for as long as this lives.
struct NextInLane<'a> {
    shared: &'a Shared,
    lane: (DeviceId, crate::store::QueueLane),
}

impl<'a> NextInLane<'a> {
    fn note(shared: &'a Shared, lane: (DeviceId, crate::store::QueueLane)) -> Self {
        *lock(&shared.queue_going_on).entry(lane).or_default() += 1;
        Self { shared, lane }
    }
}

impl Drop for NextInLane<'_> {
    fn drop(&mut self) {
        {
            let mut going_on = lock(&self.shared.queue_going_on);
            if let Some(count) = going_on.get_mut(&self.lane) {
                *count -= 1;
                if *count == 0 {
                    going_on.remove(&self.lane);
                }
            }
        }
        // If it didn't take the turn, the others go on.
        self.shared.queue_notify.notify_waiters();
    }
}

/// Deletes clipboard history clips as they pass the age limit, and their
/// Timeline rows. It sleeps until the oldest unpinned clip is due, and is woken
/// when a clip is saved or the limits change. The hour cap only bounds how late
/// it can be after the PC or phone sleeps; there's no steady tick.
pub(super) fn run_clipboard_expiry(owner: Weak<Shared>, wake: Arc<Notify>, cancel: CancellationToken) {
    const IDLE: Duration = Duration::from_secs(3600);
    tokio::spawn(async move {
        loop {
            let wait = {
                let Some(shared) = owner.upgrade() else { break };
                shared.clipboard_history.next_expiry().map_or(IDLE, |at| {
                    let secs = at.saturating_sub(crate::now_unix()).clamp(1, IDLE.as_secs() as i64);
                    Duration::from_secs(secs as u64)
                })
            };
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = wake.notified() => continue,
                _ = tokio::time::sleep(wait) => {}
            }
            let Some(shared) = owner.upgrade() else { break };
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(removed) = shared.clipboard_history.prune() {
                    shared.notify_clipboard_pruned(removed);
                }
            })
            .await;
        }
    });
}

pub(super) fn run_queue_coordinator(weak: Weak<Shared>, cancel: CancellationToken) {
    tokio::spawn(async move {
        loop {
            if cancel.is_cancelled() {
                return;
            }
            let Some(shared) = weak.upgrade() else { return };
            shared.queue_coordinator_ticks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let notify = shared.queue_notify.clone();
            let notified = notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let now_ms = crate::now_unix_ms();
            let _ = shared.expire_queue(now_ms);
            let aside = lock(&shared.queue_aside).clone();
            if let Ok(lanes) = shared.store.lanes_with_waiting_items(now_ms, &aside) {
                for (peer, lane) in lanes {
                    // One that was paused and goes on is next.
                    let taken = lock(&shared.queue_going_on).contains_key(&(peer, lane));
                    if !taken && shared.session(&peer).is_some() {
                        let should_spawn = lock(&shared.queue_active_peers).insert((peer, lane));
                        if should_spawn {
                            let peer_weak = weak.clone();
                            let peer_cancel = cancel.child_token();
                            tokio::spawn(async move {
                                run_peer_queue(peer_weak, peer, lane, peer_cancel).await;
                            });
                        }
                    }
                }
            }
            let online_peers: Vec<DeviceId> = shared.live_sessions().into_iter().map(|s| s.peer).collect();
            // A lane with a worker on it is that worker's to retry; its guard wakes
            // this loop when it stops. Counting its due retries here made this loop
            // spin every 50 ms for as long as the worker stayed busy.
            let busy_lanes = lock(&shared.queue_active_peers).clone();
            let wake = shared.store.next_queue_wake_ms(&online_peers, &busy_lanes, &aside);
            let sleep_dur = match wake.ok().flatten() {
                Some(wake_ms) if wake_ms <= now_ms => Some(Duration::from_millis(50)),
                Some(wake_ms) => Some(Duration::from_millis((wake_ms - now_ms) as u64)),
                None => None,
            };
            drop(shared);
            let sleep_fut = async move {
                match sleep_dur {
                    Some(d) => tokio::time::sleep(d).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = &mut notified => {}
                _ = sleep_fut => {}
            }
        }
    });
}

/// How a lane's worker tells a queue that moves on from one that doesn't: the session,
/// and the first item's ID, tries, next try, and remaining file count.
type HeadState = (usize, String, u32, i64, u32);

/// Slows a lane's worker down while what it does to its first item doesn't stick.
#[derive(Default)]
struct Stalls {
    last: Option<HeadState>,
    in_a_row: u32,
}

impl Stalls {
    /// Notes the first item, about to be sent. `None` to go on; how long to wait first
    /// when it's just as it was the last time.
    fn seen(&mut self, head: HeadState) -> Option<Duration> {
        if self.last.as_ref() == Some(&head) {
            // Tried again after the wait.
            self.last = None;
            return Some(self.wait());
        }
        if self.last.as_ref().is_some_and(|last| last.1 != head.1 || last.4 != head.4) {
            self.in_a_row = 0;
        }
        self.last = Some(head);
        None
    }

    fn failed(&mut self, error: &Error) -> Duration {
        let wait = self.wait();
        tracing::warn!(%error, wait_secs = wait.as_secs(), "can't work on the send queue; waiting");
        wait
    }

    /// 1 s, doubling to 60 s.
    fn wait(&mut self) -> Duration {
        let wait = Duration::from_secs(1 << self.in_a_row.min(6)).min(Duration::from_secs(60));
        self.in_a_row += 1;
        wait
    }
}

/// Works through one lane of `peer`'s queue, oldest first, while it's online.
async fn run_peer_queue(
    weak: Weak<Shared>,
    peer: DeviceId,
    lane: crate::store::QueueLane,
    cancel: CancellationToken,
) {
    let mut turn = LaneTurn::taken(weak.clone(), peer, lane);
    let mut stalls = Stalls::default();
    loop {
        if cancel.is_cancelled() {
            return;
        }
        let Some(shared) = weak.upgrade() else { return };
        if lock(&shared.queue_going_on).contains_key(&(peer, lane)) {
            return;
        }
        let notify = shared.queue_notify.clone();
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let now_ms = crate::now_unix_ms();
        let _ = shared.expire_queue(now_ms);

        let Some(session) = shared.session(&peer) else {
            let _ = shared.store.clear_send_queue_retry_delays(&peer);
            return;
        };

        let aside = lock(&shared.queue_aside).clone();
        let stalled = match shared.store.head_waiting_item_for_peer(&peer, lane, now_ms, &aside) {
            Ok(Some(crate::store::QueueHead::Item(head))) => Ok(head),
            Ok(Some(crate::store::QueueHead::Unreadable { id, attempts })) => {
                match shared.store.put_off_unreadable(&id, attempts, now_ms) {
                    Ok(()) => {
                        shared.emit(NodeEvent::QueueChanged);
                        continue;
                    }
                    Err(e) => Err(stalls.failed(&e)),
                }
            }
            Ok(None) => return,
            Err(e) => Err(stalls.failed(&e)),
        };
        let head = match stalled {
            Ok(head) => head,
            Err(wait) => {
                let session_cancel = session.cancel.clone();
                drop(session);
                drop(shared);
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = session_cancel.cancelled() => continue,
                    _ = tokio::time::sleep(wait) => continue,
                }
            }
        };

        let (item, payload, blob, next_retry_ms) = *head;
        if next_retry_ms > now_ms {
            let wait_ms = (next_retry_ms - now_ms).min(15_000) as u64;
            let session_cancel = session.cancel.clone();
            drop(session);
            drop(shared);
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = session_cancel.cancelled() => continue,
                _ = &mut notified => continue,
                _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => continue,
            }
        }

        // A picture and the camera need more than a Bluetooth link carries:
        // they wait for a network path instead of failing (#1220). Files wait
        // in their own loop ([`transfer::deliver_queued_files`]).
        if matches!(
            payload,
            crate::QueuePayload::ClipboardImage { .. } | crate::QueuePayload::CameraRequest { .. }
        ) && session.on_bluetooth()
        {
            let session_cancel = session.cancel.clone();
            drop(session);
            drop(shared);
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = session_cancel.cancelled() => continue,
                _ = &mut notified => continue,
                _ = tokio::time::sleep(crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY) => continue,
            }
        }

        // As it was when it was last worked on: the database can't be written (a full disk,
        // say), and it would come up again at once, over and over.
        let state =
            (Arc::as_ptr(&session) as usize, item.id.clone(), item.attempts, next_retry_ms, item.files_total);
        if let Some(wait) = stalls.seen(state) {
            let session_cancel = session.cancel.clone();
            drop(session);
            drop(shared);
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = session_cancel.cancelled() => continue,
                _ = tokio::time::sleep(wait) => continue,
            }
        }

        match payload {
            crate::QueuePayload::Files { .. }
            | crate::QueuePayload::Folder { .. }
            | crate::QueuePayload::HandoffDocument { .. }
            | crate::QueuePayload::Recording { .. } => {
                drop(session);
                transfer::deliver_queued_files(&shared, &item, &payload, &mut turn).await;
                // It ended while it was paused: another worker has the lane.
                if !turn.held {
                    return;
                }
            }
            _ => {
                deliver_queued_rpc(&shared, &session, &item, &payload, blob).await;
            }
        }
    }
}

pub(super) async fn deliver_queued_rpc(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    item: &crate::QueueItem,
    payload: &crate::QueuePayload,
    blob: Option<Vec<u8>>,
) {
    let peer = item.peer;
    let (turn, began) = (shared.outgoing_clips.turn(peer), shared.clipboard_history.began());
    // Gone or no longer waiting (cleared, say): it must not go out now.
    if !matches!(shared.store.mark_queue_sending(&item.id), Ok(true)) {
        return;
    }
    shared.emit(NodeEvent::QueueChanged);

    let (outcome, do_not_retry): (Result<()>, bool) = match payload {
        crate::QueuePayload::Clipboard { no_history: true, .. }
        | crate::QueuePayload::ClipboardImage { no_history: true, .. } => (Err(Error::Denied), false),
        // Something newer went there meanwhile without waiting (a password, say): this one
        // would replace it.
        crate::QueuePayload::Clipboard { text, skip_history, .. }
            if shared.outgoing_clips.passed(&peer, item.created_at) =>
        {
            // It's still something that was copied here, unless it was cleared meanwhile.
            if !*skip_history && shared.store.has_queue_item(&item.id) {
                crate::clipboard::record_text(shared, peer, text.clone(), false, began).await;
            }
            (Ok(()), false)
        }
        crate::QueuePayload::ClipboardImage { mime, skip_history, asked: false, .. }
            if shared.outgoing_clips.passed(&peer, item.created_at) =>
        {
            if let Some(bytes) = blob.filter(|_| !*skip_history && shared.store.has_queue_item(&item.id)) {
                crate::clipboard::record_image(shared, peer, mime.clone(), Arc::new(bytes), false, began)
                    .await;
            }
            (Ok(()), false)
        }
        crate::QueuePayload::Clipboard { text, html, rtf, skip_history, no_history } => {
            let res = if !shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
                Err(Error::Denied)
            } else {
                match Envelope::new(
                    types::CLIP_SET,
                    &ClipSet {
                        text: text.clone(),
                        html: html.clone(),
                        rtf: rtf.clone(),
                        sensitive: false,
                        no_history: *no_history,
                    },
                ) {
                    Ok(env) => match session.request(env, REQUEST_TIMEOUT).await {
                        Ok(reply) => match reply.expect(types::OK) {
                            Ok(()) => {
                                // Cleared while it was on its way: don't bring it back.
                                if !*skip_history && !*no_history && shared.store.has_queue_item(&item.id) {
                                    crate::clipboard::record_text(shared, peer, text.clone(), false, began)
                                        .await;
                                }
                                Ok(())
                            }
                            Err(e) => Err(e.into()),
                        },
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e.into()),
                }
            };
            (res, false)
        }
        crate::QueuePayload::ClipboardImage { mime, skip_history, no_history, asked, .. } => (
            match blob {
                Some(bytes) if !bytes.is_empty() => {
                    let image = crate::clipboard::OutgoingImage {
                        mime,
                        bytes: &bytes,
                        skip_history: *skip_history,
                        no_history: *no_history,
                        began,
                        // A newer clip takes a copied one's place while it waits, too.
                        replaceable: (!*asked).then_some(turn),
                    };
                    crate::clipboard::send_image(shared, session, image).await.map(|_| ())
                }
                _ => Err(Error::Internal("Queued clipboard image payload is missing".into())),
            },
            false,
        ),
        crate::QueuePayload::Link { url, title } => {
            crate::actions::open_link_on_session(shared, session, url.clone(), title.clone()).await
        }
        crate::QueuePayload::TaskNotify { task } => {
            (crate::actions::task_notify_on_session(shared, session, task).await, false)
        }
        crate::QueuePayload::CameraRequest { request_id, mode } => (
            crate::continuity_camera::request_on_session(shared, session, request_id.clone(), *mode).await,
            false,
        ),
        crate::QueuePayload::Files { .. }
        | crate::QueuePayload::Folder { .. }
        | crate::QueuePayload::HandoffDocument { .. }
        | crate::QueuePayload::Recording { .. } => {
            // File payloads go through the transfer path; reaching here is a bug, and the
            // item must fail rather than be reported as delivered.
            (Err(Error::Internal("file payload routed to the message path".into())), false)
        }
    };

    match (outcome, do_not_retry) {
        (Err(e), _) if !crate::actions::is_transient_send_error(&e) => {
            let why = not_sent(&e);
            if persist_queue_state(&shared.cancel, &item.id, "mark_failed", || {
                shared.store.mark_queue_failed(&item.id, &why)
            })
            .await
            .is_ok()
            {
                shared.emit(NodeEvent::QueueChanged);
            }
        }
        // Delivered: remove it from the queue.
        (Ok(()), _) => {
            settle_sent_item(shared, &item.id, "complete", true, |shared, id| {
                shared.store.complete_queue_item(id).map(|_| ())
            })
            .await
        }
        // A link whose request went out before its answer was lost: it may
        // have opened. Sending it again could open it twice, so it fails with
        // a reason that says so, and the user can send it again.
        (Err(_), true) => {
            settle_sent_item(shared, &item.id, "mark_failed_no_answer", false, |shared, id| {
                shared.store.mark_queue_failed(id, &crate::NotSent::NoAnswer).map(|_| ())
            })
            .await
        }
        (Err(e), false) => {
            let why = not_sent(&e);
            let peer_disconnected = !session.is_alive() || shared.session(&peer).is_none();
            if peer_disconnected {
                if persist_queue_state(&shared.cancel, &item.id, "mark_retry_disconnected", || {
                    shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, Some(&why.to_string()))
                })
                .await
                .is_ok()
                {
                    if let Err(clear_err) =
                        persist_queue_state(&shared.cancel, &item.id, "clear_retry_delays", || {
                            shared.store.clear_send_queue_retry_delays(&peer)
                        })
                        .await
                    {
                        tracing::warn!(
                            peer = %peer.short(),
                            error = %clear_err,
                            "failed to clear send queue retry delays after disconnect"
                        );
                    }
                    shared.emit(NodeEvent::QueueChanged);
                }
            } else {
                const RETRY_BACKOFF_MS: [i64; 5] = [1_000, 2_000, 4_000, 8_000, 15_000];
                let attempts = item.attempts.saturating_add(1);
                if (attempts as usize) > RETRY_BACKOFF_MS.len() {
                    if persist_queue_state(&shared.cancel, &item.id, "mark_failed_exhausted", || {
                        shared.store.mark_queue_failed(&item.id, &why)
                    })
                    .await
                    .is_ok()
                    {
                        shared.emit(NodeEvent::QueueChanged);
                    }
                } else {
                    let delay_ms = RETRY_BACKOFF_MS[(attempts as usize) - 1];
                    let next_retry = crate::now_unix_ms().saturating_add(delay_ms);
                    if persist_queue_state(&shared.cancel, &item.id, "mark_retry", || {
                        shared.store.mark_queue_retry_or_wait(
                            &item.id,
                            attempts,
                            next_retry,
                            Some(&why.to_string()),
                        )
                    })
                    .await
                    .is_ok()
                    {
                        shared.emit(NodeEvent::QueueChanged);
                    }
                }
            }
        }
    }
}

/// Why an item wasn't sent. Never the other device's own words, which it could make anything.
fn not_sent(error: &Error) -> crate::NotSent {
    use crate::NotSent;
    match error {
        Error::Denied | Error::Declined | Error::NotPaired | Error::PhoneAway => NotSent::Refused,
        Error::Offline | Error::Timeout | Error::Network(_) => NotSent::Unreachable,
        Error::NoSpace => NotSent::PeerFull,
        _ => NotSent::Failed,
    }
}

/// Moves an item that already went out to its last state (`write`): removed,
/// or failed. It must never go back to waiting and out a second time, so if
/// the store keeps refusing, the write goes on in the background; staging is
/// cleaned up (`cleanup_staging`) only once the write is done.
async fn settle_sent_item(
    shared: &Arc<Shared>,
    item_id: &str,
    op: &'static str,
    cleanup_staging: bool,
    write: fn(&Shared, &str) -> Result<()>,
) {
    let settled = move |shared: &Arc<Shared>, item_id: &str| {
        if cleanup_staging {
            transfer::cleanup_staging_id(shared, item_id);
        }
        shared.emit(NodeEvent::QueueChanged);
    };
    if persist_queue_state(&shared.cancel, item_id, op, || write(shared, item_id)).await.is_ok() {
        settled(shared, item_id);
    } else if !shared.cancel.is_cancelled() {
        let weak = Arc::downgrade(shared);
        let item_id = item_id.to_owned();
        let cancel = shared.cancel.clone();
        tokio::spawn(async move {
            let done =
                persist_queue_state_with_delays(&cancel, &item_id, op, &QUEUE_COMPLETE_BG_RETRY_MS, || {
                    let Some(shared) = weak.upgrade() else {
                        return Ok(false);
                    };
                    write(&shared, &item_id).map(|()| true)
                })
                .await;
            if matches!(done, Ok(true))
                && let Some(shared) = weak.upgrade()
            {
                settled(&shared, &item_id);
            }
        });
    }
}

const QUEUE_PERSIST_RETRY_MS: [u64; 5] = [50, 100, 250, 500, 1_000];
const QUEUE_COMPLETE_BG_RETRY_MS: [u64; 5] = [2_000, 4_000, 8_000, 15_000, 30_000];

/// Retries a send-queue store transition with short backoff on transient store
/// errors. Only the state write is retried — never the network delivery.
pub(crate) async fn persist_queue_state<T>(
    cancel: &CancellationToken,
    item_id: &str,
    op: &'static str,
    write: impl FnMut() -> Result<T>,
) -> Result<T> {
    persist_queue_state_with_delays(cancel, item_id, op, &QUEUE_PERSIST_RETRY_MS, write).await
}

pub(super) async fn persist_queue_state_with_delays<T>(
    cancel: &CancellationToken,
    item_id: &str,
    op: &'static str,
    retry_delays_ms: &[u64],
    mut write: impl FnMut() -> Result<T>,
) -> Result<T> {
    let mut attempt = 0usize;
    loop {
        match write() {
            Ok(v) => return Ok(v),
            Err(e) => {
                let Some(&delay_ms) = retry_delays_ms.get(attempt) else {
                    tracing::error!(
                        id = %item_id,
                        op,
                        error = %e,
                        attempts = attempt + 1,
                        "failed to persist send queue state after retries"
                    );
                    return Err(e);
                };
                tracing::warn!(
                    id = %item_id,
                    op,
                    error = %e,
                    attempt = attempt + 1,
                    delay_ms,
                    "send queue state write failed; retrying"
                );
                attempt += 1;
                tokio::select! {
                    _ = cancel.cancelled() => return Err(e),
                    _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_one_the_apps_know_and_never_the_other_devices_words() {
        use crate::NotSent;
        let of = |code, msg: &str| {
            let error = Envelope::error(code, msg).expect(types::OK).unwrap_err();
            not_sent(&error.into())
        };
        assert_eq!(of(ErrorCode::Denied, "off"), NotSent::Refused);
        assert_eq!(of(ErrorCode::Internal, "can't write the clipboard"), NotSent::Failed);
        assert_eq!(of(ErrorCode::Other("CALL_US".into()), "on 555 0100"), NotSent::Failed);
        assert_eq!(of(ErrorCode::Unsupported, ""), NotSent::Failed);
        assert_eq!(of(ErrorCode::Busy, crate::error::NO_SPACE), NotSent::PeerFull);
        assert_eq!(not_sent(&Error::Timeout), NotSent::Unreachable);
    }

    #[test]
    fn a_lane_whose_first_item_never_changes_waits_longer_each_time() {
        let mut stalls = Stalls::default();
        let head = |id: &str, attempts, files| (1usize, id.to_owned(), attempts, 0i64, files);
        let mut waits = Vec::new();
        for _ in 0..16 {
            waits.extend(stalls.seen(head("a", 0, 3)).map(|w| w.as_secs()));
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
        // Cancelling one file from a waiting multi-file send reduces `files_total`
        // while the item is armed in `last`, resetting stall backoff and proceeding immediately.
        assert_eq!(stalls.seen(head("a", 0, 3)), None);
        assert_eq!(stalls.seen(head("a", 0, 2)), None);
        assert_eq!(stalls.seen(head("a", 0, 2)), Some(Duration::from_secs(1)));
        // A try that was noted, or the next item, goes at once.
        assert_eq!(stalls.seen(head("a", 1, 2)), None);
        assert_eq!(stalls.seen(head("b", 0, 1)), None);
        assert_eq!(stalls.seen(head("b", 0, 1)), Some(Duration::from_secs(1)));
    }
}
