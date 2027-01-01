// SPDX-License-Identifier: MPL-2.0

use super::*;

/// How long unpairing waits at most for a connected device to hear of it.
const REVOKE_WAIT: Duration = Duration::from_secs(2);

impl Node {
    // ---- Pairing ----

    /// Enters pairing mode and returns the link to show as a QR code.
    pub async fn pairing_start_qr(&self) -> Result<PairingUri> {
        pairing::start_host(&self.shared).await
    }

    /// Pairs with the device whose pairing link was scanned.
    pub async fn pairing_join(&self, uri: &str) -> Result<()> {
        let uri = PairingUri::parse(uri)?;
        if uri.id == self.shared.id {
            return Err(Error::Protocol("cannot pair a device with itself".into()));
        }
        pairing::join_qr(&self.shared, &uri).await
    }

    /// Pairs with the device a pairing link names by comparing codes, as
    /// nearby pairing does: for a link that came from outside the app, where
    /// having the link doesn't show the user is at that device. It must still
    /// be showing its pairing screen.
    pub async fn pairing_join_compared(&self, uri: &str) -> Result<()> {
        let uri = PairingUri::parse(uri)?;
        if uri.id == self.shared.id {
            return Err(Error::Protocol("cannot pair a device with itself".into()));
        }
        self.shared.remember_addrs(&uri.id, &uri.addrs);
        pairing::start_nearby(&self.shared, uri.id).await
    }

    /// Starts nearby pairing with a discovered device. The other device must
    /// be in pairing mode (showing its pairing screen). The 6-digit code
    /// arrives as [`PairingEvent::SasCode`] on both devices.
    pub async fn pairing_start_nearby(&self, peer: DeviceId) -> Result<()> {
        pairing::start_nearby(&self.shared, peer).await
    }

    /// What the last try that ended as [`PairingFailure::Unreachable`] points
    /// at, for what to tell the user; `None` before one did.
    pub fn pairing_unreached(&self) -> Option<crate::PairingUnreached> {
        self.shared.pairing.unreached()
    }

    /// Answers the 6-digit code comparison shown via
    /// [`PairingEvent::SasCode`]: for that device and code only. An answer to
    /// a comparison that's over is [`Error::NotPairing`].
    pub fn pairing_answer(&self, peer: &DeviceId, code: &str, codes_match: bool) -> Result<()> {
        self.shared.pairing.answer(peer, code, codes_match)
    }

    /// Turns down the comparison of `code` with `peer` without looking at the
    /// codes: `peer` learns it was cancelled, not that they differ.
    pub fn pairing_ignore(&self, peer: &DeviceId, code: &str) {
        self.shared.pairing.ignore(peer, code);
    }

    /// Tests only (`test-support`): sends `peer` a request as it is, without
    /// what this node checks before it asks, and gives its refusal.
    #[cfg(feature = "test-support")]
    pub async fn request_for_test(&self, peer: DeviceId, env: Envelope) -> Result<()> {
        let session = self.shared.session(&peer).ok_or(Error::Offline)?;
        session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    /// Tests only (`test-support`): answers whichever comparison is open.
    #[cfg(feature = "test-support")]
    pub fn pairing_confirm(&self, codes_match: bool) -> Result<()> {
        self.shared.pairing.decide(codes_match)
    }

    /// Leaves pairing mode and abandons any code comparison.
    pub fn pairing_cancel(&self) {
        pairing::cancel(&self.shared);
    }

    /// Whether this device is currently showing a pairing code.
    pub fn is_pairing(&self) -> bool {
        self.shared.pairing.is_hosting()
    }

    /// Adds addresses where a device can be reached. Used for "connect by IP"
    /// when local discovery is blocked (some routers and VPNs filter mDNS).
    pub fn add_known_addrs(&self, peer: DeviceId, addrs: &[SocketAddr]) {
        self.shared.remember_addrs(&peer, addrs);
        self.shared.wake_supervisor(&peer);
    }

    /// Tests only (`test-support`): stops this node the next time it passes
    /// `place`, until the returned hold is released or dropped. The places:
    /// `request.send` (a request has its session and is about to go out on it),
    /// `reply:<type>` (a reply of that type arrived and is about to reach the
    /// request waiting for it), `write:<type>` (the control stream's writer
    /// is about to take a request of that type to write it), `dial.start` (a dial is
    /// about to begin), `dial.connected`
    /// (a dial's connection is up and its hello not yet sent), `dial.greeted`
    /// (a dial has the peer's hello and its session isn't registered yet), `dial.deferred`
    /// (the reconnect loop is about to wait `DEFER_DIAL` before a dial),
    /// `supervisor.session_ended` (the reconnect loop saw its session end and
    /// has done nothing about it yet), `files.saved` (a received transfer is saved
    /// and its sender not told yet), `files.saved_before` (one that was saved earlier is
    /// offered again, and about to be confirmed), `photos.read` (photos a PC asked for are about to
    /// be read, the PC answered already), `usb.verified` (a connection proved
    /// who a USB tunnel's peer is, and the tunnel doesn't count as up yet),
    /// `register.usb_read` (a new session's connection was read as over the
    /// cable or not, and is about to be settled against the session there is),
    /// `register.store` (a new session was settled against the one there is, and what the
    /// device said is about to be stored),
    /// `fetch.read` (a part of a file from another device is here, [`Node::storage_fetch`]
    /// and [`Node::storage_save`]), `fetch.longer` (all of it is, the file there got longer
    /// meanwhile, and its first part is about to be compared), and `shutdown.sessions_closed`
    /// ([`Node::shutdown`] closed the sessions and is about to stop accepting
    /// connections).
    #[cfg(feature = "test-support")]
    pub fn hold_at(&self, place: &str) -> crate::test_support::Hold {
        self.shared.holds.hold(place)
    }

    /// Tests only (`test-support`): opens every link a device sends at once. Otherwise
    /// it's 30, then one a second, which a load test is far above.
    #[cfg(feature = "test-support")]
    pub fn lift_link_limit(&self) {
        self.shared.remote.lock().unwrap_or_else(|e| e.into_inner()).any_number_of_links = true;
    }

    /// Tests only (`test-support`): how this node's last session with `peer`
    /// ended (epoch, who closed it, the code and reason), current or replaced.
    #[cfg(feature = "test-support")]
    pub fn last_session_end(&self, peer: &DeviceId) -> Option<crate::test_support::SessionEnd> {
        self.shared.session_ends.last(peer)
    }

    /// Tests only (`test-support`): unpins connections that were kept on their
    /// initial path. The direct path often opened while pinned, and was closed
    /// for it; iroh tries again only a minute later, or as soon as there's an
    /// address it didn't have. So this gives it one, where nothing listens: this
    /// endpoint's own, 127.0.0.1 with its port, has been known from the start.
    #[cfg(feature = "test-support")]
    pub async fn unpin_first_path(&self) {
        if let Some(pinned) = &self.shared.pin_first_path {
            pinned.store(false, std::sync::atomic::Ordering::Relaxed);
            self.shared.endpoint.add_external_addr(SocketAddr::from(([127, 0, 0, 1], 9))).await;
        }
    }

    /// Tells the core the network may have changed (Wi-Fi switched, resumed
    /// from sleep, the screen came on). Paths are re-checked and offline devices
    /// are dialed right away instead of after their backoff. Harmless when
    /// nothing changed: a connected device then has as long to answer as ever.
    pub async fn network_changed(&self) {
        self.shared.forget_own_networks();
        // Can take seconds on Windows; everything else goes on meanwhile (#1803).
        let networks = self.shared.local_nets.settled().await.ips.clone();
        let seen = lock(&self.shared.networks_seen).replace(networks.clone());
        // An interface that only came up (the PC's own hotspot, a VPN) leaves
        // every working path as it was. Pinging each session with a 2 s
        // deadline then only risked closing healthy links, such as the phone
        // whose Wi-Fi the PC is on when the PC's own hotspot comes up (#1418).
        let change = network_change(seen.as_deref(), &networks);
        if change == NetworkChange::Added {
            tracing::info!(
                "the network change only added addresses; sessions kept without a reachability check"
            );
        }
        // A new network (a PC back from hibernate) may need mDNS again.
        lock(&self.shared.mdns_retried).clear();
        let left_one = seen.as_deref().is_some_and(|seen| seen.iter().any(|net| !networks.contains(net)));
        if left_one {
            // What was announced on a network this device left says nothing about the next.
            lock(&self.shared.lan_seen).clear();
            lock(&self.shared.lan_heard).clear();
        }
        self.shared.endpoint.network_change().await;
        // An interface that went away can end mDNS for all of them without a word.
        if left_one {
            let _switch = lock(&self.shared.mdns_switch);
            let running = lock(&self.shared.lan_discovery).as_ref().map(|(_, cadence)| *cadence);
            if let Some(cadence) = running
                && let Err(e) = install_mdns_locked(&self.shared, cadence, false)
            {
                tracing::debug!(error = %e, "can't start mDNS again after a network change");
            }
        }
        // A network that just came up may be what mDNS was waiting for (#466).
        if self.shared.lan_wanted.load(std::sync::atomic::Ordering::Relaxed)
            && !self.shared.usb_only()
            && lock(&self.shared.lan_discovery).is_none()
        {
            match start_lan_discovery(&self.shared) {
                Ok(()) => tracing::info!("LAN discovery started after a network change"),
                Err(e) => tracing::debug!(error = %e, "LAN discovery still isn't available"),
            }
        }
        self.shared.localsend.network_changed();
        for session in self.shared.live_sessions() {
            let shared = self.shared.clone();
            tokio::spawn(async move {
                crate::session::probe_after_network_change(&shared, &session, change).await;
                shared.look_for_hotspot(&session, true);
            });
        }
        self.shared.nudge_reconnect();
    }

    /// Wakes the PC-side ADB watcher so newly plugged-in or newly started USB
    /// debugging sessions are probed immediately.
    pub fn poke_usb(&self) {
        self.shared.poke_usb();
    }

    /// Finds `phone` in this PC's adb and has its own app prove that it's that phone, for
    /// what the user runs on it through adb. `proved` is what this gave before: enough
    /// while adb still has that same connection. Without it the phone is asked again.
    /// `may_connect`: adb may also connect to the phone's Wireless debugging, where adb
    /// found it at an address known to be the phone's. Nothing is turned on, paired or
    /// asked on the phone.
    #[cfg(feature = "adb")]
    pub async fn adb_phone(
        &self,
        phone: DeviceId,
        proved: Option<&crate::ProvedAdb>,
        may_connect: bool,
    ) -> crate::AdbPhone {
        let look = crate::AdbLook { proved: proved.cloned(), may_connect, ..Default::default() };
        self.adb_phone_by(phone, look).await
    }

    /// [`Self::adb_phone`], by `look`: also at an address the user typed, or over the kind of
    /// connection they picked. Wherever it's found, the phone proves itself the same way.
    #[cfg(feature = "adb")]
    pub async fn adb_phone_by(&self, phone: DeviceId, look: crate::AdbLook) -> crate::AdbPhone {
        crate::usb::find_phone(&self.shared, phone, &look).await
    }

    /// The other way adb reaches the phone that `proved` is: by Wi-Fi beside a cable, or by a
    /// cable beside Wi-Fi.
    #[cfg(feature = "adb")]
    pub async fn adb_other_way(
        &self,
        phone: DeviceId,
        proved: &crate::ProvedAdb,
    ) -> Option<crate::ProvedAdb> {
        crate::usb::other_way(&self.shared, phone, proved).await
    }

    /// Pairs this PC's adb with `phone`'s Wireless debugging, by the code it shows: at `addr`,
    /// or where adb finds it. Only when the user asks: this PC may use its debugging then.
    #[cfg(feature = "adb")]
    pub async fn adb_pair(
        &self,
        phone: DeviceId,
        code: &str,
        addr: Option<std::net::SocketAddr>,
    ) -> crate::AdbPairing {
        crate::usb::pair_phone(&self.shared, phone, code, addr).await
    }

    /// Whose forward `adb forward` on `local` (`tcp:5000`) would replace or remove, when it
    /// isn't `phone`'s own: NectarLink's tunnel, or another device's.
    #[cfg(feature = "adb")]
    pub async fn adb_forward_owner(
        &self,
        phone: &crate::ProvedAdb,
        local: &str,
    ) -> Result<Option<crate::ForwardOwner>> {
        crate::usb::forward_owner(&self.shared, phone, local).await
    }

    /// The app was opened with nothing connected: dials every device that's away now, whatever
    /// the wait. Unlike [`Self::refresh`], it asks no device on the cable to pair.
    pub async fn dial_now(&self) {
        self.network_changed().await;
        self.shared.reconnect_now();
    }

    /// What a "refresh" button does: reconnects to devices that aren't
    /// connected, and brings connected ones back in sync both ways (their
    /// notifications and media here, this device's there).
    pub async fn refresh(&self) {
        self.shared.poke_usb();
        self.shared.retry_usb_auto_pair();
        // The user asks, so one that removed this device gets one more try too.
        for refused in lock(&self.shared.removed_by_peer).values_mut() {
            *refused = (*refused).min(REMOVED_AFTER - 1);
        }
        self.dial_now().await;
        self.shared.refresh_all_capabilities();
        self.shared.localsend.refresh(&self.shared);
        let local_device = self.shared.local.read().unwrap_or_else(|e| e.into_inner()).device.clone();
        let hello_env = Envelope::new(
            types::HELLO_UPDATE,
            &HelloUpdate { device: Some(local_device), ..Default::default() },
        )
        .ok();
        for session in self.shared.live_sessions() {
            if let Some(ref env) = hello_env {
                let _ = session.send(env.clone()).await;
            }
            let _ = session.send(Envelope::empty(types::NOTIFY_SYNC)).await;
            let _ = session.send(Envelope::empty(types::MEDIA_SYNC)).await;
            self.shared.send_notification_snapshot(&session).await;
            self.shared.send_media_state(&session).await;
            self.shared.send_toggles_state(&session).await;
            crate::actions::send_wake_info(&self.shared, &session).await;
            crate::actions::send_active_tasks(&self.shared, &session).await;
            self.shared.send_deck(&session).await;
        }
    }

    /// On an iPhone: `pc` is to take what this app's share sheet sends with the key whose
    /// public half is `key`, or with none any more ([`crate::send_helper`]). Told now if
    /// `pc` is connected, and again at every connection.
    pub async fn set_share_key(&self, pc: DeviceId, key: Option<DeviceId>) -> Result<()> {
        if !self.shared.store.is_paired(&pc)? {
            return Err(Error::NotPaired);
        }
        self.shared.store.set_own_send_helper(&pc, key.as_ref())?;
        if let Some(session) = self.shared.session(&pc) {
            self.shared.tell_send_helper(&session).await;
        }
        Ok(())
    }

    /// Puts `text` on the clipboard of `pc`, which is connected and takes a share sheet's
    /// key. By `id`, as the share sheet sends it: what it got from there already it doesn't
    /// take again. `Offline` and `Unsupported` leave it to the usual ways.
    pub async fn finish_shared_text(&self, pc: DeviceId, id: &str, text: &str) -> Result<()> {
        self.shared.finish_text(&pc, id, text).await
    }

    /// Opens `url` on `pc`, in the same way.
    pub async fn finish_shared_link(
        &self,
        pc: DeviceId,
        id: &str,
        url: &str,
        title: Option<&str>,
    ) -> Result<()> {
        self.shared.finish_link(&pc, id, url, title).await
    }

    /// Sends `files` as the transfer `id` that this app's share sheet began, from where it
    /// stopped. Otherwise as [`Node::send_files`].
    pub async fn finish_shared_files(
        &self,
        pc: DeviceId,
        id: String,
        files: Vec<crate::OutgoingFile>,
    ) -> Result<String> {
        crate::transfer::send_as(&self.shared, pc, id, files).await
    }

    /// Where this app's share sheet reaches `pc`: it can't look for it itself.
    pub fn share_addrs(&self, pc: DeviceId) -> Vec<std::net::SocketAddr> {
        self.shared.addrs_for_share_sheet(&pc)
    }

    /// Whether `pc`, as last heard from, takes a key for this app's share sheet.
    pub fn takes_share_key(&self, pc: DeviceId) -> bool {
        self.shared.offers(&pc, crate::send_helper::CAP).unwrap_or(false)
    }

    /// Asks the LAN who's there often while a list of nearby devices is on
    /// screen (pairing), and rarely otherwise, which keeps phones asleep.
    /// No-op without LAN discovery.
    pub fn set_discovery_fast(&self, fast: bool) {
        self.shared.discovery_fast.store(fast, std::sync::atomic::Ordering::Relaxed);
        self.shared.relay_scope.notify_one();
        if let Err(e) = apply_mdns_cadence(&self.shared, fast) {
            tracing::warn!(error = %e, fast, "can't change how often mDNS asks");
        }
        self.shared.announce_name_on_lan();
    }

    /// Tells the core whether the device screen is interactive (on).
    ///
    /// When `false` (Android screen off), LAN discovery stays alive so incoming
    /// peer queries are still answered immediately and lookups remain intact,
    /// while periodic mDNS announcements/queries slow from [`MDNS_SLOW`] to
    /// [`MDNS_SCREEN_OFF`], and offline devices are dialed less often
    /// ([`BACKOFF_MAX_SCREEN_OFF`]). A connection nothing runs over goes quiet
    /// ([`crate::session::REST_KEEP_ALIVE`]). Turning the screen back on restores
    /// [`MDNS_SLOW`] and dials them right away.
    pub fn set_screen_interactive(&self, interactive: bool) {
        let was = self.shared.screen_interactive.swap(interactive, std::sync::atomic::Ordering::Relaxed);
        if let Err(e) = apply_mdns_cadence(&self.shared, false) {
            tracing::warn!(error = %e, interactive, "can't change mDNS screen-off cadence");
        }
        if was != interactive {
            self.shared.localsend.on_screen_interactive_changed(interactive);
            for session in self.shared.live_sessions() {
                session.look_at_rest();
            }
            if interactive {
                // Dials were spaced further apart with the screen off: look again now.
                self.shared.nudge_reconnect();
            }
        }
    }

    /// Says that something on this device waits for one of `devices`, or for `any` device,
    /// to disconnect, such as a rule that locks the PC. This side of its link then never
    /// rests while its screen is off, so one that's gone is noticed within about 18 s, not
    /// 70 s. The phone sleeps less for it. Replaces what was said before, and counts at once.
    pub fn set_waits_for_disconnect(&self, any: bool, devices: impl IntoIterator<Item = DeviceId>) {
        let waits = DisconnectWaits { any, devices: devices.into_iter().collect() };
        {
            let mut known = lock(&self.shared.disconnect_waits);
            if *known == waits {
                return;
            }
            *known = waits;
        }
        for session in self.shared.live_sessions() {
            session.look_at_rest();
        }
    }

    /// Whether the device screen is currently reported as interactive.
    pub fn screen_interactive(&self) -> bool {
        self.shared.screen_interactive.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Devices discovered on the local network that aren't paired yet.
    pub fn discovered_devices(&self) -> Vec<DiscoveredDevice> {
        lock(&self.shared.discovered).values().cloned().collect()
    }

    // ---- Paired devices ----

    pub fn paired_devices(&self) -> Result<Vec<PairedDevice>> {
        Ok(self.shared.store.list_peers()?.into_iter().map(|p| self.shared.paired_device(p)).collect())
    }

    /// Devices paired again after a reinstall gave them a new identity, as the
    /// old one and the one each has now. What an app keeps by device ID has to
    /// move along. It's known before [`NodeEvent::DeviceRemoved`] goes out for
    /// the old one, and stays known, so an app that missed that can catch up.
    pub fn replaced_devices(&self) -> Result<Vec<(DeviceId, DeviceId)>> {
        self.shared.store.replaced_devices()
    }

    /// Unpairs a device, telling it if it's connected.
    pub async fn unpair(&self, peer: DeviceId) -> Result<()> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        // The peer closes the connection once it has forgotten this device: until then the
        // revoke may still be on its way. One that took another's place meanwhile is told too.
        let heard = async {
            let mut told: Option<Arc<Session>> = None;
            while let Some(session) = self.shared.session(&peer) {
                if told.as_ref().is_some_and(|told| Arc::ptr_eq(told, &session)) {
                    break;
                }
                let _ = session.send(Envelope::empty(types::PAIR_REVOKE)).await;
                session.conn.closed().await;
                told = Some(session);
            }
        };
        let _ = tokio::time::timeout(REVOKE_WAIT, heard).await;
        self.shared.forget_peer(&peer).await
    }

    /// Asks a paired device for its part of a problem report
    /// (docs/protocol/diag.md). With `log`, its user is asked to share the
    /// recent activity log too, which comes later as a `NodeEvent::DiagLog`.
    pub async fn diag_ask(
        &self,
        peer: DeviceId,
        log: bool,
        just_now: bool,
    ) -> Result<crate::diag_ask::PeerPart> {
        let session = self.connected(&peer)?;
        crate::diag_ask::ask(&self.shared, &session, log, just_now).await
    }

    /// This device's user answered `peer`'s request for the log.
    pub async fn diag_log_answer(&self, peer: DeviceId, share: bool) -> Result<()> {
        crate::diag_ask::answer_log(&self.shared, peer, share).await
    }

    /// Whether `peer` is still waiting for this device's user to answer its
    /// request for the log.
    pub fn diag_log_waiting(&self, peer: &DeviceId) -> bool {
        crate::diag_ask::is_waiting(&self.shared, peer)
    }

    /// Asks a device to start or stop ringing.
    pub async fn ring(&self, peer: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        let _command = session.ring_command.lock().await;
        let token =
            if on { Some(self.shared.start_remote_ring(peer)) } else { self.shared.remote_ring_token(peer) };
        let reply = self.request(peer, Envelope::new(types::DEVICE_RING, &Ring { on, token })?).await;
        let result = reply.and_then(|reply| Ok(reply.expect(types::OK)?));
        if !on || result.is_err() {
            self.shared.clear_remote_ring(peer, token);
        }
        result
    }

    /// Stops the local alarm and informs the device that started it.
    pub async fn stop_ringing(&self) {
        self.shared.stop_local_ring_if(|_| true).await;
    }
}
