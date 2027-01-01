// SPDX-License-Identifier: MPL-2.0
//! Devices that are only reached over Bluetooth ([`Node::set_bluetooth_only`],
//! docs/protocol/bluetooth.md). [`crate::path_choice`] keeps every other address from being
//! tried; this keeps the setting, closes what came up another way and agrees on it with the
//! other device.

use nectarlink_protocol::messages::BluetoothOnly;

use super::*;

impl Shared {
    /// Whether `peer` and this device can do with nothing but Bluetooth: a phone and a PC
    /// whose apps both keep a link up and know of this.
    pub(in crate::node) fn may_keep_to_bluetooth(&self, peer: &crate::store::PeerRecord) -> bool {
        use nectarlink_protocol::capabilities::LINK_BLUETOOTH;
        let phone = |kind: &DeviceKind| matches!(kind, DeviceKind::Phone | DeviceKind::Tablet);
        let here = self.local.read().unwrap_or_else(|e| e.into_inner()).device.kind;
        phone(&here) != phone(&peer.info.kind)
            && !self.usb_only()
            && self.we_offer(LINK_BLUETOOTH)
            && peer.caps.contains(LINK_BLUETOOTH)
    }

    /// Reads which devices it's on for, as the node starts. One whose setting can't be read
    /// counts as on: the user may have turned it on.
    pub(in crate::node) fn load_bluetooth_only(&self) {
        for peer in self.store.list_peers().unwrap_or_default() {
            let on = self.store.toggle(&peer.id, BLUETOOTH_ONLY_TOGGLE).map_or_else(
                |e| {
                    tracing::warn!(peer = %peer.id.short(), error = %e, "can't read whether it's Bluetooth only");
                    true
                },
                |set| set.unwrap_or(false),
            );
            self.bluetooth_only.set_here(peer.id, on);
        }
    }

    /// Whether it was changed here and `peer` hasn't heard of it.
    fn has_bluetooth_only_news(&self, peer: &DeviceId) -> bool {
        self.store.toggle(peer, BLUETOOTH_ONLY_NEWS).ok().flatten().unwrap_or(false)
    }

    /// Whether `conn`, one of `peer`'s, has no way but the Bluetooth link.
    pub(crate) fn runs_on_bluetooth_of(&self, peer: &DeviceId, conn: &Connection) -> bool {
        let paths = conn.paths();
        if paths.is_empty() {
            return self.usb_peer_addr(peer).is_some_and(|addr| self.is_bt_port(addr.port()));
        }
        paths.iter().all(|path| match path.remote_addr() {
            iroh::TransportAddr::Ip(addr) => self.is_usb_addr_for(peer, addr) && self.is_bt_port(addr.port()),
            _ => false,
        })
    }

    /// Turns it on or off for `peer` on this device. `news`: the other one has yet to hear.
    pub(in crate::node) fn change_bluetooth_only(
        self: &Arc<Self>,
        peer: &DeviceId,
        on: bool,
        news: bool,
    ) -> Result<()> {
        self.store.set_toggle(peer, BLUETOOTH_ONLY_NEWS, news)?;
        self.store.set_toggle(peer, BLUETOOTH_ONLY_TOGGLE, on)?;
        self.bluetooth_only.set_here(*peer, on);
        tracing::info!(peer = %peer.short(), on, "only over Bluetooth");
        if on {
            if let Some(session) = self.session(peer).filter(|s| !self.runs_on_bluetooth_of(peer, &s.conn)) {
                session.close(CLOSE_NORMAL, BLUETOOTH_ONLY);
            }
            self.drop_cable(peer);
            self.recheck_send_helpers();
            self.recheck_visits();
        }
        // What's dialed follows the switch.
        let known = self.store.get_peer(peer)?.map(|p| p.last_addrs).unwrap_or_default();
        self.remember_addrs(peer, &known);
        lock(&self.dial_failures).remove(peer);
        self.say_bluetooth_only_changed(peer);
        self.say_can_wake(peer);
        self.refresh_capabilities(peer);
        self.relay_scope.notify_one();
        if let Some(supervisor) = lock(&self.supervisors).get(peer) {
            supervisor.restart(true, on);
        }
        // A phone that's on a cable is looked at again.
        self.poke_usb();
        Ok(())
    }

    /// Ends the cable's tunnel to `peer`, also one that's still being checked.
    fn drop_cable(&self, peer: &DeviceId) {
        let pending: Vec<u16> = lock(&self.usb_pending)
            .iter()
            .filter(|(port, tunnel)| tunnel.peer == *peer && !self.is_bt_port(**port))
            .map(|(port, _)| *port)
            .collect();
        for port in pending {
            self.cancel_pending_usb_port(port);
        }
        if self.has_cable(peer)
            && let Some((_, cancel)) = lock(&self.usb_peers).get(peer)
        {
            cancel.cancel();
        }
    }

    /// Tells the apps how it stands with `peer`.
    pub(crate) fn say_bluetooth_only_changed(&self, peer: &DeviceId) {
        let Some(stored) = self.store.peer(peer).ok().flatten() else { return };
        let on = self.bluetooth_only.here(peer);
        let there = !on && self.bluetooth_only.there(peer);
        let possible = self.may_keep_to_bluetooth(&stored);
        self.emit(NodeEvent::BluetoothOnlyChanged { device: *peer, on, there, possible });
    }

    /// The same for every paired device: whether it can be turned on changed here.
    pub(in crate::node) fn say_all_bluetooth_only_changed(&self) {
        for peer in self.store.list_peers().unwrap_or_default() {
            self.say_bluetooth_only_changed(&peer.id);
        }
    }

    /// Tells the apps whether `peer` can be woken over the network now.
    fn say_can_wake(&self, peer: &DeviceId) {
        if let Some(stored) = self.store.peer(peer).ok().flatten().filter(|p| p.wake_info.is_some()) {
            self.emit(NodeEvent::WakeInfoChanged { device: *peer, can_wake: self.can_wake(&stored) });
        }
    }

    /// `peer` has it on for this device, or not any more.
    pub(in crate::node) fn note_bluetooth_only_there(&self, peer: &DeviceId, on: bool) {
        if self.bluetooth_only.set_there(*peer, on) {
            self.say_bluetooth_only_changed(peer);
        }
    }

    /// What a session tells `peer` of it: nothing where it was never on.
    pub(in crate::node) fn bluetooth_only_for(&self, peer: &DeviceId) -> Option<BluetoothOnly> {
        let (on, changed) = (self.bluetooth_only.here(peer), self.has_bluetooth_only_news(peer));
        (on || changed).then_some(BluetoothOnly { on, changed })
    }

    /// Tells `session`'s peer how it's set here now.
    pub(in crate::node) async fn say_bluetooth_only(&self, session: &Session) {
        let peer = &session.peer;
        let mine =
            BluetoothOnly { on: self.bluetooth_only.here(peer), changed: self.has_bluetooth_only_news(peer) };
        let update = HelloUpdate { bluetooth_only: Some(mine), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            let _ = session.send(env).await;
        }
    }

    /// `session`'s peer said how it's set there. The newer change counts, and with none or
    /// two of them, on does.
    pub(crate) async fn hear_bluetooth_only(
        self: &Arc<Self>,
        session: &Arc<Session>,
        theirs: BluetoothOnly,
    ) -> Result<()> {
        let peer = session.peer;
        self.note_bluetooth_only_there(&peer, theirs.on);
        let (on, news) = (self.bluetooth_only.here(&peer), self.has_bluetooth_only_news(&peer));
        if theirs.on == on {
            if theirs.changed {
                self.say_bluetooth_only(session).await;
            }
            if news {
                self.store.set_toggle(&peer, BLUETOOTH_ONLY_NEWS, false)?;
                // Both know: the next session looks for every way from the start.
                if !on && session.on_bluetooth() {
                    session.close(CLOSE_NORMAL, BLUETOOTH_ONLY_OVER);
                    self.wake_supervisor_for_reconnect_on(&peer);
                }
            }
            return Ok(());
        }
        let takes_over = if theirs.changed == news { theirs.on } else { theirs.changed };
        // Only over the link itself, which shows that it works: this device would cut itself
        // off otherwise.
        if !takes_over || (theirs.on && !session.on_bluetooth()) {
            return Ok(());
        }
        self.change_bluetooth_only(&peer, theirs.on, false)?;
        self.say_bluetooth_only(session).await;
        Ok(())
    }

    /// The two paired again, over a network or a cable: every way is allowed from here on, or
    /// this device would turn away the one just paired.
    pub(in crate::node) fn end_bluetooth_only_for_pairing(&self, peer: &DeviceId) -> Result<()> {
        let was = self.store.toggle(peer, BLUETOOTH_ONLY_TOGGLE)?.unwrap_or(false);
        if was || self.has_bluetooth_only_news(peer) {
            self.store.set_toggle(peer, BLUETOOTH_ONLY_TOGGLE, false)?;
            self.store.set_toggle(peer, BLUETOOTH_ONLY_NEWS, false)?;
        }
        let here = self.bluetooth_only.here(peer);
        self.bluetooth_only.forget(peer);
        if was || here {
            tracing::info!(peer = %peer.short(), on = false, "only over Bluetooth");
            self.say_bluetooth_only_changed(peer);
            self.say_can_wake(peer);
        }
        Ok(())
    }

    /// A cable to a device that's only reached over Bluetooth stays unused: holds its `stream`
    /// until that's over, the other end closes it or `cancel`. Closed at once, the PC would
    /// open it again and again.
    pub(crate) async fn leave_cable_unused(
        &self,
        peer: &DeviceId,
        mut stream: tokio::net::TcpStream,
        cancel: &CancellationToken,
    ) {
        use tokio::io::AsyncReadExt;
        tracing::info!(peer = %peer.short(), "the cable isn't used: only over Bluetooth");
        let mut poked = self.usb_poke.subscribe();
        let mut unread = [0u8; 1024];
        while self.bluetooth_only.here(peer) {
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = poked.changed() => {}
                read = stream.read(&mut unread) => if !matches!(read, Ok(1..)) { return },
            }
        }
    }
}
