// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

#[uniffi::export]
impl NectarlinkNode {
    // ---- Media ----

    /// This phone's media players changed (most relevant first).
    pub async fn media_changed(&self, players: Vec<MediaPlayer>) {
        let node = self.node.clone();
        self.run(async move { node.media_changed(players.into_iter().map(Into::into).collect()).await })
            .await;
    }

    /// Runs a command on a paired device's media player; `position`
    /// (milliseconds) for seeking.
    pub async fn media_command(
        &self,
        id: String,
        player: String,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.media_command(id, player, action.into(), position).await?) }).await
    }

    // ---- Notifications ----

    /// A notification appeared or changed on this phone.
    pub async fn notification_posted(&self, notification: Notification) {
        let node = self.node.clone();
        self.run(async move { node.notification_posted(notification.into()).await }).await;
    }

    pub async fn notification_removed(&self, key: String) {
        let node = self.node.clone();
        self.run(async move { node.notification_removed(key).await }).await;
    }

    /// Everything this phone shows now (listener connected), or nothing
    /// (access revoked).
    pub async fn notifications_reset(&self, items: Vec<Notification>) {
        let node = self.node.clone();
        self.run(async move { node.notifications_reset(items.into_iter().map(Into::into).collect()).await })
            .await;
    }

    /// This phone's messages changed (in `thread`, or anywhere when null):
    /// PCs that show them catch up.
    pub async fn sms_changed(&self, thread: Option<String>) {
        let node = self.node.clone();
        self.run(async move { node.sms_changed(thread).await }).await;
    }

    /// This phone's call history changed: PCs that show it catch up.
    pub async fn call_log_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.call_log_changed().await }).await;
    }

    /// This phone's contacts changed: PCs that show them catch up.
    pub async fn contacts_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.contacts_changed().await }).await;
    }

    /// A call on this phone rang, was answered or ended: tells the PCs that
    /// show calls (and are allowed them), now and when they connect during it.
    pub async fn call_changed(&self, call: Call) -> Result<()> {
        let node = self.node.clone();
        let call = core::CallState {
            id: call.id,
            state: match call.state {
                CallPhase::Ringing => "ringing",
                CallPhase::Active => "active",
                CallPhase::Ended => "ended",
            }
            .into(),
            incoming: call.incoming,
            number: call.number,
            name: call.name,
            photo: call.photo,
            missed: call.missed,
            since: call.since,
            controls: call.controls.map(|c| core::CallControls {
                muted: c.muted,
                speaker: c.speaker,
                held: c.held,
                can_hold: c.can_hold,
            }),
            app: call.app,
            quiet: call.quiet,
            silenced: call.silenced,
        };
        self.run(async move { Ok(node.call_changed(call).await?) }).await
    }

    /// This phone's quick settings state (on startup and whenever any toggle
    /// changes): tells the PCs that show toggles (and are allowed them).
    pub async fn toggles_changed(&self, toggles: PhoneToggles) -> Result<()> {
        let node = self.node.clone();
        let toggles: core::PhoneToggles = toggles.into();
        self.run(async move { Ok(node.toggles_changed(toggles).await?) }).await
    }

    /// This phone's home-screen wallpaper changed, or whether it can be read
    /// (All files access came or went): the PCs that show it get it again,
    /// read through `Platform::phone_wallpaper`.
    pub async fn wallpaper_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.wallpaper_changed().await }).await;
    }
}
