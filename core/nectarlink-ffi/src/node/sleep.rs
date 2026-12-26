// SPDX-License-Identifier: MPL-2.0
//! For an app its system stops whenever it isn't open (iOS).

use super::*;

#[uniffi::export]
impl NectarlinkNode {
    /// The app left the screen and is about to be stopped: lets what is on its way go
    /// out, closes every session as asleep and brings the database up to date. Returns
    /// within `deadline_ms`, the time the system gives. Nothing is dialed or accepted
    /// until `resume`, which ends this at once if it still waits, with the sessions
    /// kept. Harmless twice.
    pub async fn suspend(&self, deadline_ms: u32) {
        let node = self.node.clone();
        let deadline = Duration::from_millis(u64::from(deadline_ms));
        self.run(async move { node.suspend(deadline).await }).await;
    }

    /// The app is open again: new sockets, always, and a dial to every PC at once and
    /// then every few seconds. Returns once those have started. Needs no `suspend`
    /// before it, and is harmless twice. `Event::NetworkStuck` follows within two
    /// seconds if the new sockets don't work.
    pub async fn resume(&self) {
        let node = self.node.clone();
        self.run(async move { node.resume().await }).await;
    }

    /// iOS woke the app because the PC `id` rang its doorbell: asks that PC what waits,
    /// takes texts, links and small files, and returns within `within_ms`. What came is
    /// told as always. The node stays asleep, and the PC shows it so. With the app open, or
    /// once `resume` is called, it ends at once with `NectarlinkError.Declined`: the
    /// session does the rest.
    pub async fn visit(&self, id: String, within_ms: u32) -> Result<Visit> {
        let pc = parse_id(&id)?;
        let node = self.node.clone();
        let within = Duration::from_millis(u64::from(within_ms));
        let found = self.run(async move { node.visit(pc, within).await }).await?;
        Ok(Visit {
            received: found.received,
            files: found.files,
            bytes: found.bytes,
            names: found.names,
            ring: found.ring,
            unlock: found.unlock,
        })
    }

    /// Bonjour found a NectarLink device (`_nectarlink._udp`), or something about it
    /// changed. `id` is the entry's instance name as it is, `addresses` its addresses
    /// as text (any that can't be used are skipped), and `name` its TXT record's
    /// `user-data`: the device's name while it can be paired with. Quick, from any
    /// thread.
    pub fn lan_peer_seen(&self, id: String, addresses: Vec<String>, port: u16, name: Option<String>) {
        self.node.lan_peer_seen(&id, &addresses, port, name.as_deref());
    }

    /// What Bonjour should announce for this device now, or none: ask again with each
    /// `Event::LanAnnouncementChanged`. There's something only while this device takes a
    /// pairing (from `pairing_start_qr` until it's done, cancelled or five minutes old), so
    /// PCs can list it by name and start. Register exactly this, on every interface, and take it back when
    /// it's none or something else.
    pub fn bonjour_announcement(&self) -> Option<BonjourAnnouncement> {
        self.node.system_announcement().map(|a| BonjourAnnouncement {
            service: a.service,
            instance: a.instance,
            port: a.port,
            txt: a.txt,
        })
    }

    /// Bonjour lost the entry with the instance name `id`.
    pub fn lan_peer_lost(&self, id: String) {
        self.node.lan_peer_lost(&id);
    }

    /// Whether the PC `id`, as last heard from, takes a key for this app's share sheet.
    /// `Event::Capabilities` comes when that changes.
    pub fn takes_share_key(&self, id: String) -> Result<bool> {
        Ok(self.node.takes_share_key(parse_id(&id)?))
    }

    /// Whether the PC `id` is reached without the internet: over a cable, the same network or
    /// a private one. A relay and a direct path across the internet aren't, and
    /// `Link::Online.relayed` only tells of the first. None while it's offline or no path is
    /// chosen yet. It can change at any time, without an event: ask again while it matters.
    pub fn is_near(&self, id: String) -> Result<Option<bool>> {
        Ok(self.node.is_near(&parse_id(&id)?))
    }

    /// Where the share sheet reaches the PC `id` (`192.168.1.5:41641`), the best first: it
    /// can't look for it itself. They change with the network, so note them whenever the PC
    /// connects.
    pub fn share_addresses(&self, id: String) -> Result<Vec<String>> {
        Ok(self.node.share_addrs(parse_id(&id)?).iter().map(ToString::to_string).collect())
    }

    /// Finishes a text the share sheet began to send as `note`: the PC takes it if it hasn't
    /// yet. `Offline` while it isn't connected; `Unsupported` for one that takes no share
    /// sheet's key, which gets it with `send_clipboard`.
    pub async fn finish_shared_text(&self, id: String, note: String, text: String) -> Result<()> {
        let pc = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { node.finish_shared_text(pc, &note, &text).await }).await?;
        Ok(())
    }

    /// The same for a link.
    pub async fn finish_shared_link(
        &self,
        id: String,
        note: String,
        url: String,
        title: Option<String>,
    ) -> Result<()> {
        let pc = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { node.finish_shared_link(pc, &note, &url, title.as_deref()).await }).await?;
        Ok(())
    }

    /// Finishes files the share sheet began to send as `transfer`, from where it stopped.
    /// They go into the queue as with `send_files`, also for a PC that isn't connected.
    pub async fn finish_shared_files(
        &self,
        id: String,
        transfer: String,
        files: Vec<FileToSend>,
    ) -> Result<String> {
        let files = files_to_send(files)?;
        let pc = parse_id(&id)?;
        let node = self.node.clone();
        Ok(self.run(async move { node.finish_shared_files(pc, transfer, files).await }).await?)
    }

    /// Gives the PC `id` the `public_half` of the key its share sheet sends with there, or
    /// takes it back with none. A new one replaces the old. The PC hears it now or at the
    /// next connection, and unpairing takes it back by itself; delete the `ShareKey` first.
    pub async fn set_share_key(&self, id: String, public_half: Option<String>) -> Result<()> {
        let pc = parse_id(&id)?;
        let key = public_half.as_deref().map(parse_id).transpose()?;
        let node = self.node.clone();
        self.run(async move { node.set_share_key(pc, key).await }).await?;
        Ok(())
    }

    /// Asks the PC `id`, which has to be connected, for a doorbell key and returns it:
    /// 32 bytes for the app to keep, out of reach of other apps. The PC can be found over
    /// Bluetooth for the next three minutes. `Unsupported` when it has none, `Denied`
    /// while its Bluetooth is off.
    pub async fn doorbell_setup(&self, id: String) -> Result<Vec<u8>> {
        let (node, pc) = (self.node.clone(), parse_id(&id)?);
        Ok(self.run(async move { node.doorbell_setup(pc).await }).await?.to_vec())
    }

    /// Ends the doorbell with the PC `id`; one that isn't connected hears it when it next
    /// is. `Event::DoorbellEnded` follows.
    pub async fn end_doorbell(&self, id: String) -> Result<()> {
        let (node, pc) = (self.node.clone(), parse_id(&id)?);
        Ok(self.run(async move { node.end_doorbell(pc).await }).await?)
    }

    /// How the PC `id`'s Bluetooth bridge to this iPhone stands, as it last said.
    /// `Event::Capabilities` comes when that changes what works.
    pub fn bridge_state(&self, id: String) -> Result<BridgeState> {
        let state = self.node.bridge_state(parse_id(&id)?);
        Ok(BridgeState {
            notifications: state.ancs.as_str().to_owned(),
            media: state.ams.as_str().to_owned(),
            battery: state.battery.as_str().to_owned(),
        })
    }
}
