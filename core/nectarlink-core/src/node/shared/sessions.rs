// SPDX-License-Identifier: MPL-2.0

use super::*;

/// How long a new session waits for the mouse of the one it replaced to leave.
const POINTER_LEAVES_WITHIN: Duration = Duration::from_secs(2);

/// How long a tunnel's check waits for the other device to have taken it in.
const PROBE_HEARD_WITHIN: Duration = Duration::from_secs(1);

impl Shared {
    /// Registers an established session, resolving duplicates: if both
    /// devices dialed at once, the connection opened by the device with the
    /// lower ID wins on both sides.
    pub(in crate::node) fn register_session(
        self: &Arc<Self>,
        conn: Connection,
        dialer: DeviceId,
        streams: (iroh::endpoint::SendStream, iroh::endpoint::RecvStream),
        remote: nectarlink_protocol::messages::Hello,
    ) -> Option<Arc<Session>> {
        let peer = crate::device_id(&conn.remote_id());
        if self.turns_away(&conn, &peer) {
            return None;
        }
        let is_usb = self.is_usb_connection(&conn);
        #[cfg(feature = "test-support")]
        self.holds.pass_blocking("register.usb_read");
        // One new session at a time: what's settled here stays so until it's in the map, and what
        // an older one of the same device said is never stored over a newer one's.
        let _turn = lock(&self.registering);
        {
            let sessions = lock(&self.sessions);
            if self.takes_no_sessions() {
                drop(sessions);
                conn.close(VarInt::from_u32(CLOSE_NORMAL), self.stopping_reason());
                return None;
            }
            if let Some(existing) = sessions.get(&peer).filter(|s| s.is_alive()) {
                // One that sleeps lost its sessions as its app was stopped, however new they are.
                let kept_for =
                    if self.sleeps(&peer) { KEPT_OVER_A_SLEEPERS_GREETING } else { KEPT_OVER_A_GREETING };
                let over_there = !is_usb && dialer == peer && existing.started.elapsed() >= kept_for;
                if !over_there && keeps_existing_session(is_usb, existing, dialer) {
                    drop(sessions);
                    conn.close(VarInt::from_u32(CLOSE_DUPLICATE), b"duplicate");
                    return None;
                }
            }
        }
        // Not under the sessions lock: whoever looks for a session, of any device, waits for
        // that, and the disk can be slow. And before the session is in the map: whoever finds it
        // there goes by what's stored.
        #[cfg(feature = "test-support")]
        self.holds.pass_blocking("register.store");
        let (effective_device, caps) = self.store_hello(&peer, &remote);
        // Things may have changed meanwhile.
        if self.turns_away(&conn, &peer) {
            return None;
        }

        // Read before the sessions lock, which the proximity side doesn't nest in.
        let held_while_away = self.holds_while_away(&peer);
        let mut sessions = lock(&self.sessions);
        // Shutting down: `Node::shutdown` cancels, then takes the sessions under
        // this lock, so one registered after that would outlive it. The same with
        // this app about to be stopped (`Node::suspend`).
        if self.takes_no_sessions() {
            drop(sessions);
            conn.close(VarInt::from_u32(CLOSE_NORMAL), self.stopping_reason());
            return None;
        }
        // The same with unpairing, which removes the device and then its session (read from
        // memory: it was just read above).
        if !self.store.is_paired(&peer).unwrap_or(false) {
            drop(sessions);
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), UNPAIRED);
            return None;
        }
        // The PC says `pc_active` only when it changes, so a new session takes it over.
        let quieted = sessions.get(&peer).is_some_and(|s| s.is_quieted());
        let mut carries_on = false;
        // The one looked at above, unless it ended since: only this puts any there.
        if let Some(existing) = sessions.get(&peer).filter(|s| s.is_alive()) {
            carries_on = moves_to_the_cable(is_usb, existing.path());
            existing.close(CLOSE_DUPLICATE, b"duplicate");
        }

        let localsend = remote.localsend_fingerprint().map(str::to_ascii_lowercase);
        let localsend_changed = {
            let mut known = lock(&self.paired_localsend);
            match &localsend {
                Some(f) => known.insert(peer, f.clone()).as_ref() != Some(f),
                None => known.remove(&peer).is_some(),
            }
        };
        if localsend_changed {
            self.emit(NodeEvent::LocalSendChanged);
        }

        // The pen starts afresh with the session, before it can carry any:
        // the other side's numbering may have started over with it (its app
        // restarted).
        lock(&self.pens).remove_peer(&peer);
        self.listen_for_usb_only(peer, &conn);
        let weak = Arc::downgrade(self);
        let no_history = caps.contains("clip.no_history");
        let may_rest = caps.contains(nectarlink_protocol::capabilities::LINK_REST);
        let session = Session::spawn(self, conn, dialer, streams, no_history, may_rest, move |ended| {
            if let Some(shared) = weak.upgrade() {
                shared.on_session_end(&ended);
            }
        });
        // Held before it's in the map, where a notification posted now would find
        // it: replacing a held session must not let one out (prime_proximity below
        // is too late for that).
        session.hold_for_proximity(held_while_away);
        session.carries_on.store(carries_on, std::sync::atomic::Ordering::Relaxed);
        if quieted {
            session.set_quieted(true);
        }
        // Also one that had just ended by itself, without its end being dealt with yet.
        let replaced = sessions.insert(peer, session.clone());
        if replaced.is_some() {
            // Asked for over the old one. Under the lock: nothing can be asked over the new one yet.
            lock(&self.pc_views).remove(&peer);
            lock(&self.remote).session_over(&peer);
            // A phone's question or view was for that connection alone. Said here on both sides:
            // the one that asked would wait for an answer that no longer comes.
            self.end_phone_screen_with(&peer, crate::PhoneScreenEnd::Lost);
        }
        drop(sessions);
        // The session it replaced ends as not the current one, so its own end
        // tears nothing down (`on_session_end`). Its mirrorings end here
        // instead: their streams went with it, and a peer whose app restarted
        // and dialed again has forgotten them. Left running, each restart left
        // another app window's display, encoder and wake lock on the phone
        // (#1613). Before `start`: nothing from the new session is recorded yet.
        if replaced.is_some() {
            self.stop_outgoing_mirrors(peer);
            // To another PC's user it's a lost connection like any other, and so is
            // what they were allowed once. A phone goes on with it: it's back at
            // once, as when its cable is plugged in.
            if self.is_desktop(&peer) {
                self.lose_one_time_view(&peer, true);
            }
            crate::wifi_share::session_over(self, &peer);
            // The same for the list of outputs: a phone with it open asks again
            // over each new session, and one whose app restarted doesn't look.
            self.deck.outputs.stop_looking(&peer);
            self.deck.outputs.tell(&self.platform);
            self.deck.backlights.stop_looking(&peer);
            self.deck.backlights.tell(&self.platform);
        }
        lock(&self.dial_failures).remove(&peer);
        lock(&self.declined_by_peer).remove(&peer);
        if !self.has_cable(&peer) {
            // It would have refused this with the switch still on.
            lock(&self.cable_only_there).remove(&peer);
        }
        if !session.on_bluetooth() {
            // And this with "Bluetooth only" on.
            self.note_bluetooth_only_there(&peer, false);
        }
        self.dialed_as_paired(peer);

        tracing::info!(peer = %peer.short(), path = ?session.carried_by(), "connected");
        let allow_wan = self.away_mode();
        let addrs: Vec<SocketAddr> = session
            .remote_ip_addrs()
            .into_iter()
            .filter(|a| {
                !crate::loopback::is_this_computer(a.ip())
                    && (allow_wan || self.is_lan_peer_ip(&peer, a.ip()))
            })
            .collect();
        let persisted_addrs = self.addrs_to_store(&peer, &addrs);
        if let Err(e) = self.store.record_seen(&peer, crate::now_unix(), &persisted_addrs) {
            tracing::warn!(error = %e, "failed to record peer addresses");
        }
        self.remember_addrs(&peer, &persisted_addrs);
        if let Some(info) = effective_device {
            self.emit(NodeEvent::PeerInfoChanged { device: peer, info });
        }
        self.emit(NodeEvent::PeerPowerChanged { device: peer, power: remote.power.effective() });
        self.say_bluetooth_only_changed(&peer);
        self.refresh_capabilities(&peer);
        // Before anything goes out on it: notifications held while away stay held.
        self.prime_proximity(&session);
        self.woke(&peer);
        self.publish_new_session(&session);
        // Only now: nothing the peer sends is handled before it's online here.
        let pointer_of = replaced.filter(|_| self.we_offer(crate::MIRROR_POINTER));
        // The cable was plugged in, and the peer's app goes on: so does its mouse, if it's here.
        if let Some(old) = pointer_of.as_ref().filter(|_| carries_on) {
            crate::pointer::goes_on(self, old, &session);
        }
        match pointer_of.filter(|_| !carries_on) {
            // Its mouse was on this device through the old one, and can't be sent back
            // over that any more. Left here, it would keep others out, and a button down.
            // Awaited, or it could take away one that comes in over the new session.
            Some(old) => {
                let (platform, session) = (self.platform.clone(), session.clone());
                tokio::spawn(async move {
                    let left = async {
                        crate::pointer::end(&old).await;
                        let _ = tokio::task::spawn_blocking(move || platform.pointer_leave(&peer)).await;
                    };
                    if tokio::time::timeout(POINTER_LEAVES_WITHIN, left).await.is_err() {
                        tracing::warn!(peer = %peer.short(), "a lost connection's mouse takes long to leave");
                    }
                    session.start();
                });
            }
            None => session.start(),
        }
        self.queue_notify.notify_waiters();
        // Notes written while it was away.
        crate::chat::send_waiting(self, peer);

        // Unlock keys it was meant to forget while away. A task of its own: a
        // Linux forget waits for the phone's answer.
        {
            let (shared, session) = (self.clone(), session.clone());
            tokio::spawn(async move {
                let _ = crate::unlock::send_owed_forgets(shared, session).await;
            });
        }

        // Bring the peer up to date with state it may have missed.
        let battery = self.local.read().unwrap_or_else(|e| e.into_inner()).battery.clone();
        // Its own task: confirming the cancels waits for a reply.
        let (shared, s) = (self.clone(), session.clone());
        tokio::spawn(async move { shared.send_pending_transfer_cancels(&s).await });
        let shared = self.clone();
        let s = session.clone();
        tokio::spawn(async move {
            if let Some(battery) = battery
                && let Ok(env) = Envelope::new(types::EVENT_BATTERY, &battery)
            {
                let _ = s.send(env).await;
            }
            shared.send_media_state(&s).await;
            shared.send_held_notifications(&s).await;
            shared.send_hidden_apps(&s).await;
            shared.send_notification_snapshot(&s).await;
            shared.send_call_state(&s).await;
            shared.send_toggles_state(&s).await;
            shared.send_allows(&s).await;
            shared.tell_send_helper(&s).await;
            shared.send_bridge_state(&s).await;
            shared.send_doorbell_end(&s).await;
            crate::actions::send_wake_info(&shared, &s).await;
            crate::beacon::send_key(&shared, &s).await;
            shared.send_proximity_hello(&s).await;
            crate::actions::send_active_tasks(&shared, &s).await;
            shared.send_deck(&s).await;
            shared.send_update_hints(&s).await;
        });
        Some(session)
    }

    /// Closes `conn`, a new one of `peer`, when it may not be a session as things are now.
    fn turns_away(&self, conn: &Connection, peer: &DeviceId) -> bool {
        if conn.close_reason().is_some() {
            return true;
        }
        if !self.is_connection_still_allowed(conn) {
            tracing::debug!(peer = %peer.short(), "refusing session on non-LAN path while away_mode is off");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), self.path_refusal(peer));
            return true;
        }
        // Unpaired while the handshake ran (both sides check before it).
        if !self.store.is_paired(peer).unwrap_or(false) {
            tracing::debug!(peer = %peer.short(), "refusing session: no longer paired");
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), UNPAIRED);
            return true;
        }
        // Either side may have dialed: while the user has reconnecting off,
        // this device stays disconnected from that one.
        if !self.reconnects(peer) {
            tracing::debug!(peer = %peer.short(), "refusing session: reconnecting is off for this device");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
            return true;
        }
        false
    }

    /// Stores what `peer` says about itself as it connects. Returns how it's described from now
    /// on, and what it offers.
    fn store_hello(
        &self,
        peer: &DeviceId,
        remote: &nectarlink_protocol::messages::Hello,
    ) -> (Option<DeviceInfo>, std::collections::BTreeSet<String>) {
        // Before 0.1.8 no pairing said which account on the computer it was for, and before
        // 0.1.9 none said which computer.
        let place =
            Place { account: remote.account().map(Into::into), computer: remote.computer().map(Into::into) };
        if let Err(e) = self.store.learn_place(peer, &place) {
            tracing::warn!(error = %e, "failed to store the peer's account and computer");
        }
        let remote_device = remote.device.clone().sanitized();
        if let Err(e) = self.update_peer_info(peer, &remote_device) {
            tracing::warn!(error = %e, "failed to update peer info");
        }
        // What the apps show is what's stored, so the event carries that.
        let effective_device = self.store.get_peer(peer).ok().flatten().map(|p| p.info);
        let caps = features::sanitize_capabilities(remote.caps.clone());
        let was_too_old = self.store.peer(peer).ok().flatten().is_some_and(|p| self.is_too_old(&p));
        if let Err(e) = self.store.update_capabilities(peer, Some(&caps), Some(remote.power.effective())) {
            tracing::warn!(error = %e, "failed to update peer capabilities");
        }
        // It got this far, so it isn't any more (`takes_hello`).
        if was_too_old {
            self.emit(NodeEvent::TooOldChanged { device: *peer, too_old: false });
        }
        (effective_device, caps)
    }

    fn on_session_end(&self, ended: &Arc<Session>) {
        let paired = self.store.is_paired(&ended.peer).unwrap_or(false);
        let mut sessions = lock(&self.sessions);
        let current = sessions.get(&ended.peer).is_some_and(|current| Arc::ptr_eq(current, ended));
        #[cfg(feature = "test-support")]
        self.session_ends.record(ended, current);
        if current {
            sessions.remove(&ended.peer);
            if !ended.goes_along() {
                // An older version is there now.
                lock(&self.go_along).remove(&ended.peer);
            }
            self.forget_session_state(&ended.peer);
            if paired {
                // Why, as QUIC tells it: timed out, closed by the other side...
                let reason = ended.conn.close_reason().map(|r| r.to_string()).unwrap_or_default();
                let cut = ended.was_cut();
                tracing::info!(peer = %ended.peer.short(), %reason, cut, "disconnected");
                // One that sleeps goes silent whenever its app is stopped.
                if cut && !self.sleeps(&ended.peer) {
                    crate::diag::health::count_cut(&ended.peer);
                }
                let now = crate::now_unix();
                self.slept_or_left(ended, now);
                // Still under the lock: a new session for the peer can't
                // register (and say it's online) until this is said, so a
                // stale "offline" never lands after a fresh "online".
                self.set_link(ended.peer, LinkState::Offline { last_seen: Some(now) });
            }
            drop(sessions);
            self.stop_session_streams(&ended.peer);
            let _ = self.store.clear_send_queue_retry_delays(&ended.peer);
            self.queue_notify.notify_waiters();
        }
    }

    /// The session with `peer` is over, by a lost connection or unpairing:
    /// forgets what was only for it.
    pub(in crate::node) fn forget_session_state(&self, peer: &DeviceId) {
        self.clear_remote_ring(*peer, None);
        self.lose_one_time_view(peer, self.store.is_paired(peer).unwrap_or(false));
        self.end_phone_screen_with(peer, crate::PhoneScreenEnd::Lost);
        lock(&self.pc_views).remove(peer);
        lock(&self.pc_camera_sessions).remove(peer);
        lock(&self.pc_camera_views).remove(peer);
        lock(&self.watch_offers).remove(peer);
        lock(&self.pens).remove_peer(peer);
        self.secure_desktop.on_peer_disconnected(self, peer);
        lock(&self.storage).remove_peer(peer);
        lock(&self.remote).session_over(peer);
        self.toggles.remove_peer(peer);
        self.deck.remove_peer(peer);
        self.proximity_session_ended(peer);
        crate::wifi_share::session_over(self, peer);
    }

    /// The other half of [`Self::forget_session_state`]: ends what ran over
    /// the session, on the platform's side too.
    pub(in crate::node) fn stop_session_streams(&self, peer: &DeviceId) {
        self.stop_showing_all(peer);
        self.stop_webcam(peer);
        self.stop_mic(peer);
        // One that was agreed on, and whose sound hadn't come yet.
        self.stop_call_audio_test(peer);
        self.end_mirror_sends(peer);
        // It may have been the last phone that looked at this PC's outputs.
        self.deck.outputs.tell(&self.platform);
        self.deck.backlights.tell(&self.platform);
        // A PC gone while its mouse was here can't send it back.
        if self.we_offer(crate::MIRROR_POINTER) {
            let peer = *peer;
            let platform = self.platform.clone();
            tokio::task::spawn_blocking(move || platform.pointer_leave(&peer));
        }
        self.stop_outgoing_mirrors(*peer);
    }

    /// Ends what this device was sending `peer` (its screen, app windows,
    /// sound) on the platform's side.
    pub(crate) fn stop_outgoing_mirrors(&self, peer: DeviceId) {
        let outgoing = self.take_outgoing_mirror_sessions(&peer);
        if outgoing.is_empty() {
            return;
        }
        let platform = self.platform.clone();
        tokio::task::spawn_blocking(move || {
            for session_id in outgoing {
                platform.mirror_stop_requested(&peer, session_id);
            }
        });
    }

    pub(in crate::node) fn start_supervisor(self: &Arc<Self>, peer: DeviceId) {
        self.start_supervisor_after(peer, false);
    }

    /// Starts keeping `peer` connected, after a change on this device alone
    /// (`own_change`, [`DialView::own_change`]) or on both.
    pub(in crate::node) fn start_supervisor_after(self: &Arc<Self>, peer: DeviceId, own_change: bool) {
        let mut supervisors = lock(&self.supervisors);
        if supervisors.contains_key(&peer) {
            return;
        }
        let wake = Arc::new(Notify::new());
        let own_change = Arc::new(std::sync::atomic::AtomicBool::new(own_change));
        let reconnect_on = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let give_up_dial = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let by_pairing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel = self.cancel.child_token();
        supervisors.insert(
            peer,
            Supervisor {
                wake: wake.clone(),
                own_change: own_change.clone(),
                reconnect_on: reconnect_on.clone(),
                give_up_dial: give_up_dial.clone(),
                by_pairing: by_pairing.clone(),
                cancel: cancel.clone(),
            },
        );
        let signals = DialSignals { wake, own_change, reconnect_on, give_up_dial, by_pairing };
        tokio::spawn(maintain(Arc::downgrade(self), peer, signals, cancel));
    }

    pub(in crate::node) fn wake_supervisor(&self, peer: &DeviceId) {
        if let Some(sup) = lock(&self.supervisors).get(peer) {
            sup.wake.notify_one();
        }
    }

    /// [`Self::wake_supervisor`] for Reconnect turned back on: a change on
    /// this device ([`DialView::own_change`]), and one the user asked for, so
    /// it ends a wait for a redial whatever the cooldown on wakes, and starts
    /// the backoff over.
    pub(in crate::node) fn wake_supervisor_for_reconnect_on(&self, peer: &DeviceId) {
        self.wake_supervisor_reconnecting(peer, false);
    }

    /// [`Self::wake_supervisor_for_reconnect_on`] for Reconnect turned back on
    /// by pairing again. That is a change on both devices: if neither deferred
    /// its dial, both would connect at once, and what went out over the
    /// connection that loses would be lost with it.
    pub(in crate::node) fn wake_supervisor_for_pairing(&self, peer: &DeviceId) {
        self.wake_supervisor_reconnecting(peer, true);
    }

    /// The user asks for every device that isn't connected: each is dialed now, also when its
    /// connections kept ending soon and a wake has cut a wait short already
    /// ([`Self::wake_supervisor_for_reconnect_on`]). One whose Reconnect is off stays as it is.
    pub(in crate::node) fn reconnect_now(&self) {
        let peers: Vec<DeviceId> = lock(&self.supervisors).keys().copied().collect();
        for peer in peers {
            if self.session(&peer).is_none() && self.reconnects(&peer) {
                self.wake_supervisor_for_reconnect_on(&peer);
            }
        }
    }

    fn wake_supervisor_reconnecting(&self, peer: &DeviceId, by_pairing: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        if let Some(sup) = lock(&self.supervisors).get(peer) {
            sup.own_change.store(!by_pairing, Relaxed);
            sup.by_pairing.store(by_pairing, Relaxed);
            sup.reconnect_on.store(true, Relaxed);
            sup.wake.notify_one();
        }
    }

    /// Forgets a Reconnect the supervisor hasn't acted on yet, as Reconnect
    /// was turned off again.
    pub(in crate::node) fn forget_reconnect_on(&self, peer: &DeviceId) {
        if let Some(sup) = lock(&self.supervisors).get(peer) {
            sup.reconnect_on.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Dials a paired device and runs the handshake.
    pub(in crate::node) async fn dial(
        self: &Arc<Self>,
        peer: DeviceId,
        lan_timeouts: &mut u32,
    ) -> Result<Arc<Session>> {
        struct CloseOnDrop(Option<Connection>);
        impl Drop for CloseOnDrop {
            fn drop(&mut self) {
                if let Some(conn) = self.0.take() {
                    conn.close(VarInt::from_u32(CLOSE_NORMAL), b"dial cancelled");
                }
            }
        }

        #[cfg(feature = "test-support")]
        self.holds.pass("dial.start").await;
        // Only a connect timeout continues the streak, not a stalled hello.
        let previous = std::mem::take(lan_timeouts);
        let usb = self.usb_peer_addr(&peer);
        let mut addr = EndpointAddr::new(crate::public_key(&peer)?);
        if let Some(usb_addr) = usb {
            addr = addr.with_ip_addr(usb_addr);
        } else if self.usb_only() || self.bluetooth_only.here(&peer) {
            // No cable or Bluetooth link, and nothing else may be tried.
            return Err(Error::Offline);
        }
        let within = if self.sleeps_here() { OPEN_DIAL_TIMEOUT } else { DIAL_TIMEOUT };
        let conn = match tokio::time::timeout(within, self.endpoint.connect(addr, ALPN_SESSION)).await {
            Ok(Ok(conn)) => conn,
            Err(_)
            | Ok(Err(
                ConnectError::Connection { source: ConnectionError::TimedOut, .. }
                | ConnectError::Connecting {
                    source: ConnectingError::ConnectionError { source: ConnectionError::TimedOut, .. },
                    ..
                },
            )) => {
                if usb.is_none() && self.local_network.load(std::sync::atomic::Ordering::Relaxed) {
                    *lan_timeouts = previous.saturating_add(1);
                }
                self.count_unreached_dial(peer);
                return Err(Error::Timeout);
            }
            Ok(Err(e)) => {
                self.count_unreached_dial(peer);
                return Err(crate::error::net(e));
            }
        };
        let mut guard = CloseOnDrop(Some(conn));
        #[cfg(feature = "test-support")]
        self.holds.pass("dial.connected").await;
        let conn_ref = guard.0.as_ref().expect("connection present");
        let usb_verified = self.verify_usb_connection(conn_ref).await;
        if !usb_verified || !self.wait_connection_allowed(conn_ref).await {
            tracing::debug!(peer = %peer.short(), "refusing outgoing session on non-LAN path while away_mode is off");
            if let Some(c) = guard.0.take() {
                c.close(VarInt::from_u32(CLOSE_NORMAL), self.path_refusal(&peer));
            }
            if usb_verified {
                // Reached, but over no direct path this device may use.
                self.count_unreached_dial(peer);
            }
            return Err(Error::Offline);
        }
        // The other device connected while this dialed (a dial can take many
        // seconds to reach a device that was off, and lands when it comes back):
        // no hello. Greeting would make a second session, and settling the pair
        // closes one with whatever was on its way over it. Except over the cable,
        // where it greets whenever `register_session` would let it replace the
        // session, by the same rule ([`keeps_existing_session`]). Not by the
        // session's path: that reads as the cable as soon as the peer has a
        // tunnel, also for a session that came up another way before it.
        if let Some(existing) = self.session(&peer)
            && (!self.is_usb_connection(conn_ref) || keeps_existing_session(true, &existing, self.id))
        {
            tracing::debug!(peer = %peer.short(), "not greeting: already connected");
            return Ok(existing);
        }
        // Reconnecting was turned off while this dialed: no hello, so the other
        // device doesn't register a session this one would close at once.
        let Some(_handshake) = self.begin_handshake(peer, conn_ref) else {
            tracing::debug!(peer = %peer.short(), "not greeting: shutting down, or reconnecting is off for this device");
            return Err(Error::Declined);
        };
        let hello = session::local_hello(self, &peer);
        let takes = |remote: &nectarlink_protocol::messages::Hello| self.takes_hello(&peer, conn_ref, remote);
        let (send, recv, remote) = match session::handshake_dialer(conn_ref, &hello, takes).await {
            Ok(parts) => parts,
            Err(e) => {
                self.note_dial_refusal(peer, conn_ref);
                return Err(e);
            }
        };
        #[cfg(feature = "test-support")]
        self.holds.pass("dial.greeted").await;
        // Asked anew, as the greeting took a while; `register_session` refuses it.
        self.is_connection_allowed(guard.0.as_ref().expect("connection present")).await;
        let conn = guard.0.take().expect("connection present");
        let answered = conn.clone();
        match self.register_session(conn, self.id, (send, recv), remote).or_else(|| self.session(&peer)) {
            Some(session) => Ok(session),
            None => {
                self.note_dial_refusal(peer, &answered);
                Err(Error::Offline)
            }
        }
    }

    /// Counts a dial that didn't reach `peer` directly, for the Connection
    /// Doctor's AP isolation check.
    fn count_unreached_dial(&self, peer: DeviceId) {
        *lock(&self.dial_failures).entry(peer).or_insert(0) += 1;
    }

    /// The reason to give for closing a connection of `peer` on a path that isn't allowed.
    pub(crate) fn path_refusal(&self, peer: &DeviceId) -> &'static [u8] {
        if self.bluetooth_only.here(peer) { BLUETOOTH_ONLY } else { self.network_refusal() }
    }

    /// The same for a connection to pair, which a device that's only reached over Bluetooth
    /// may make too.
    pub(crate) fn network_refusal(&self) -> &'static [u8] {
        if self.usb_only() { USB_ONLY } else { AWAY_OFF }
    }

    /// Remembers it when `peer` closes `conn` because USB only is on there: from then on
    /// this device keeps a session with it on the cable too, however fast the network is.
    /// Listens from the start: a reset right behind the reason takes its place in
    /// `Connection::close_reason`.
    fn listen_for_usb_only(&self, peer: DeviceId, conn: &Connection) {
        let closed = conn.weak_handle().closed();
        let there = self.cable_only_there.clone();
        self.runtime.spawn(async move {
            if closed.await.is_some_and(|closed| closed_as_usb_only(&closed.reason)) {
                lock(&there).insert(peer);
            }
        });
    }

    /// Remembers that `peer` turned this dial away because reconnecting to
    /// this device is off on it (`reconnect off`, from its accept or its
    /// `register_session`), or because this device was removed there.
    fn note_dial_refusal(&self, peer: DeviceId, conn: &Connection) {
        if conn.close_reason().is_some_and(|reason| closed_as_usb_only(&reason)) {
            lock(&self.cable_only_there).insert(peer);
        }
        if closed_as_bluetooth_only(conn) {
            self.note_bluetooth_only_there(&peer, true);
        }
        if closed_as_reconnect_off(conn) {
            lock(&self.declined_by_peer).insert(peer);
        } else if closed_as_unpaired(conn) {
            let refused = {
                let mut all = lock(&self.removed_by_peer);
                let refused = all.entry(peer).or_insert(0);
                *refused += 1;
                *refused
            };
            if refused == REMOVED_AFTER {
                tracing::info!(peer = %peer.short(), "it removed this device: not dialing it any more");
                self.emit(NodeEvent::RemovedByPeer { device: peer, removed: true });
                // An iPhone's app has the key, not this store: it's told either way.
                if self.sleeps_here() || self.doorbell_is_set(&peer) {
                    self.forget_doorbell(&peer);
                }
            }
        }
    }

    /// Whether `peer` removed this device ([`PairedDevice::removed_by_peer`]).
    pub(in crate::node) fn removed_by_peer(&self, peer: &DeviceId) -> bool {
        lock(&self.removed_by_peer).get(peer).is_some_and(|refused| *refused >= REMOVED_AFTER)
    }

    /// `peer` has this device in its list again, or still.
    pub(in crate::node) fn dialed_as_paired(&self, peer: DeviceId) {
        if lock(&self.removed_by_peer).remove(&peer).is_some() {
            self.emit(NodeEvent::RemovedByPeer { device: peer, removed: false });
        }
    }

    /// Starts a session handshake with `peer` over `conn`, unless this node is
    /// shutting down or reconnecting to `peer` is off: then `conn` is closed
    /// (as turned away, for the switch), and `None`. Each is read and the
    /// handshake recorded under one lock, and shutting down or turning the
    /// switch off closes what's recorded afterwards ([`Self::close_handshakes`]),
    /// so a handshake that saw neither is closed: it can't greet the other
    /// device (which would register the session and show this one online) or
    /// register here after either.
    pub(in crate::node) fn begin_handshake(
        &self,
        peer: DeviceId,
        conn: &Connection,
    ) -> Option<Handshake<'_>> {
        let mut handshakes = lock(&self.handshakes);
        if self.takes_no_sessions() {
            drop(handshakes);
            conn.close(VarInt::from_u32(CLOSE_NORMAL), self.stopping_reason());
            return None;
        }
        if !self.reconnects(&peer) {
            drop(handshakes);
            conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
            return None;
        }
        handshakes.entry(peer).or_default().push(conn.clone());
        Some(Handshake { shared: self, peer, id: conn.stable_id() })
    }

    /// Closes the session handshakes under way with `peer`: reconnecting to it was
    /// just turned off.
    pub(in crate::node) fn close_handshakes(&self, peer: &DeviceId) {
        let running = lock(&self.handshakes).remove(peer).unwrap_or_default();
        for conn in running {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
        }
    }

    /// Closes every session handshake under way: this node is shutting down, or its
    /// app is about to be stopped.
    /// Returns how many there were.
    pub(in crate::node) fn close_all_handshakes(&self) -> usize {
        let running: Vec<_> = lock(&self.handshakes).drain().flat_map(|(_, conns)| conns).collect();
        for conn in &running {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), self.stopping_reason());
        }
        running.len()
    }

    /// Verifies a newly connected USB tunnel by completing a QUIC TLS 1.3 handshake
    /// exclusively over `bridge_addr` before trusting `UsbHello`.
    pub(crate) async fn probe_usb_tunnel(self: &Arc<Self>, peer: DeviceId, bridge_addr: SocketAddr) {
        let Ok(key) = crate::public_key(&peer) else {
            self.cancel_pending_usb_port(bridge_addr.port());
            return;
        };
        let Ok(builder) = Endpoint::builder(presets::Minimal)
            .crypto_provider(crate::tls::provider())
            .secret_key(self.secret.clone())
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind_addr(SocketAddr::from(([127, 0, 0, 1], 0)))
        else {
            self.cancel_pending_usb_port(bridge_addr.port());
            return;
        };
        let Ok(probe_ep) = builder.bind().await else {
            self.cancel_pending_usb_port(bridge_addr.port());
            return;
        };
        // The tunnel takes nothing from a port it doesn't know.
        struct ProbePort<'a>(&'a Shared, Option<u16>);
        impl Drop for ProbePort<'_> {
            fn drop(&mut self) {
                if let Some(port) = self.1 {
                    lock(&self.0.usb_probe_ports).remove(&port);
                }
            }
        }
        let port = probe_ep.bound_sockets().first().map(SocketAddr::port);
        if let Some(port) = port {
            lock(&self.usb_probe_ports).insert(port);
        }
        let _port = ProbePort(self, port);
        let addr = EndpointAddr::new(key).with_ip_addr(bridge_addr);
        let Ok(Ok(conn)) = tokio::time::timeout(DIAL_TIMEOUT, probe_ep.connect(addr, ALPN_SESSION)).await
        else {
            self.cancel_pending_usb_port(bridge_addr.port());
            probe_ep.close().await;
            return;
        };
        // Closed as soon as it was up here, it could be gone before the other device had it up,
        // which then never learned that the tunnel is good: a session it had dialed stayed on
        // Wi-Fi. Waited for before anything dials through the tunnel, which answers only
        // whoever spoke last.
        let _ = tokio::time::timeout(PROBE_HEARD_WITHIN, conn.handshake_confirmed()).await;
        if !self.verify_usb_connection(&conn).await || self.usb_peer_addr(&peer) != Some(bridge_addr) {
            self.cancel_pending_usb_port(bridge_addr.port());
        }
        conn.close(VarInt::from_u32(CLOSE_NORMAL), b"usb probe");
        probe_ep.close().await;
    }

    /// Tells `session`'s peer of the newest builds this device heard of.
    async fn send_update_hints(&self, session: &Session) {
        if !self.offers(&session.peer, nectarlink_protocol::messages::UPDATE_HINT).unwrap_or(false) {
            return;
        }
        let hints: Vec<(String, String)> = lock(&self.update_hints).clone().into_iter().collect();
        for (channel, version) in hints {
            let hint = nectarlink_protocol::messages::UpdateHint { channel, version };
            if let Ok(env) = Envelope::new(types::EVENT_UPDATE, &hint) {
                let _ = session.send(env).await;
            }
        }
    }

    /// Sends a message to every connected device.
    pub(in crate::node) async fn broadcast(&self, env: Envelope) {
        for session in self.live_sessions() {
            if let Err(e) = session.send(env.clone()).await {
                tracing::debug!(peer = %session.peer.short(), error = %e, "broadcast failed");
            }
        }
    }
}
