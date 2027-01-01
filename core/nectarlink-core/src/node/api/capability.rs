// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Capabilities ----

    /// What works with a paired device, and how to unlock what doesn't.
    /// Changes arrive as [`NodeEvent::Capabilities`]. Before the device has
    /// connected once, its capabilities are unknown and most features show
    /// as locked.
    pub fn capabilities(&self, peer: DeviceId) -> Result<CapabilityMatrix> {
        self.shared.capability_matrix(&peer)
    }

    /// Measures the connection to a connected paired device on the path it
    /// uses now (#726): about a second of pings for the round trip, then a
    /// couple of seconds each way for throughput, capped in bytes. Throughput
    /// is left out over Bluetooth, with a device too old to answer, and
    /// through a relay unless `over_relay` (one side may be on mobile data).
    pub async fn link_test(&self, peer: DeviceId, over_relay: bool) -> Result<crate::LinkTest> {
        crate::link_test::run(&self.shared, peer, over_relay).await
    }

    /// What a paired device allows this one, for a Permissions screen:
    /// its power level, the Android permissions its features use and
    /// whether it has them (read from what it announces), the toggles it has
    /// on for this device (`None` before 0.1.7 or before it first said), and
    /// whether it takes [`Node::ask_peer`].
    pub fn peer_permissions(&self, peer: DeviceId) -> Result<PeerPermissions> {
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let can_ask = record.caps.contains(PermAsk::CAP);
        Ok(PeerPermissions {
            power: record.power.effective(),
            permissions: features::phone_permissions(&record.info.os, &record.caps),
            allows: lock(&self.shared.peer_allows).get(&peer).cloned(),
            can_ask,
        })
    }

    /// Asks a paired device to show where its user allows `what`
    /// (`perm.ask`, docs/protocol/v0.md §7.5): `"power"`,
    /// `"permission:<id>"` or `"allow:<toggle>"`. The device has to be
    /// connected and offer `perm.ask`.
    pub async fn ask_peer(&self, peer: DeviceId, what: &str) -> Result<()> {
        let ask = PermAsk { what: what.to_owned() };
        if !ask.is_valid() {
            return Err(Error::Protocol(format!("not something to ask for: {what:?}")));
        }
        if !self.shared.offers(&peer, PermAsk::CAP)? {
            return Err(Error::Unsupported);
        }
        let session = self.shared.session(&peer).ok_or(Error::Offline)?;
        session.send(Envelope::new(types::PERM_ASK, &ask)?).await
    }

    /// The per-device toggles (see [`features::DEVICE_TOGGLES`]) with their
    /// current values.
    pub fn device_toggles(&self, peer: DeviceId) -> Result<Vec<(&'static str, bool)>> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        let set = self.shared.store.toggles(&peer)?;
        Ok(features::DEVICE_TOGGLES
            .iter()
            .map(|(name, default)| (*name, set.get(*name).copied().unwrap_or(*default)))
            .collect())
    }

    /// Turns reconnecting to a paired device by itself off or back on.
    ///
    /// Off ("Stop reconnecting"): this device disconnects from it if
    /// connected, stops dialing it, and refuses its connections, until it's
    /// turned back on. It stays paired, and the setting is kept across
    /// restarts. On ("Reconnect"): it dials the device right away.
    pub fn set_reconnect(&self, peer: DeviceId, on: bool) -> Result<()> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if self.shared.reconnects(&peer) == on {
            return Ok(());
        }
        self.shared.store.set_toggle(&peer, RECONNECT_TOGGLE, on)?;
        tracing::info!(peer = %peer.short(), on, "reconnecting");
        if on {
            lock(&self.shared.dial_failures).remove(&peer);
            self.shared.wake_supervisor_for_reconnect_on(&peer);
        } else {
            self.shared.forget_reconnect_on(&peer);
            lock(&self.shared.pc_monitors).ended(&peer);
            self.shared.close_handshakes(&peer);
            if let Some(session) = self.shared.session(&peer) {
                session.close(CLOSE_NORMAL, RECONNECT_OFF);
            }
            self.shared.recheck_send_helpers();
        }
        self.shared.emit(NodeEvent::ReconnectChanged { device: peer, on });
        // A device kept disconnected on purpose isn't waited for.
        self.shared.refresh_asleep(&peer);
        self.shared.relay_scope.notify_one();
        Ok(())
    }

    /// Reaches a paired device over nothing but Bluetooth, or in every way again: no network,
    /// no internet or relay, and no cable. What's connected another way closes.
    ///
    /// It's one setting for the two devices. The other one takes it over once they're
    /// connected over Bluetooth, and either can turn it off then. Until that, it's only on
    /// here, so turning it off again is enough when Bluetooth doesn't work. It's kept across
    /// restarts, and pairing the two again ends it.
    ///
    /// Turning it on is [`Error::Unsupported`] when one of the two has no Bluetooth link
    /// ([`Node::set_bluetooth_link`]), isn't a phone and a PC, or this device only connects
    /// over USB ([`Node::set_usb_only`]): [`PairedDevice::can_be_bluetooth_only`].
    pub fn set_bluetooth_only(&self, peer: DeviceId, on: bool) -> Result<()> {
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        if self.shared.bluetooth_only.here(&peer) == on {
            return Ok(());
        }
        if on && !self.shared.may_keep_to_bluetooth(&record) {
            return Err(Error::Unsupported);
        }
        self.shared.change_bluetooth_only(&peer, on, true)?;
        if let Some(session) = self.shared.session(&peer).filter(|s| s.on_bluetooth()) {
            let shared = self.shared.clone();
            self.shared.runtime.spawn(async move { shared.say_bluetooth_only(&session).await });
        }
        Ok(())
    }

    /// Allows or disallows something for one device, e.g. `"clipboard"`.
    pub fn set_device_toggle(&self, peer: DeviceId, toggle: &str, enabled: bool) -> Result<()> {
        if features::toggle_default(toggle).is_none() {
            return Err(Error::Unsupported);
        }
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        let linux_cleanup = (toggle == crate::unlock::TOGGLE && !enabled)
            .then(|| self.shared.linux_unlock_activity.begin_cleanup(peer));
        self.shared.store.set_toggle(&peer, toggle, enabled)?;
        if toggle == crate::unlock::TOGGLE && enabled {
            // On again: a forget still owed from turning it off would only drop
            // keys made from now on.
            self.shared.store.clear_unlock_forget_pending(&peer)?;
        }
        self.shared.refresh_capabilities(&peer);
        if let Some(session) = self.shared.session(&peer) {
            let shared = self.shared.clone();
            // It hears of a lock screen that waits only while it may unlock this device.
            let offers_change =
                toggle == crate::unlock::TOGGLE && shared.we_offer(crate::linux_unlock::FROM_PHONE);
            self.shared.runtime.spawn(async move {
                shared.send_allows(&session).await;
                if offers_change {
                    shared.send_capabilities(&session, None).await;
                }
            });
        }
        if toggle == notifications::TOGGLE {
            self.notifications_toggled(peer, enabled);
        }
        if toggle == crate::media::TOGGLE {
            self.shared.media_toggled(peer, enabled);
        }
        if [notifications::TOGGLE, crate::media::TOGGLE, crate::calls::TOGGLE].contains(&toggle) {
            self.shared.bridge_toggled(peer, enabled);
        }
        if toggle == crate::toggles::TOGGLE {
            self.shared.toggles_toggled(peer, enabled);
        }
        if toggle == crate::wifi_share::TOGGLE && !enabled {
            crate::wifi_share::turned_off(&self.shared, peer);
        }
        if toggle == crate::wallpaper::TOGGLE {
            self.shared.wallpaper_toggled(peer);
        }
        if toggle == crate::actions::POWER_TOGGLE || toggle == crate::deck::INPUT_TOGGLE {
            crate::deck::watched::permission_changed::<crate::deck::outputs::Outputs>(&self.shared, &peer);
            crate::deck::watched::permission_changed::<crate::deck::backlights::Backlights>(
                &self.shared,
                &peer,
            );
        }
        if (toggle == crate::actions::POWER_TOGGLE || toggle == crate::deck::INPUT_TOGGLE)
            && let Some(session) = self.shared.session(&peer)
        {
            let shared = self.shared.clone();
            let is_power = toggle == crate::actions::POWER_TOGGLE;
            self.shared.runtime.spawn(async move {
                if is_power {
                    crate::actions::send_wake_info(&shared, &session).await;
                }
                shared.send_deck(&session).await;
            });
        }
        if let Some(linux_cleanup) = linux_cleanup {
            // Off on either side ends it: this side drops what it kept (the
            // sealed password on a PC, the keys on a phone), and tells the other.
            // The sealed passwords and what's owed are dealt with here, before
            // anything runs in the background, so turning it straight back on
            // (which drops what's owed) or quitting can't lose or outlive it.
            crate::unlock::record_forget(&self.shared, &peer, crate::unlock::FORGET_UNLOCK, None)?;
            if self.shared.we_offer(crate::linux_unlock::PC) {
                crate::unlock::record_forget(&self.shared, &peer, crate::unlock::FORGET_LINUX, None)?;
            }
            let shared = self.shared.clone();
            self.shared.runtime.spawn(async move {
                let (platform, still) = (shared.platform.clone(), shared.clone());
                let cleanup = linux_cleanup.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _cleanup = cleanup;
                    // Turned back on meanwhile: any key there now is a new one.
                    if !still.toggle_on(&peer, crate::unlock::TOGGLE) {
                        platform.unlock_forget(&peer, None);
                        platform.linux_unlock_forget(&peer, None);
                    }
                })
                .await;
                let _ = crate::unlock::deliver_now(&shared, &peer).await;
                drop(linux_cleanup);
            });
        }
        // On a PC it's only about showing the phone in File Explorer: files
        // being saved from the app carry on.
        if toggle == crate::storage::TOGGLE && crate::storage::serves_phone_storage(&self.shared) {
            let mut st = self.shared.storage.lock().unwrap_or_else(|e| e.into_inner());
            if enabled {
                st.clear_prompted(&peer);
            } else {
                st.remove_peer(&peer);
            }
        }
        if toggle == crate::storage::PC_FOLDERS_TOGGLE && !crate::storage::serves_phone_storage(&self.shared)
        {
            let mut st = self.shared.storage.lock().unwrap_or_else(|e| e.into_inner());
            if enabled {
                st.clear_prompted(&peer);
            } else {
                st.remove_peer(&peer);
            }
        }
        if toggle == crate::storage::REMOTE_FILES_TOGGLE && !enabled {
            self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).remove_remote_peer(&peer);
            if self.shared.session(&peer).is_some_and(|s| s.path() == crate::ConnectionPath::Relay) {
                for ctrl in lock(&self.shared.transfers).values() {
                    if ctrl.local_only && ctrl.peer == peer {
                        ctrl.cancel.cancel();
                    }
                }
            }
        }
        if toggle == crate::phone_screen::TOGGLE && !enabled {
            self.shared.end_phone_screen_shown_to(&peer);
        }
        // The app stops a webcam view that's on (it knows which share is the webcam).
        if toggle == crate::mirror::PC_CAMERA_TOGGLE && !enabled {
            lock(&self.shared.pc_camera_sessions).remove(&peer);
        }
        if toggle == crate::remote::TOGGLE && !enabled {
            lock(&self.shared.pc_control_sessions).remove(&peer);
            self.shared.platform.secure_desktop_peer_gone(&peer);
        }
        // Only the switch that counts for this kind of device: `pc_mirror`
        // left on for a PC says nothing about what it may see.
        let screen_toggle = toggle == crate::mirror::screen_toggle(&self.shared, &peer);
        // This PC looks at that one's screen and shows it none of its own: the switch is
        // about the other way, and a stop (session 0) would end this view.
        let only_looks = screen_toggle
            && self.shared.pc_view(&peer).is_some()
            && !self.shared.has_outgoing_mirror_session(&peer, crate::MIRROR_SCREEN)
            // A view that began with a yes to the question isn't noted as outgoing.
            && !lock(&self.shared.pc_mirror_sessions).contains(&peer);
        if screen_toggle && !enabled {
            self.shared.end_one_time_view(&peer);
        }
        // Nor is either switch about another phone.
        if (toggle == crate::mirror::TOGGLE || screen_toggle)
            && !enabled
            && !only_looks
            && !self.shared.both_phones(&peer)
        {
            // On a PC this switch is about the phone's screen here, not about
            // what the PC sends.
            if self.shared.is_phone() {
                self.shared.end_mirror_sends(&peer);
            }
            let mut sessions_to_stop = self.shared.stop_showing_all(&peer);
            for s in self.shared.take_outgoing_mirror_sessions(&peer) {
                if !sessions_to_stop.contains(&s) {
                    sessions_to_stop.push(s);
                }
            }
            if !sessions_to_stop.contains(&crate::MIRROR_SCREEN) {
                sessions_to_stop.push(crate::MIRROR_SCREEN);
            }
            // The screen's permission doesn't reach the webcam: a phone viewing
            // it keeps viewing (`pc_camera` stops that).
            if screen_toggle && lock(&self.shared.pc_camera_views).contains(&peer) {
                sessions_to_stop.retain(|s| *s != crate::MIRROR_SCREEN);
                self.shared.record_outgoing_mirror_session(peer, crate::MIRROR_SCREEN);
            }
            let platform = self.shared.platform.clone();
            let local_sessions = sessions_to_stop.clone();
            let forbidden = self.shared.is_phone();
            drop(self.shared.runtime.spawn_blocking(move || {
                if forbidden {
                    platform.mirror_forbidden(&peer);
                }
                for s in local_sessions {
                    platform.mirror_stop_requested(&peer, s);
                }
            }));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    for s in sessions_to_stop {
                        let _ = crate::mirror::stop(&session, s, None).await;
                    }
                });
            }
        }
        // Calls or their sound turned off: a call sounding on the other device comes back.
        if (toggle == crate::call_audio::TOGGLE || toggle == crate::calls::TOGGLE) && !enabled {
            self.shared.stop_call_audio(&peer);
            self.shared.sound_not_carried(&peer);
            self.shared.stop_call_audio_test(&peer);
            let platform = self.shared.platform.clone();
            drop(self.shared.runtime.spawn_blocking(move || platform.call_audio_stop_requested(&peer)));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    let _ = crate::call_audio::stop(&session).await;
                });
            }
        }
        if toggle == crate::mic::TOGGLE && !enabled {
            self.shared.stop_mic(&peer);
            let platform = self.shared.platform.clone();
            drop(self.shared.runtime.spawn_blocking(move || platform.mic_stop_requested(&peer)));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    let _ = crate::mic::stop(&session).await;
                });
            }
        }
        if toggle == crate::webcam::TOGGLE && !enabled {
            self.shared.stop_webcam(&peer);
            let platform = self.shared.platform.clone();
            drop(self.shared.runtime.spawn_blocking(move || platform.webcam_stop_requested(&peer)));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    let _ = crate::webcam::stop(&session).await;
                });
            }
        }
        Ok(())
    }

    /// Grants or revokes one-time reverse-mirror consent (`pc_mirror`, or
    /// `pc_screen` for another PC) for `peer` for the duration of its current
    /// session without persisting a toggle change. Revoked, one-time control
    /// ([`Self::set_pc_control_session_allowed`]) ends with it.
    pub fn set_pc_mirror_session_allowed(&self, peer: DeviceId, allowed: bool) {
        if allowed {
            lock(&self.shared.mirror_runs).new_yes(&peer, crate::mirror::Seen::Screen);
            lock(&self.shared.pc_mirror_sessions).insert(peer);
        } else {
            self.shared.end_one_time_view(&peer);
        }
    }

    /// `peer`'s view of this PC's screen ended here without anyone stopping it:
    /// what was allowed for it once is over. After a lost connection a monitor
    /// may still come back ([`MirrorStart::monitor`](crate::MirrorStart)).
    pub fn pc_view_over(&self, peer: DeviceId) {
        if !self.shared.monitor_is_lost(&peer) {
            self.shared.end_one_time_view(&peer);
        }
    }

    /// Whether `peer`, allowed once to use this PC's screen as a monitor, lost its
    /// connection and could still come back to it without a question.
    pub fn monitor_is_lost(&self, peer: DeviceId) -> bool {
        self.shared.monitor_is_lost(&peer)
    }

    /// This PC's user stopped `peer`'s view of its screen. What it was allowed once
    /// is over, and with the connection gone too, its monitor doesn't come back by
    /// itself until someone there asks for it.
    pub fn pc_view_stopped(&self, peer: DeviceId) {
        self.shared.stop_view_for_good(&peer);
    }

    /// This PC's user stopped sharing: no other PC comes back by itself after that, wherever
    /// it is now: at this screen, waiting for it, or not even connected.
    pub fn pc_views_stopped(&self) {
        match self.shared.store.list_peers() {
            Ok(peers) => {
                for peer in peers.iter().filter(|p| self.shared.is_desktop(&p.id)) {
                    self.shared.stop_view_for_good(&peer.id);
                }
            }
            Err(e) => tracing::warn!(error = %e, "can't tell which PCs may not come back"),
        }
    }

    /// Whether that holds for `peer` now: until someone there asks.
    pub fn pc_view_is_stopped(&self, peer: DeviceId) -> bool {
        self.shared.monitor_was_stopped(&peer)
    }

    /// Another device sees this PC's screen now, which `peer` used as a monitor. To what
    /// it was allowed once that's as a lost connection: it may come back for a moment.
    pub fn pc_view_taken(&self, peer: DeviceId) {
        self.shared.lose_one_time_view(&peer, true);
    }

    /// This PC slept: whoever said "Allow once" may be gone. Call before
    /// [`Self::network_changed`], which finds the connections that didn't last.
    pub fn slept(&self) {
        lock(&self.shared.pc_monitors).slept();
    }

    /// Lets another PC use this PC's mouse and keyboard while it views its
    /// screen this once, without turning on `remote_input` for it.
    pub fn set_pc_control_session_allowed(&self, peer: DeviceId, allowed: bool) {
        let mut set = lock(&self.shared.pc_control_sessions);
        if allowed {
            set.insert(peer);
        } else {
            set.remove(&peer);
        }
    }

    /// The switch by which `peer` may view this PC's screen: `pc_screen` for
    /// another PC, `pc_mirror` for a phone.
    pub fn screen_toggle(&self, peer: DeviceId) -> &'static str {
        crate::mirror::screen_toggle(&self.shared, &peer)
    }

    /// Whether `peer` may use this PC's mouse and keyboard now: always
    /// (`remote_input`), or for the view it was allowed once.
    pub fn control_allowed(&self, peer: DeviceId) -> bool {
        crate::remote::allowed(&self.shared, &peer)
    }

    /// Lets `peer` view this PC's webcam until it disconnects ("Allow once").
    pub fn set_pc_camera_session_allowed(&self, peer: DeviceId, allowed: bool) {
        if allowed {
            lock(&self.shared.mirror_runs).new_yes(&peer, crate::mirror::Seen::Camera);
        }
        let mut set = lock(&self.shared.pc_camera_sessions);
        if allowed {
            set.insert(peer);
        } else {
            set.remove(&peer);
        }
    }

    /// Says whether `peer` views this PC's webcam (`camera`) or its screen,
    /// for a view this PC started itself (its Allow on the consent prompt):
    /// the phone's stop then ends that view's own one-time allow.
    pub fn set_pc_camera_view(&self, peer: DeviceId, camera: bool) {
        let mut views = lock(&self.shared.pc_camera_views);
        if camera {
            views.insert(peer);
        } else {
            views.remove(&peer);
        }
    }

    /// Brings both sides in line after the user allowed or stopped
    /// notifications for a device.
    fn notifications_toggled(&self, peer: DeviceId, enabled: bool) {
        let shared = &self.shared;
        if shared.notifications.is_active() {
            // This phone: send the PC everything, or clear it.
            if let Some(session) = shared.session(&peer) {
                let task = shared.clone();
                shared.runtime.spawn(async move { task.send_notification_snapshot(&session).await });
            }
        } else if enabled {
            // This PC: ask the phone for what it shows now.
            if let Some(session) = shared.session(&peer) {
                shared.runtime.spawn(async move {
                    let _ = session.send(Envelope::empty(types::NOTIFY_SYNC)).await;
                });
            }
        } else {
            shared.emit(NodeEvent::NotificationsReset { device: peer, items: Vec::new() });
        }
    }
}
