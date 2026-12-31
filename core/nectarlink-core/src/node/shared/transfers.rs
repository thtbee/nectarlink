// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Shared {
    /// Where staged files for the persistent outgoing send queue live until delivered or cancelled.
    pub fn queue_staging_dir(&self) -> std::path::PathBuf {
        self.data_dir.join("queue_staging")
    }

    pub fn register_transfer(&self, id: &str, cancel: CancellationToken) {
        let (paused, _) = tokio::sync::watch::channel(false);
        lock(&self.transfers).insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer: DeviceId([0; 32]),
                direction: transfer::Direction::Incoming,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                received: None,
                local_only: false,
            },
        );
    }

    /// Waits for this incoming transfer's turn: one that's still running from
    /// the same `peer` (its connection just dropped, and it may still be writing)
    /// is told to stop, and this returns once it has. Two receivers on one part
    /// file would scramble it. Keyed by `(peer, id)` so another paired device
    /// cannot cancel this peer's turn. The turn lasts as long as the returned guard.
    pub(crate) async fn incoming_turn(self: &Arc<Self>, peer: DeviceId, id: &str) -> transfer::IncomingTurn {
        let key = (peer, id.to_owned());
        let (lock, stop) = {
            let mut turns = lock(&self.incoming_turns);
            let entry = turns
                .entry(key.clone())
                .or_insert_with(|| (Arc::new(tokio::sync::Mutex::new(())), CancellationToken::new()));
            entry.1.cancel();
            entry.1 = CancellationToken::new();
            (entry.0.clone(), entry.1.clone())
        };
        let held = lock.lock_owned().await;
        transfer::IncomingTurn { shared: self.clone(), key, stop, held: Some(held) }
    }

    /// Returns `true` when `id` is already tracked in `transfers` for a
    /// different peer (including the LocalSend `DeviceId([0; 32])` sentinel),
    /// so a second peer reusing the same `offer_id` cannot clobber or cancel
    /// the owner's transfer.
    pub(crate) fn is_transfer_owned_by_other_peer(&self, id: &str, peer: DeviceId) -> bool {
        lock(&self.transfers).get(id).is_some_and(|ctrl| ctrl.peer != peer)
    }

    /// Whether an incoming `(peer, id)` is being received, or takes over from an attempt
    /// that is, so what arrived of it stays.
    pub(crate) fn is_receiving(&self, peer: &DeviceId, id: &str) -> bool {
        lock(&self.incoming_turns).contains_key(&(*peer, id.to_owned()))
    }

    /// Returns whether `(peer, id)` was cancelled by either side.
    pub(crate) fn is_transfer_cancelled(&self, peer: DeviceId, id: &str) -> bool {
        if peer == DeviceId([0; 32]) || id.is_empty() {
            return false;
        }
        lock(&self.cancelled_transfers).contains(&(peer, id.to_owned()))
    }

    /// Records `(peer, id)` as cancelled in memory and SQLite so restarts and
    /// reconnects never revive it.
    pub(crate) fn record_transfer_cancelled(&self, peer: DeviceId, id: &str, notify_peer: bool) {
        if peer == DeviceId([0; 32]) || id.is_empty() {
            return;
        }
        lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
        let _ = self.store.record_cancelled_transfer(&peer, id, crate::now_unix(), notify_peer);
        self.trim_cancelled(peer);
    }

    /// Lets go of cancelled transfers of `peer` the store has let go of, now and then:
    /// a device can name any number of them.
    fn trim_cancelled(&self, peer: DeviceId) {
        let many = {
            let cancelled = lock(&self.cancelled_transfers);
            cancelled.iter().filter(|(p, _)| *p == peer).count() > crate::store::MAX_CANCELLED_PER_PEER + 256
        };
        if many && let Ok(kept) = self.store.list_cancelled_transfers() {
            let kept: std::collections::HashSet<_> = kept.into_iter().collect();
            lock(&self.cancelled_transfers).retain(|entry| entry.0 != peer || kept.contains(entry));
        }
    }

    pub(crate) fn clear_transfer_cancel_notification(&self, peer: DeviceId, id: &str) {
        if peer == DeviceId([0; 32]) || id.is_empty() {
            return;
        }
        let _ = self.store.clear_cancel_notification(&peer, id);
    }

    pub(in crate::node) async fn send_pending_transfer_cancels(&self, session: &Session) {
        let pending = self.store.pending_cancel_notifications(&session.peer).unwrap_or_default();
        self.deliver_transfer_cancels(session, pending).await;
    }

    /// Tells the session's peer that the transfers `ids` were cancelled, and
    /// stops owing it that only once it has read them. `files.cancel` has no
    /// reply (nor in older versions), so a ping sent after them on the same
    /// ordered control stream confirms it: its answer means they were handled.
    /// A session that ends first leaves them owed, for the next one.
    pub(crate) async fn deliver_transfer_cancels(&self, session: &Session, ids: Vec<String>) {
        let mut sent = Vec::new();
        for id in ids {
            if let Ok(env) = Envelope::new(
                types::FILES_CANCEL,
                &nectarlink_protocol::messages::FilesControl { id: self.id_over_there(&id) },
            ) && session.send(env).await.is_ok()
            {
                sent.push(id);
            }
        }
        if sent.is_empty() {
            return;
        }
        let Ok(ping) = Envelope::new(types::PING, &nectarlink_protocol::messages::Ping { ts: 0 }) else {
            return;
        };
        if session.request(ping, CANCEL_CONFIRM_TIMEOUT).await.is_ok() {
            for id in sent {
                self.clear_transfer_cancel_notification(session.peer, &id);
            }
        }
    }

    /// [`deliver_transfer_cancels`](Self::deliver_transfer_cancels) for one
    /// transfer, on its own task, if `peer` is connected.
    pub(crate) fn notify_transfer_cancelled(self: &Arc<Self>, peer: DeviceId, id: String) {
        let Some(session) = self.session(&peer) else { return };
        let shared = self.clone();
        self.runtime.spawn(async move { shared.deliver_transfer_cancels(&session, vec![id]).await });
    }

    /// Notes that the send `id` began anew this many `times`.
    pub(crate) fn note_begun_anew(&self, id: &str, times: u8) {
        if times > 0 {
            lock(&self.begun_anew).insert(id.to_owned(), times);
        }
    }

    /// The ID the other device knows the transfer `id` by. A send whose files changed after a part
    /// of them went out has another one there each time, so the old part never becomes the start of
    /// the new file. Here it stays the one send.
    pub(crate) fn id_over_there(&self, id: &str) -> String {
        match lock(&self.begun_anew).get(id) {
            Some(times) => format!("{id}-r{times}"),
            None => id.to_owned(),
        }
    }

    /// The transfer the other device calls `id` ([`Self::id_over_there`]). `None` for what a send
    /// was called before it began anew: that's over.
    pub(crate) fn id_here<'a>(&self, id: &'a str) -> Option<&'a str> {
        if let Some((own, times)) = id.rsplit_once("-r")
            && let Ok(times) = times.parse::<u8>()
        {
            let now = lock(&self.begun_anew).get(own).copied();
            if now.is_some() || self.store.has_queue_item(own) {
                return now.is_none_or(|now| now == times).then_some(own);
            }
        }
        (!lock(&self.begun_anew).contains_key(id)).then_some(id)
    }

    /// Tells `peer` to let go of what it has of a send under `old`, its ID there until now.
    pub(crate) fn drop_over_there(self: &Arc<Self>, peer: DeviceId, old: String) {
        let Some(session) = self.session(&peer) else { return };
        self.runtime.spawn(async move {
            let control = nectarlink_protocol::messages::FilesControl { id: old };
            if let Ok(env) = Envelope::new(types::FILES_CANCEL, &control) {
                let _ = session.send(env).await;
            }
        });
    }

    /// Pauses the transfer `id`, or lets it go on. For a queued send that's kept, so it stays
    /// paused when the app starts again, also without a worker or a control: its device can be
    /// away. The apps hear of it here when nobody works on it.
    pub(crate) fn set_transfer_paused(&self, id: &str, on: bool) {
        let at_work = {
            // One lock for both: a worker that takes the send up now sees all of it or nothing.
            let map = lock(&self.transfers);
            let ctrl = map.get(id);
            if let Some(ctrl) = ctrl {
                // Not `send`, which changes nothing while nobody listens.
                ctrl.paused.send_replace(on);
            }
            match self.store.pause_send(id, on) {
                Ok(false) => return,
                Ok(true) => {}
                Err(e) => tracing::warn!(error = %e, %id, on, "can't keep whether a send is paused"),
            }
            ctrl.is_some_and(|ctrl| ctrl.running)
        };
        if !at_work {
            self.tell_queued_send(id);
        }
        if !on {
            self.queue_notify.notify_waiters();
        }
    }

    /// Tells the apps how the queued send `id` stands that nobody works on now.
    pub(crate) fn tell_queued_send(&self, id: &str) {
        let Ok(Some((item, payload, ..))) = self.store.get_queue_item(id) else { return };
        let state = match &item.status {
            crate::QueueStatus::Failed { why } | crate::QueueStatus::Expired { why } => {
                transfer::TransferState::Failed(transfer::TransferFailure::Other(why.to_string()))
            }
            _ if self.store.is_send_paused(id).unwrap_or(false) => transfer::TransferState::Paused,
            _ => transfer::TransferState::Waiting,
        };
        self.emit_queued_file_transfer(&item, &payload, state);
    }

    /// The sends still paused from the app's last run, for the first who listens.
    pub(in crate::node) fn tell_unheard_pauses(&self) {
        for id in std::mem::take(&mut *lock(&self.paused_unheard)) {
            let at_work = lock(&self.transfers).get(&id).is_some_and(|ctrl| ctrl.running);
            if !at_work && self.store.is_send_paused(&id).unwrap_or(false) {
                self.tell_queued_send(&id);
            }
        }
    }

    /// Tells the apps of queued send `q_item` as a transfer in `state`, if it's one of files.
    fn emit_queued_file_transfer(
        &self,
        q_item: &crate::QueueItem,
        payload: &crate::QueuePayload,
        state: transfer::TransferState,
    ) {
        let is_file_item = matches!(
            payload,
            crate::QueuePayload::Files { .. }
                | crate::QueuePayload::Folder { .. }
                | crate::QueuePayload::HandoffDocument { .. }
                | crate::QueuePayload::Recording { .. }
        );
        if !is_file_item {
            return;
        }
        let (recording, markers, open_on_arrival) = match payload {
            crate::QueuePayload::Recording { markers, .. } => (true, markers.clone(), false),
            crate::QueuePayload::HandoffDocument { .. } => (false, Vec::new(), true),
            _ => (false, Vec::new(), false),
        };
        let mut names: Vec<String> = Vec::new();
        let mut last_folder: Option<String> = None;
        for spec in &q_item.files {
            match spec.folder.as_deref().map(|f| f.split('/').next().unwrap_or(f)) {
                Some(top) if last_folder.as_deref() == Some(top) => {}
                Some(top) => {
                    names.push(top.to_owned());
                    last_folder = Some(top.to_owned());
                }
                None => {
                    names.push(spec.name.clone());
                    last_folder = None;
                }
            }
        }
        self.emit(NodeEvent::Transfer(transfer::Transfer {
            id: q_item.id.clone(),
            device: q_item.peer,
            direction: transfer::Direction::Outgoing,
            names,
            files: q_item.files_total as usize,
            total: q_item.bytes_total,
            done: q_item.bytes_done,
            reading: None,
            state,
            recording,
            markers,
            open_on_arrival,
            share_on_arrival: payload.share_on_arrival(),
        }));
    }

    /// Takes one file out of a queued send that hasn't begun, so the others go without
    /// it; the only one left takes the send with it. `false` when it's too late.
    pub(crate) fn cancel_queued_file(self: &Arc<Self>, id: &str, index: usize, name: &str) -> Result<bool> {
        // Its files are being read from what another app opened, which goes by their
        // places: it's about to be sent.
        if self.open_sources.has(id) {
            return Ok(false);
        }
        match self.store.drop_queued_file(id, index, name)? {
            crate::store::DroppedFile::TooLate => return Ok(false),
            crate::store::DroppedFile::Last => return self.cancel_queue_or_transfer(id),
            crate::store::DroppedFile::Dropped => {}
        }
        // Its row among the transfers, if it has one, tells of the files still to go.
        let shown = lock(&self.transfers).contains_key(id) || self.store.is_send_paused(id).unwrap_or(false);
        if shown {
            self.tell_queued_send(id);
        }
        self.emit(NodeEvent::QueueChanged);
        self.queue_notify.notify_waiters();
        Ok(true)
    }

    /// Registers an incoming transfer control entry for `(id, peer)`, returning
    /// an error if `id` is already owned by another peer or already cancelled.
    pub(crate) fn try_register_incoming_transfer(
        &self,
        id: &str,
        peer: DeviceId,
        cancel: CancellationToken,
    ) -> std::result::Result<tokio::sync::watch::Receiver<bool>, IncomingRegisterError> {
        let mut map = lock(&self.transfers);
        if map.get(id).is_some_and(|ctrl| ctrl.peer != peer) {
            return Err(IncomingRegisterError::IdInUse);
        }
        if peer != DeviceId([0; 32]) && lock(&self.cancelled_transfers).contains(&(peer, id.to_owned())) {
            return Err(IncomingRegisterError::Cancelled);
        }
        let (paused, rx) = tokio::sync::watch::channel(false);
        map.insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer,
                direction: transfer::Direction::Incoming,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                received: None,
                local_only: false,
            },
        );
        Ok(rx)
    }

    pub(crate) fn register_transfer_control(
        &self,
        id: &str,
        peer: DeviceId,
        direction: transfer::Direction,
        cancel: CancellationToken,
    ) -> tokio::sync::watch::Receiver<bool> {
        let (paused, rx) = tokio::sync::watch::channel(false);
        let running = direction == transfer::Direction::Incoming;
        lock(&self.transfers).insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer,
                direction,
                paused_transfer: None,
                running,
                last: None,
                early_resume: None,
                received: None,
                local_only: false,
            },
        );
        rx
    }

    pub(crate) fn register_local_transfer_control(
        &self,
        id: &str,
        peer: DeviceId,
        direction: transfer::Direction,
        cancel: CancellationToken,
    ) -> tokio::sync::watch::Receiver<bool> {
        let (paused, rx) = tokio::sync::watch::channel(false);
        lock(&self.transfers).insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer,
                direction,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                received: None,
                local_only: true,
            },
        );
        rx
    }

    pub(crate) fn ensure_transfer_control(
        &self,
        id: &str,
        peer: DeviceId,
        direction: transfer::Direction,
    ) -> (CancellationToken, tokio::sync::watch::Receiver<bool>) {
        let mut map = lock(&self.transfers);
        if peer != DeviceId([0; 32]) && lock(&self.cancelled_transfers).contains(&(peer, id.to_owned())) {
            if let Some(ctrl) = map.remove(id) {
                ctrl.cancel.cancel();
            }
            let cancel = CancellationToken::new();
            cancel.cancel();
            let (_paused, rx) = tokio::sync::watch::channel(false);
            return (cancel, rx);
        }
        if let Some(ctrl) = map.get_mut(id) {
            ctrl.running = true;
            return (ctrl.cancel.clone(), ctrl.paused.subscribe());
        }
        let cancel = CancellationToken::new();
        let stays_paused =
            direction == transfer::Direction::Outgoing && self.store.is_send_paused(id).unwrap_or(false);
        let (paused, rx) = tokio::sync::watch::channel(stays_paused);
        map.insert(
            id.to_owned(),
            TransferControl {
                cancel: cancel.clone(),
                paused,
                peer,
                direction,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                received: None,
                local_only: false,
            },
        );
        (cancel, rx)
    }

    pub(crate) fn mark_transfer_idle(&self, id: &str) {
        if let Some(ctrl) = lock(&self.transfers).get_mut(id) {
            ctrl.running = false;
        }
    }

    /// A send attempt ended paused, by this side or the receiver: stays
    /// paused and returns true, unless the receiver already resumed it
    /// ([`TransferControl::early_resume`]), when sending goes on.
    pub(crate) fn transfer_paused_by_attempt(&self, id: &str) -> bool {
        let mut transfers = lock(&self.transfers);
        let Some(ctrl) = transfers.get_mut(id) else { return true };
        if *ctrl.paused.borrow() {
            return true;
        }
        if ctrl.early_resume.take().is_some_and(|at| at.elapsed() < EARLY_RESUME_WINDOW) {
            return false;
        }
        let _ = ctrl.paused.send(true);
        if let Err(e) = self.store.pause_send(id, true) {
            tracing::warn!(error = %e, %id, "can't keep that a send is paused");
        }
        true
    }

    /// The receiver of an outgoing transfer says how much it has now that it's
    /// paused: a row already showing it paused shows that.
    pub(crate) fn received_when_paused(&self, id: &str, peer: DeviceId, have: u64) {
        {
            let mut transfers = lock(&self.transfers);
            let Some(ctrl) = transfers.get_mut(id) else { return };
            if ctrl.peer != peer || ctrl.direction != transfer::Direction::Outgoing {
                return;
            }
            ctrl.received = Some(have);
        }
        let shown = lock(&self.latest).paused_outgoing(id);
        if let Some(mut shown) = shown {
            let have = have.min(shown.total);
            if shown.done != have {
                shown.done = have;
                self.emit(NodeEvent::Transfer(shown));
            }
        }
    }

    pub(crate) fn take_received(&self, id: &str) -> Option<u64> {
        lock(&self.transfers).get_mut(id)?.received.take()
    }

    /// An incoming receive attempt ended paused or waiting, as `transfer`
    /// shows: the record stays, no longer running, so Resume and Cancel still
    /// act on it. Returns false when it was cancelled meanwhile; the record is
    /// gone then and the caller reports the cancel, as nobody else will.
    pub(crate) fn incoming_attempt_ended(
        &self,
        id: &str,
        peer: DeviceId,
        transfer: &transfer::Transfer,
        cancel: &CancellationToken,
    ) -> bool {
        let mut map = lock(&self.transfers);
        if cancel.is_cancelled() {
            if map.get(id).is_some_and(|ctrl| ctrl.peer == peer) {
                map.remove(id);
            }
            return false;
        }
        if let Some(ctrl) = map.get_mut(id)
            && ctrl.peer == peer
        {
            ctrl.running = false;
            ctrl.last = Some(transfer.clone());
            if transfer.state == transfer::TransferState::Paused {
                let _ = ctrl.paused.send(true);
                ctrl.paused_transfer = Some(transfer.clone());
            }
        }
        true
    }

    /// The row to end for an incoming transfer this device has no record of
    /// (or no longer runs), from what was last shown for it.
    fn unfinished_incoming(&self, id: &str) -> Option<transfer::Transfer> {
        lock(&self.latest).unfinished_incoming(id)
    }

    pub(crate) fn resume_transfer_from_peer(&self, id: &str, peer: DeviceId) {
        {
            let mut map = lock(&self.transfers);
            if peer != DeviceId([0; 32]) && lock(&self.cancelled_transfers).contains(&(peer, id.to_owned())) {
                return;
            }
            match map.get_mut(id) {
                Some(ctrl) if ctrl.peer == peer || ctrl.peer == DeviceId([0; 32]) => {
                    if !*ctrl.paused.borrow() && ctrl.direction == transfer::Direction::Outgoing {
                        ctrl.early_resume = Some(std::time::Instant::now());
                    }
                    // An incoming one keeps what it showed until data arrives again.
                    if ctrl.direction == transfer::Direction::Outgoing {
                        ctrl.paused_transfer = None;
                    }
                }
                Some(_) => return,
                // Paused in the app's last run, and no worker had it since.
                None => {
                    let row = self.store.get_queue_item(id);
                    if !matches!(row, Ok(Some((item, ..))) if item.peer == peer) {
                        return;
                    }
                }
            }
        }
        self.set_transfer_paused(id, false);
    }

    pub(crate) async fn cancel_transfer_from_peer(&self, id: &str, peer: DeviceId) {
        let (found_active_incoming, paused, was_running_outgoing) = {
            let mut map = lock(&self.transfers);
            if peer != DeviceId([0; 32]) && !id.is_empty() {
                lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
            }
            if let Some(ctrl) = map.get_mut(id)
                && (ctrl.peer == peer || ctrl.peer == DeviceId([0; 32]))
            {
                ctrl.cancel.cancel();
                let mut paused = ctrl.paused_transfer.take();
                let running = ctrl.running;
                let direction = ctrl.direction;
                // An incoming one whose receive has returned: nothing else
                // will report the cancel.
                let ended_incoming = direction == transfer::Direction::Incoming && !running;
                if ended_incoming {
                    paused = paused.or_else(|| ctrl.last.take());
                }
                let ended_outgoing = direction == transfer::Direction::Outgoing && !running;
                if paused.is_some() || ended_incoming || ended_outgoing {
                    map.remove(id);
                }
                let active_incoming =
                    direction == transfer::Direction::Incoming && paused.is_none() && !ended_incoming;
                (active_incoming, paused, direction == transfer::Direction::Outgoing && running)
            } else {
                (false, None, false)
            }
        };
        if peer != DeviceId([0; 32]) && !id.is_empty() {
            let _ = self.store.record_cancelled_transfer(&peer, id, crate::now_unix(), false);
            self.trim_cancelled(peer);
        }
        // Remove any queued outgoing transfer belonging to `peer` so a cancel
        // arriving while the item is Waiting, idle after disconnect, or after
        // restart never lets it start or resume again.
        if let Ok(Some((q_item, payload))) = self.store.remove_queue_item_for_peer(id, &peer) {
            transfer::cleanup_staging_id(self, id);
            self.emit(NodeEvent::QueueChanged);
            self.queue_notify.notify_waiters();
            if !was_running_outgoing {
                self.emit_queued_file_transfer(&q_item, &payload, transfer::TransferState::Cancelled);
            }
        }
        // Still shown as unfinished with no record (#1055): end the row too.
        let paused = if found_active_incoming {
            paused
        } else {
            paused.or_else(|| self.unfinished_incoming(id).filter(|t| t.device == peer))
        };
        // Photos this device asked for, which the phone then couldn't read: no offer
        // comes, and whoever asked still waits for them.
        let asked_for = !found_active_incoming && {
            let photo = transfer::take_photo_transfer(peer, id);
            transfer::take_quiet_transfer(peer, id) || photo
        };
        let paused = paused.or_else(|| asked_for.then(|| cancelled_unseen(id, peer)));
        if !found_active_incoming {
            self.remove_incoming_staging_for(peer, id).await;
        }
        if let Some(mut t) = paused {
            t.state = transfer::TransferState::Cancelled;
            self.emit(NodeEvent::Transfer(t));
        }
    }

    /// Photos this device asked for, under the ID it just learned and marked. If their cancel
    /// was faster than that, it found nothing to end and told nobody: whoever asked is told now.
    ///
    /// Only one of the two does it: the cancel is noted before it looks for the mark, and the
    /// mark is there before this looks for the cancel, so whoever takes the mark comes second.
    pub(crate) fn tell_early_cancel(&self, id: &str, peer: DeviceId) {
        if !self.is_transfer_cancelled(peer, id) {
            return;
        }
        // Once a receive began, it reports its own end.
        let begun = lock(&self.transfers).contains_key(id);
        if begun || lock(&self.latest).has_transfer(id) {
            return;
        }
        let photo = transfer::take_photo_transfer(peer, id);
        if transfer::take_quiet_transfer(peer, id) || photo {
            self.clear_incoming_target(peer, id);
            self.emit(NodeEvent::Transfer(cancelled_unseen(id, peer)));
        }
    }

    pub(crate) fn cancel_queue_or_transfer(self: &Arc<Self>, id: &str) -> Result<bool> {
        self.localsend.resolve_transfer_approval(id, false);
        // Before the row goes, which alone knows it since a restart: what the other device calls
        // the send now, if it began anew.
        if let Ok(times) = self.store.begun_anew(id) {
            self.note_begun_anew(id, times);
        }
        let over_there = self.id_over_there(id);
        // The other device is told by that name, however long it's away.
        let keep_cancelled = |peer: &DeviceId| {
            let now = crate::now_unix();
            if over_there != id {
                let _ = self.store.record_cancelled_transfer(peer, &over_there, now, true);
            }
            let _ = self.store.record_cancelled_transfer(peer, id, now, over_there == id);
        };
        // The live transfer is cancelled first, so a database error can't
        // leave it running.
        let target = {
            let mut map = lock(&self.transfers);
            if let Some(ctrl) = map.get_mut(id) {
                ctrl.cancel.cancel();
                if ctrl.local_only {
                    return Ok(true);
                }
                let peer = ctrl.peer;
                let direction = ctrl.direction;
                if peer != DeviceId([0; 32]) && !id.is_empty() {
                    lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
                }
                let mut paused = ctrl.paused_transfer.take();
                let running = ctrl.running;
                // An incoming one whose receive has returned (paused or
                // waiting): nothing else will report the cancel (#1055).
                if direction == transfer::Direction::Incoming && !running {
                    paused = paused.or_else(|| ctrl.last.take());
                }
                if paused.is_some() || !running {
                    map.remove(id);
                }
                Some((peer, direction, paused, running))
            } else {
                // No record but still shown as unfinished: end the row.
                drop(map);
                let unfinished = self.unfinished_incoming(id);
                if let Some(ref t) = unfinished
                    && t.device != DeviceId([0; 32])
                    && !id.is_empty()
                {
                    lock(&self.cancelled_transfers).insert((t.device, id.to_owned()));
                }
                unfinished.map(|t| (t.device, t.direction, Some(t), false))
            }
        };
        // Persisted before the queue row goes, so a send of the same file
        // racing this cancel can't be folded into the dying row.
        if let Some(&(peer, ..)) = target.as_ref()
            && peer != DeviceId([0; 32])
            && !id.is_empty()
        {
            keep_cancelled(&peer);
        }
        // One that can't be read is removed like any other, but there's nothing to tell of it.
        let was_queued = self.store.has_queue_item(id);
        let removed_queue = match self.store.remove_queue_item(id) {
            Ok(removed) => removed,
            // Only an error when there was nothing live to cancel either.
            Err(e) if target.is_none() => return Err(e),
            Err(e) => {
                tracing::warn!(error = %e, %id, "can't remove a cancelled send from the queue");
                None
            }
        };

        // Clips, links and the like aren't file transfers: the peer has
        // nothing to cancel and there's nothing to remember.
        let queued_file_peer = removed_queue
            .as_ref()
            .filter(|(q, payload)| {
                payload.kind().is_file_based() && q.peer != DeviceId([0; 32]) && !id.is_empty()
            })
            .map(|(q, _)| q.peer);
        if let Some((ref q_item, ref payload)) = removed_queue {
            if target.is_none()
                && let Some(peer) = queued_file_peer
            {
                lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
                keep_cancelled(&peer);
            }
            transfer::cleanup_staging_id(self, id);
            self.emit(NodeEvent::QueueChanged);
            self.queue_notify.notify_waiters();
            let was_running = target.as_ref().is_some_and(|(_, _, _, running)| *running);
            if !was_running {
                self.emit_queued_file_transfer(q_item, payload, transfer::TransferState::Cancelled);
            }
        }

        if let Some((peer, direction, paused, _running)) = target {
            let was_paused = paused.is_some();
            if let Some(mut t) = paused {
                t.state = transfer::TransferState::Cancelled;
                self.emit(NodeEvent::Transfer(t));
            }
            if peer != DeviceId([0; 32]) {
                let shared = self.clone();
                let id_owned = id.to_owned();
                self.runtime.spawn(async move {
                    if was_paused && direction == transfer::Direction::Incoming {
                        shared.remove_incoming_staging_for(peer, &id_owned).await;
                    }
                    if let Some(session) = shared.session(&peer) {
                        shared.deliver_transfer_cancels(&session, vec![over_there]).await;
                    }
                });
            }
            return Ok(true);
        }

        if removed_queue.is_some() {
            if let Some(peer) = queued_file_peer {
                self.notify_transfer_cancelled(peer, over_there);
            }
            return Ok(true);
        }

        if was_queued {
            self.emit(NodeEvent::QueueChanged);
            self.queue_notify.notify_waiters();
        }
        Ok(was_queued)
    }

    pub fn unregister_transfer(&self, id: &str) {
        lock(&self.transfers).remove(id);
    }

    pub(crate) fn unregister_incoming_transfer(&self, id: &str, peer: DeviceId) {
        let mut map = lock(&self.transfers);
        if map.get(id).is_some_and(|ctrl| ctrl.peer == peer) {
            map.remove(id);
        }
    }
}

/// The end of a transfer that was asked for and never offered.
fn cancelled_unseen(id: &str, peer: DeviceId) -> transfer::Transfer {
    transfer::Transfer {
        id: id.to_owned(),
        device: peer,
        direction: transfer::Direction::Incoming,
        names: Vec::new(),
        files: 0,
        total: 0,
        done: 0,
        reading: None,
        state: transfer::TransferState::Cancelled,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    }
}
