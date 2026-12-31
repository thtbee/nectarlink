// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Phone side ----

impl Shared {
    pub(crate) fn is_phone(&self) -> bool {
        let local = self.local.read().unwrap_or_else(|e| e.into_inner());
        matches!(
            local.device.kind,
            nectarlink_protocol::messages::DeviceKind::Phone
                | nectarlink_protocol::messages::DeviceKind::Tablet
        )
    }

    /// Phone side: this phone's settings for `pc`.
    pub(crate) fn proximity_settings(&self, pc: &DeviceId) -> Settings {
        if let Some(entry) = self.proximity.lock().pcs.get(pc) {
            return entry.settings;
        }
        self.stored_limits(pc).0
    }

    /// This phone's settings for `pc` as stored, and whether they could be
    /// read. When they can't, every limit is on: the user may have set them.
    fn stored_limits(&self, pc: &DeviceId) -> (Settings, bool) {
        match self.store.proximity_settings(pc) {
            Ok(settings) => (settings, true),
            Err(e) => {
                tracing::warn!(pc = %pc.short(), error = %e, "can't read the away limits; taking them as on");
                (Settings { notify: true, control: true, clipboard: true, ..Default::default() }, false)
            }
        }
    }

    pub(super) fn proximity_entry<'a>(
        &self,
        st: &'a mut HubState,
        pc: DeviceId,
        now: u64,
    ) -> &'a mut PcEntry {
        let entry = st.pcs.entry(pc).or_insert_with(|| {
            let (settings, read) = self.stored_limits(&pc);
            let mut entry = PcEntry::new(settings, now);
            entry.settings_unread = !read;
            entry.away_since_ms = self
                .store
                .away_since(&pc)
                .ok()
                .flatten()
                .map(|since| now.saturating_sub(wall_ms().saturating_sub(since)));
            entry
        });
        if entry.settings_unread {
            let (settings, read) = self.stored_limits(&pc);
            entry.settings = settings;
            entry.settings_unread = !read;
        }
        entry
    }

    /// The path `session` takes, as far as nearness goes.
    fn proximity_path(&self, session: &Session) -> Path {
        // The phone's USB tethering is the same cable (#726).
        if session.path().is_cable() {
            Path::Usb
        } else if crate::unlock::seems_on_local_network(self, session) {
            Path::Local
        } else {
            Path::Remote
        }
    }

    /// Phone side: right as a session with a PC starts, before anything is
    /// sent on it: holds its notifications if they're held while away, so
    /// nothing slips out before the first verdict (which releases them at
    /// once on the USB cable or the same network).
    pub(crate) fn prime_proximity(&self, session: &Session) {
        if !self.is_phone() || !self.is_desktop(&session.peer) {
            return;
        }
        session.hold_for_proximity(self.holds_while_away(&session.peer));
        self.proximity.poke(session.peer);
    }

    /// Phone side: whether a new session with `pc` starts with its
    /// notifications held, because they're held while away from it.
    pub(crate) fn holds_while_away(&self, pc: &DeviceId) -> bool {
        self.is_phone() && self.is_desktop(pc) && self.proximity_settings(pc).notify
    }

    /// Phone side: since when (Unix ms) what comes in on this phone stays
    /// here for `pc`, while "Hide notifications while I'm away" holds it;
    /// `None` when it doesn't. New texts, calls and photos go by it as
    /// notifications do.
    pub(crate) fn away_since(&self, pc: &DeviceId) -> Option<i64> {
        if !self.is_phone() || !self.is_desktop(pc) {
            return None;
        }
        let ago = {
            let mut st = self.proximity.lock();
            let (radio, now) = (st.radio, now_ms());
            let since = self.proximity_entry(&mut st, *pc, now).held_since(radio, now)?;
            now.saturating_sub(since)
        };
        Some(i64::try_from(wall_ms().saturating_sub(ago)).unwrap_or(i64::MAX))
    }

    /// Phone side: whether what's new on this phone is held for `session`'s
    /// PC because the phone is away from it.
    pub(crate) fn holds_new_things(&self, session: &Session) -> bool {
        if session.held_while_away() {
            return true;
        }
        if self.away_since(&session.peer).is_none() {
            return false;
        }
        // Found here before the evaluator's timer: held from now, so that the
        // phone coming back catches the PC up.
        session.hold_for_proximity(true);
        self.proximity.poke(session.peer);
        true
    }

    /// Whether nothing of this phone's notifications goes to `session` now:
    /// the PC holds them, or the phone is away from it.
    pub(crate) fn notifications_held(&self, session: &Session) -> bool {
        session.notifications_held() || self.holds_new_things(session)
    }

    /// Keeps since when this phone is away from `pc`, when that changed.
    fn keep_away_since(&self, pc: &DeviceId, before: Option<u64>, after: Option<u64>) {
        if before == after {
            return;
        }
        let since = after.map(|since| wall_ms().saturating_sub(now_ms().saturating_sub(since)));
        if let Err(e) = self.store.set_away_since(pc, since) {
            tracing::warn!(pc = %pc.short(), error = %e, "can't keep since when the phone is away");
        }
    }

    /// The way `peer` is connected changed.
    pub(crate) fn proximity_link_changed(&self, peer: DeviceId) {
        if self.is_phone() {
            self.proximity.poke(peer);
        }
    }

    /// Phone side: the session with `pc` ended.
    pub(crate) fn proximity_session_ended(&self, pc: &DeviceId) {
        if self.is_phone() {
            let ended = {
                let mut st = self.proximity.lock();
                st.pcs.get_mut(pc).map(|e| {
                    let before = e.away_since_ms;
                    (e.disconnected(now_ms()), before, e.away_since_ms)
                })
            };
            if let Some((view, before, after)) = ended {
                // Not for one that was just unpaired.
                if self.store.is_paired(pc).unwrap_or(false) {
                    self.keep_away_since(pc, before, after);
                }
                let Some(view) = view else { return };
                self.emit(NodeEvent::Proximity { device: *pc, view: Some(view) });
            }
        } else {
            let had = self.proximity.lock().reports.remove(pc).is_some();
            if had {
                self.emit(NodeEvent::Proximity { device: *pc, view: None });
            }
        }
    }

    /// Phone side: changes this phone's settings for `pc`.
    pub(crate) fn set_proximity_settings(&self, pc: DeviceId, settings: Settings) -> crate::Result<()> {
        self.store.set_proximity_settings(&pc, &settings)?;
        {
            let mut st = self.proximity.lock();
            let now = now_ms();
            let entry = self.proximity_entry(&mut st, pc, now);
            if entry.settings.effective_level() != settings.effective_level()
                || entry.settings.desk_enter != settings.desk_enter
            {
                // Readings judged at another level don't carry over.
                entry.judge = Judge::new(now);
                entry.verdict = None;
            }
            entry.settings = settings;
            entry.settings_unread = false;
        }
        self.proximity.poke(pc);
        Ok(())
    }

    /// Phone side: whether Bluetooth is on and allowed.
    pub(crate) fn set_proximity_radio(&self, radio: Radio) {
        let changed = {
            let mut st = self.proximity.lock();
            std::mem::replace(&mut st.radio, radio) != radio
        };
        if changed {
            self.proximity.poke_all();
        }
    }

    /// Phone side: "I'm at <PC>" on, or cancelled.
    pub(crate) fn set_proximity_override(&self, pc: DeviceId, on: bool) {
        {
            let mut st = self.proximity.lock();
            let now = now_ms();
            let entry = self.proximity_entry(&mut st, pc, now);
            if on {
                entry.judge.set_override(now);
            } else {
                entry.judge.clear_override();
            }
        }
        self.proximity.poke(pc);
    }

    /// Phone side: the app's scanner heard a beacon (manufacturer data for
    /// company `0xFFFF`, or a 16-byte service UUID) at `rssi` dBm. Returns
    /// the PC it belongs to, if any.
    pub(crate) fn proximity_heard(&self, data: &[u8], rssi: i16) -> Option<DeviceId> {
        let window = crate::beacon::current_window();
        let pc = {
            let mut st = self.proximity.lock();
            if st.frames.as_ref().is_none_or(|(w, _, _)| *w != window) {
                st.frames = Some(self.beacon_frames_by_pc(window));
            }
            let (_, frames, uuids) = st.frames.as_ref()?;
            let pc = frames
                .iter()
                .find(|(f, _)| f.as_slice() == data)
                .map(|(_, pc)| *pc)
                .or_else(|| uuids.iter().find(|(u, _)| u.as_slice() == data).map(|(_, pc)| *pc))?;
            let now = now_ms();
            let entry = st.pcs.get_mut(&pc)?;
            if !entry.scanning() {
                return Some(pc);
            }
            entry.judge.heard(rssi, now);
            st.dirty.insert(pc);
            pc
        };
        self.proximity.wake.notify_one();
        Some(pc)
    }

    #[allow(clippy::type_complexity)]
    fn beacon_frames_by_pc(
        &self,
        window: u64,
    ) -> (u64, Vec<([u8; FRAME_LEN], DeviceId)>, Vec<([u8; UUID_LEN], DeviceId)>) {
        let mut frames = Vec::new();
        let mut uuids = Vec::new();
        for peer in self.store.list_peers().unwrap_or_default() {
            if let Ok(Some(key)) = self.store.peer_beacon_key(&peer.id) {
                frames.extend(crate::beacon::frames_around(&key, window).into_iter().map(|f| (f, peer.id)));
                uuids.extend(crate::beacon::uuids_around(&key, window).into_iter().map(|u| (u, peer.id)));
            }
        }
        (window, frames, uuids)
    }

    /// Phone side: the PCs to listen for now, with what to listen for.
    pub(crate) fn proximity_scan_targets(&self) -> Vec<ScanTarget> {
        let wanted: Vec<DeviceId> = {
            let st = self.proximity.lock();
            st.pcs.iter().filter(|(_, e)| e.scanning()).map(|(pc, _)| *pc).collect()
        };
        let window = crate::beacon::current_window();
        wanted
            .into_iter()
            .filter_map(|pc| {
                let key = self.store.peer_beacon_key(&pc).ok().flatten()?;
                let uuids = if self.offers(&pc, BEACON_UUID_CAP).unwrap_or(false) {
                    crate::beacon::uuids_around(&key, window)
                } else {
                    Vec::new()
                };
                Some(ScanTarget { pc, frames: crate::beacon::frames_around(&key, window), uuids })
            })
            .collect()
    }

    /// Phone side: the verdict for `pc`, as the app shows it.
    pub(crate) fn proximity_view(&self, pc: &DeviceId) -> Option<View> {
        self.proximity.lock().pcs.get(pc).and_then(|e| e.view.clone())
    }

    /// Phone side: the smoothed reading of `pc`'s beacon now, for "Measure
    /// where I sit".
    pub(crate) fn proximity_median(&self, pc: &DeviceId) -> Option<i16> {
        self.proximity.lock().pcs.get(pc).and_then(|e| e.judge.median(now_ms()))
    }

    /// Phone side: whether trusted requests from `pc` may run right now with
    /// no prompt: the limit is off, or the phone is near (or it couldn't
    /// tell and the owner allowed it once).
    pub(crate) fn proximity_allows_now(&self, pc: &DeviceId) -> bool {
        let st = self.proximity.lock();
        let Some(entry) = st.pcs.get(pc) else {
            return !self.stored_limits(pc).0.control;
        };
        if !entry.settings.control {
            return true;
        }
        match entry.state_now(st.radio, now_ms()) {
            Some(State::Near) => true,
            Some(State::Unknown) => entry.allowed_once,
            _ => false,
        }
    }

    /// Phone side: whether a trusted request from `pc` would wait for its
    /// owner's "Allow once?" now (the phone can't tell if it's near), so the
    /// request mustn't hold up the control stream meanwhile.
    pub(crate) fn proximity_may_ask(&self, pc: &DeviceId) -> bool {
        let st = self.proximity.lock();
        st.pcs.get(pc).is_some_and(|entry| {
            entry.settings.control
                && !entry.allowed_once
                && entry.state_now(st.radio, now_ms()) == Some(State::Unknown)
                && (entry.asking.is_some() || !entry.quiet_after_refusal(now_ms()))
        })
    }

    /// Whether automatic clipboard sync with `peer` is paused because the
    /// phone is away. On the phone, by its own setting; on the PC, by what
    /// the phone said.
    pub(crate) fn proximity_pauses_clipboard(&self, peer: &DeviceId) -> bool {
        let st = self.proximity.lock();
        if let Some(entry) = st.pcs.get(peer) {
            return entry.settings.clipboard && entry.state_now(st.radio, now_ms()) != Some(State::Near);
        }
        if let Some(report) = st.reports.get(peer) {
            return report.view.gates.clipboard && report.view.state != State::Near;
        }
        false
    }
}

/// Phone side: a trusted request from `session`'s PC. `Ok` when it may go
/// ahead; otherwise the `PHONE_AWAY` refusal to send. While the phone can't
/// tell, its owner is asked "Allow once?" on the phone: one question per PC
/// at a time, and none for a while after one went unallowed
/// ([`tuning::ALLOW_ONCE_QUIET_MS`]).
pub(crate) async fn check(shared: &Arc<Shared>, session: &Session, what: Trusted) -> Result<(), Envelope> {
    let pc = session.peer;
    if shared.proximity_allows_now(&pc) {
        return Ok(());
    }
    let Some(mut answer) = ask_once(shared, pc, what) else {
        return Err(away());
    };
    let allowed = matches!(answer.wait_for(Option::is_some).await.as_deref(), Ok(Some(true)));
    // The answer was recorded before it was sent; if the verdict changed
    // while the owner answered, judge by that instead. A connection that ended
    // meanwhile took its requests with it: the PC asks again over the next one.
    if allowed && session.is_alive() && shared.proximity_allows_now(&pc) { Ok(()) } else { Err(away()) }
}

/// Phone side: the coming answer to "Allow once?" for `pc`, joining the
/// question already open for it rather than asking again. `None` when
/// there's nothing to ask: the phone isn't unsure about `pc`, or the owner
/// didn't allow it a moment ago.
///
/// The question shows the first request's `what`; one that joins it is
/// settled by the same answer, as an allow covers everything from that PC
/// while the phone can't tell anyway. The asking runs on its own task, so
/// the answer is recorded even if every request waiting for it gave up.
fn ask_once(shared: &Arc<Shared>, pc: DeviceId, what: Trusted) -> Option<watch::Receiver<Option<bool>>> {
    let ask = {
        let mut st = shared.proximity.lock();
        let radio = st.radio;
        let entry = st.pcs.get_mut(&pc)?;
        if entry.state_now(radio, now_ms()) != Some(State::Unknown) {
            return None;
        }
        if let Some(open) = &entry.asking {
            return Some(open.subscribe());
        }
        if entry.quiet_after_refusal(now_ms()) {
            return None;
        }
        let ask = Arc::new(watch::Sender::new(None));
        entry.asking = Some(ask.clone());
        ask
    };
    let answer = ask.subscribe();
    let platform = shared.platform.clone();
    let name = crate::unlock::shown_name(&shared.peer_name(&pc));
    let node = Arc::downgrade(shared);
    tokio::spawn(async move {
        let asked = tokio::time::timeout(
            Duration::from_millis(tuning::ALLOW_ONCE_TIMEOUT_MS),
            tokio::task::spawn_blocking(move || platform.proximity_allow_once(&pc, &name, what.as_str())),
        )
        .await;
        let allowed = matches!(asked, Ok(Ok(true)));
        if let Some(shared) = node.upgrade() {
            let mut st = shared.proximity.lock();
            // Only this question's entry: one made since (the PC was unpaired)
            // isn't waiting for it.
            if let Some(entry) = st.pcs.get_mut(&pc)
                && entry.asking.as_ref().is_some_and(|open| Arc::ptr_eq(open, &ask))
            {
                entry.answered(allowed, now_ms());
            }
        }
        ask.send_replace(Some(allowed));
    });
    Some(answer)
}

/// [`check`] for a request that does something once, such as sending a text:
/// allowed only while the PC still waits for the answer, so that nothing it
/// already called failed happens after all. The next try goes through, as the
/// allow counts for that PC.
pub(crate) async fn check_in_time(
    shared: &Arc<Shared>,
    session: &Session,
    what: Trusted,
) -> Result<(), Envelope> {
    let asked = tokio::time::Instant::now();
    check(shared, session, what).await?;
    if asked.elapsed() + Duration::from_secs(1) >= crate::session::REQUEST_TIMEOUT {
        return Err(away());
    }
    Ok(())
}

/// The refusal for a trusted request while the phone is away.
pub(crate) fn away() -> Envelope {
    Envelope::error(ErrorCode::Other(PHONE_AWAY.into()), "this phone is away from the PC")
}

/// Phone side: judges `pc` again and acts on it.
async fn evaluate(shared: &Arc<Shared>, pc: DeviceId) {
    if !shared.is_phone() || !shared.is_desktop(&pc) {
        shared.proximity.lock().pcs.remove(&pc);
        return;
    }
    // Near lets the PC do more without asking, so not by the network the phone just left.
    shared.local_nets.settled().await;
    let session = shared.session(&pc);
    let path = session.as_ref().map_or(Path::Remote, |s| shared.proximity_path(s));
    let (outcome, control, before, after) = {
        let mut st = shared.proximity.lock();
        let radio = st.radio;
        let now = now_ms();
        let entry = shared.proximity_entry(&mut st, pc, now);
        if session.is_none() {
            return;
        }
        entry.connected = true;
        entry.path = path;
        let before = entry.away_since_ms;
        let outcome = entry.evaluate(radio, now);
        (outcome, entry.settings.control, before, entry.away_since_ms)
    };
    shared.keep_away_since(&pc, before, after);
    if let Some(session) = &session {
        let was_away = session.held_while_away();
        {
            let _notify = session.notify_send.lock().await;
            let was_held = session.notifications_held();
            session.hold_for_proximity(outcome.hold);
            if was_held && !session.notifications_held() {
                // Back: one snapshot, which never alerts on the PC.
                shared.send_notification_snapshot_locked(session).await;
            }
            if let Some(message) = outcome.send
                && shared.offers(&pc, CAP).unwrap_or(false)
                && let Ok(env) = Envelope::new(wire::STATE, &message)
            {
                let _ = session.send(env).await;
            }
        }
        if outcome.stop {
            stop_trusted(shared, session).await;
        }
        let released = was_away && !outcome.hold;
        if released {
            shared.send_missed_texts_and_calls(session).await;
        }
        if released || (outcome.back && control) {
            shared.send_photos_changed(session).await;
        }
    }
    if let Some(view) = outcome.emit {
        if view.state != State::Near {
            tracing::info!(pc = %pc.short(), state = view.state.as_str(), reason = view.reason.map(Reason::as_str), "proximity");
        } else {
            tracing::debug!(pc = %pc.short(), reason = view.reason.map(Reason::as_str), "near");
        }
        shared.emit(NodeEvent::Proximity { device: pc, view: Some(view) });
    }
}

/// Phone side: ends mirroring, app windows, the pointer, the camera and the
/// microphone with `session`'s PC, as the phone moved away. Each viewer is
/// told why by code (`mirror.notice` `phone_away`), and `mirror.stop` carries
/// no reason: a reason is free text that older PCs show as it is.
async fn stop_trusted(shared: &Arc<Shared>, session: &Session) {
    let pc = session.peer;
    let mirrors = shared.take_outgoing_mirror_sessions(&pc);
    shared.end_mirror_sends(&pc);
    tracing::info!(pc = %pc.short(), mirrors = mirrors.len(), "ending trusted sessions: the phone moved away");
    for mirroring in &mirrors {
        let _ = crate::mirror::notice(session, *mirroring, NOTICE_PHONE_AWAY, None).await;
        let _ = crate::mirror::stop(session, *mirroring, None).await;
    }
    let platform = shared.platform.clone();
    let pointer = shared.we_offer(crate::MIRROR_POINTER);
    let _ = tokio::task::spawn_blocking(move || {
        platform.mirror_forbidden(&pc);
        for mirroring in mirrors {
            platform.mirror_stop_requested(&pc, mirroring);
        }
        platform.webcam_stop_requested(&pc);
        platform.mic_stop_requested(&pc);
        if pointer {
            platform.pointer_leave(&pc);
        }
    })
    .await;
    let _ = crate::webcam::stop(session).await;
    let _ = crate::mic::stop(session).await;
}

/// Phone side: the timers the evaluator sleeps on. An entry's deadline only
/// names times still ahead (one that passed would stay passed), so the
/// deadlines armed last round say which entries ran out since.
#[derive(Default)]
pub(super) struct Timers {
    pub(super) armed: HashMap<DeviceId, u64>,
}

impl Timers {
    /// Adds the PCs whose timer ran out by `now` to `dirty`, arms each PC's
    /// next deadline and returns the earliest.
    pub(super) fn due(
        &mut self,
        pcs: &HashMap<DeviceId, PcEntry>,
        now: u64,
        dirty: &mut Vec<DeviceId>,
    ) -> Option<u64> {
        for (pc, at) in &self.armed {
            if *at <= now && pcs.contains_key(pc) && !dirty.contains(pc) {
                dirty.push(*pc);
            }
        }
        self.armed = pcs.iter().filter_map(|(pc, e)| Some((*pc, e.deadline(now)?))).collect();
        self.armed.values().min().copied()
    }
}

/// Phone side: the task that judges each PC again when something changed or
/// a timer ran out. One task, so verdicts go out in order.
pub(crate) fn start(shared: &Arc<Shared>) {
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.child_token();
    tokio::spawn(async move {
        let mut timers = Timers::default();
        loop {
            let (dirty, deadline) = {
                let Some(shared) = weak.upgrade() else { return };
                let mut st = shared.proximity.lock();
                let now = now_ms();
                let mut dirty: Vec<DeviceId> = st.dirty.drain().collect();
                let deadline = timers.due(&st.pcs, now, &mut dirty);
                (dirty, deadline.map(|at| at.saturating_sub(now)))
            };
            if !dirty.is_empty() {
                let Some(shared) = weak.upgrade() else { return };
                for pc in dirty {
                    evaluate(&shared, pc).await;
                }
                continue;
            }
            let Some(shared) = weak.upgrade() else { return };
            let wake = shared.proximity.wake.clone();
            drop(shared);
            tokio::select! {
                // A poke since the state was read left a permit, so it isn't missed.
                _ = wake.notified() => {}
                _ = async {
                    match deadline {
                        Some(ms) => tokio::time::sleep(Duration::from_millis(ms.max(1))).await,
                        None => std::future::pending().await,
                    }
                } => {}
                _ = cancel.cancelled() => return,
            }
        }
    });
}
