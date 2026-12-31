// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Remote input (docs/protocol/remote.md) ----

    /// Checks whether a paired PC currently accepts remote input from this
    /// phone. If `remote_input` is off on the PC, returns [`Error::Denied`]
    /// and triggers the PC's one-time prompt the first time.
    pub async fn remote_check(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::check(&self.shared, &session).await
    }

    /// Tells the core what became of [`NodeEvent::RemoteInputRequested`] when
    /// the user didn't answer it: with `seen`, it was on screen until its time
    /// was over, and comes again once `peer` starts anew; without, it never
    /// came up, and comes again with `peer`'s next try.
    pub fn remote_input_unanswered(&self, peer: &DeviceId, seen: bool) {
        lock(&self.shared.remote).prompt_unanswered(peer, seen);
    }

    /// Sends a remote input event to a paired PC.
    pub async fn remote_input(&self, peer: DeviceId, input: crate::RemoteInput) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::pointer::before_other_input(&session).await?;
        crate::remote::input(&self.shared, &session, input, None).await
    }

    /// Sends a key or text pressed at `typed` on this device's own keyboard to a paired
    /// PC, which doesn't type it any more when it comes more than
    /// [`TYPED_TOO_LATE`](crate::TYPED_TOO_LATE) late (`docs/protocol/remote.md` §2.3).
    pub async fn remote_typed(
        &self,
        peer: DeviceId,
        input: crate::RemoteInput,
        typed: std::time::Instant,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::pointer::before_other_input(&session).await?;
        crate::remote::input(&self.shared, &session, input, Some(typed)).await
    }

    /// Phone side: the owner's answer to the administrator prompt. `yes` is the
    /// answer key's signature over the bytes the prompt's event gave; without it
    /// it's a No. `Denied` when there's no live picture.
    pub async fn answer_secure_desktop(
        &self,
        pc: DeviceId,
        session_id: [u8; 16],
        yes: Option<Vec<u8>>,
    ) -> Result<()> {
        crate::secure_desktop::answer(&self.shared, pc, session_id, yes).await
    }

    /// Phone side: stops the active secure-desktop session with `pc`.
    pub async fn stop_secure_desktop(&self, pc: DeviceId, session_id: [u8; 16]) -> Result<()> {
        crate::secure_desktop::stop(&self.shared, pc, session_id).await
    }

    /// Phone side: the owner opened the code box for `pc`. `NotFound` when it isn't asking.
    pub async fn open_secure_desktop_code(&self, pc: DeviceId) -> Result<()> {
        crate::secure_desktop::open_code(&self.shared, pc).await
    }

    /// Phone side: the user typed the code `pc` shows. `answer_key` is the public
    /// half of a new keystore key that signs this phone's Yes. `Denied` when the
    /// code isn't six digits, `NotFound` when `pc` isn't asking.
    pub async fn submit_secure_desktop_code(
        &self,
        pc: DeviceId,
        code: String,
        answer_key: [u8; 65],
    ) -> Result<()> {
        crate::secure_desktop::submit_code(&self.shared, pc, &code, &answer_key).await
    }

    /// Phone side: the user cancelled the enrollment code dialog for `pc`.
    pub async fn cancel_secure_desktop_enroll(&self, pc: DeviceId) -> Result<()> {
        crate::secure_desktop::cancel_enroll(&self.shared, pc).await
    }

    /// PC side: relays one `sd.*` message from the SYSTEM helper or the
    /// elevated setup step to `peer`, unread. Only PC-to-phone types pass.
    pub async fn relay_secure_desktop(&self, peer: DeviceId, env: Envelope) -> Result<()> {
        crate::secure_desktop::relay_to_phone(&self.shared, peer, env).await
    }

    /// Sends relative pointer motion `(dx, dy)` in a QUIC datagram (never on
    /// the control stream).
    pub async fn remote_move(&self, peer: DeviceId, dx: f32, dy: f32) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::move_pointer(&self.shared, &session, dx, dy).await
    }

    /// Sends smooth scroll `(dx, dy)` in a QUIC datagram.
    pub async fn remote_scroll_fast(&self, peer: DeviceId, dx: f32, dy: f32) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::scroll_fast(&self.shared, &session, dx, dy).await
    }

    /// Sends the phone's game controller as it is now to a paired PC in a
    /// QUIC datagram (`docs/protocol/remote.md` §3.1).
    pub async fn remote_pad(&self, peer: DeviceId, pad: crate::PadState) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::pad(&self.shared, &session, pad).await
    }

    /// Tells a paired phone that offers [`crate::INPUT_RUMBLE`] how its controller on this PC
    /// vibrates now. Never waits. To be called on every change and again a few times a second
    /// while either motor runs: the phone stops a second after the last one.
    pub fn remote_rumble(&self, peer: DeviceId, rumble: crate::PadRumble) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::rumble(&self.shared, &session, rumble)
    }

    /// Tells a paired PC every key ([`crate::held_keys`]) and mouse button this
    /// phone has down on it now (`docs/protocol/remote.md` §3.5). To be called on
    /// every change and again every 100 ms while anything is down. Returns once
    /// it's queued; an error can be the PC's answer to the one before.
    pub async fn remote_hold(
        &self,
        peer: DeviceId,
        keys: Vec<String>,
        buttons: Vec<crate::MouseButton>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::hold(&self.shared, &session, keys, buttons)
    }

    /// Sends a laser pointer update to a paired PC (`x`, `y` in `0.0..=1.0`).
    pub async fn remote_laser(&self, peer: DeviceId, on: bool, x: f32, y: f32) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::laser(&self.shared, &session, on, x, y).await
    }

    // ---- Media (docs/protocol/media.md) ----

    /// This device's media players changed (most relevant first); sent to
    /// every connected device the user allows. Include each player's
    /// artwork every time: the core sends it once per device and session.
    pub async fn media_changed(&self, players: Vec<MediaPlayer>) {
        self.shared.media_changed(players).await;
    }

    /// Play on phone: offers `peer` (a phone) what this PC's `player` plays,
    /// streamed (`docs/protocol/media.md` §4). The phone shows the offer;
    /// taking it starts mirroring with `watch`, which this PC then allows
    /// for that phone and player.
    pub async fn offer_watch(&self, peer: DeviceId, player: String, title: Option<String>) -> Result<()> {
        crate::media::offer_watch(&self.shared, peer, player, title, None).await
    }

    /// Play on phone for a video file: offers `peer` the `file` this PC's
    /// `player` plays, at `position_ms`, for the phone to play itself. The
    /// phone reads it with [`Node::watch_file_read`] while the offer is open,
    /// and only that file.
    pub async fn offer_watch_file(
        &self,
        peer: DeviceId,
        player: String,
        title: Option<String>,
        file: std::path::PathBuf,
        position_ms: u64,
    ) -> Result<()> {
        crate::media::offer_watch(&self.shared, peer, player, title, Some((file, position_ms))).await
    }

    /// On the phone: reads up to `length` bytes (at most 4 MiB) from
    /// `offset` of the file the PC `peer` offered. Returns the file's size
    /// and the bytes (fewer at its end).
    pub async fn watch_file_read(&self, peer: DeviceId, offset: u64, length: u64) -> Result<(u64, Vec<u8>)> {
        let session = self.connected(&peer)?;
        crate::media::read_file(&session, offset, length).await
    }

    /// Runs a command on a paired device's media player.
    pub async fn media_command(
        &self,
        peer: DeviceId,
        player: String,
        action: crate::MediaAction,
        position: Option<u64>,
    ) -> Result<()> {
        if !self.shared.toggle_on(&peer, crate::media::TOGGLE) {
            return Err(Error::Denied);
        }
        if let Some(result) = self.shared.bridged_media(peer, &player, action).await {
            return result;
        }
        let command = MediaCommand { player, action: action.as_str().into(), position };
        let env = Envelope::new(types::MEDIA_COMMAND, &command)?;
        self.request(peer, env).await?.expect(types::OK)?;
        Ok(())
    }

    // ---- Notifications (docs/protocol/notifications.md) ----

    /// On a PC: phones send no notifications at all while `held`, and catch it
    /// up with what they show when it ends.
    pub async fn hold_notifications(&self, held: bool) {
        self.shared.hold_notifications(held).await;
    }

    /// On a PC: the apps (package names) hidden here (#701). Phones that offer
    /// `notify.hide` keep those apps' notifications to themselves; the list
    /// goes to each phone now and whenever one connects.
    pub async fn set_hidden_notification_apps(&self, apps: Vec<String>) {
        let apps = nectarlink_protocol::messages::NotifyHide { apps }.sanitized();
        self.shared.set_hidden_apps(apps).await;
    }

    /// A notification appeared or changed on this phone; sent to every
    /// connected PC the user allows. Include the app icon (PNG) each time:
    /// the core sends it once per PC and session.
    pub async fn notification_posted(&self, notification: Notification) {
        self.shared.notification_posted(notification).await;
    }

    /// A notification went away on this phone.
    pub async fn notification_removed(&self, key: String) {
        self.shared.notification_removed(key).await;
    }

    /// Everything this phone shows now (when the notification listener
    /// connects, or an empty list when access was revoked).
    pub async fn notifications_reset(&self, items: Vec<Notification>) {
        self.shared.notifications_reset(items).await;
    }

    /// Dismisses a phone's notification there. Many at once take turns, so
    /// the phone takes every one of them (#1209).
    pub async fn dismiss_notification(&self, peer: DeviceId, key: String) -> Result<()> {
        if let Some(result) = self.shared.bridged_notification(peer, &key, None).await {
            return result;
        }
        let _turn = self.shared.notifications.dismiss_turn(peer).await;
        let env = Envelope::new(types::NOTIFY_DISMISS, &NotifyKey { key })?;
        self.request(peer, env).await?.expect(types::OK)?;
        Ok(())
    }

    /// Runs an action of a phone's notification; `reply` is the text for a
    /// reply action. A phone that can tell refuses with [`Error::NotFound`] when the
    /// notification shows another chat, or another button there, than it did here.
    /// [`Error::Timeout`] for a reply that may have gone out without an answer.
    pub async fn run_notification_action(
        &self,
        peer: DeviceId,
        key: String,
        action: String,
        reply: Option<String>,
    ) -> Result<()> {
        let asked = self.shared.notifications.shown_as(peer, &key, &action, reply.is_some());
        self.act_on_notification(peer, key, action, reply, asked).await
    }

    /// [`run_notification_action`](Self::run_notification_action) from a pop-up that shows the
    /// notification as it was before (`shown`): the phone refuses when it shows another chat now.
    pub async fn run_notification_action_as_shown(
        &self,
        peer: DeviceId,
        key: String,
        action: String,
        reply: Option<String>,
        shown: &crate::NotificationShown,
    ) -> Result<()> {
        let asked = shown.asked(&action, reply.is_some());
        self.act_on_notification(peer, key, action, reply, asked).await
    }

    /// Asks for `action`, with the chat and the button's title it was meant for (`asked`), for
    /// a phone that can tell.
    async fn act_on_notification(
        &self,
        peer: DeviceId,
        key: String,
        action: String,
        reply: Option<String>,
        asked: (Option<nectarlink_protocol::messages::NotifyActionChat>, Option<String>),
    ) -> Result<()> {
        if let Some(result) = self.shared.bridged_notification(peer, &key, Some(&action)).await {
            return result;
        }
        let (chat, label) = if self.shared.tells_chats_apart(&peer) { asked } else { (None, None) };
        let env = Envelope::new(
            types::NOTIFY_ACTION,
            &NotifyAction { key: key.clone(), action, reply: reply.clone(), chat, label },
        )?;
        let (answer, went_out) = self.request_tracked(peer, env).await;
        // A reply that may have gone out isn't one that didn't.
        answer
            .map_err(|e| if reply.is_some() { crate::sms::unanswered(e, went_out) } else { e })?
            .expect(types::OK)?;
        if let Some(text) = reply.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            if let Ok(Some(thread_id)) = self.shared.store.append_chat_reply_by_key(&peer, &key, text, now_ms)
            {
                self.shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread_id) });
            }
        }
        Ok(())
    }

    // ---- Phone toggles (docs/protocol/toggles.md) ----

    /// The latest quick settings reported by a connected phone, if any.
    pub fn phone_toggles(&self, peer: DeviceId) -> Option<crate::PhoneToggles> {
        self.shared.toggles.peer(&peer)
    }

    /// This phone's quick settings state (on startup and whenever any toggle
    /// changes); sent to every connected PC the user allows (and to PCs that
    /// connect later).
    pub async fn toggles_changed(&self, toggles: crate::PhoneToggles) -> Result<()> {
        self.shared.toggles_changed(toggles).await
    }

    /// Asks a paired phone to change one quick setting (`id`: `dnd`, `ringer`,
    /// `flashlight`, `volume`, `brightness`, `wifi`, `bluetooth` and the others in `toggle_ids`).
    pub async fn set_phone_toggle(
        &self,
        peer: DeviceId,
        id: String,
        value: crate::PhoneToggleValue,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::toggles::set(&self.shared, &session, id, value).await
    }

    // ---- A phone's wallpaper on a PC's Home (docs/protocol/wallpaper.md) ----

    /// PC: asks a connected phone that offers `wallpaper.send` for its
    /// home-screen wallpaper now and after every change (`on`), or to stop.
    /// What comes is [`NodeEvent::Wallpaper`]. Asked again on every
    /// connection: the phone forgets when the session ends. `Denied` while
    /// this PC's `photos` toggle for the phone is off.
    pub async fn watch_wallpaper(&self, phone: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::wallpaper::watch(&self.shared, &session, on).await
    }

    /// Phone: the home-screen wallpaper changed, or what may be read of it
    /// (All files access came or went). It's read again and sent to the
    /// PCs that watch it.
    pub async fn wallpaper_changed(&self) {
        crate::wallpaper::changed(&self.shared).await
    }

    // ---- Deck (docs/protocol/deck.md) ----

    /// The latest Deck layout reported by a connected PC, if any.
    pub fn deck_layout(&self, peer: DeviceId) -> Option<crate::DeckLayout> {
        self.shared.deck.peer_layout(&peer)
    }

    /// The latest live Deck state reported by a connected PC, if any.
    pub fn deck_state(&self, peer: DeviceId) -> Option<crate::DeckState> {
        self.shared.deck.peer_state(&peer)
    }

    /// Updates this PC's Deck layout and sends it to every connected phone
    /// when this device offers `deck.actions`.
    pub async fn set_deck_layout(&self, layout: crate::DeckLayout) -> Result<()> {
        self.shared.set_deck_layout(layout).await
    }

    /// Gives phones this PC's Deck tile pictures (#490): PNGs of at most
    /// [`crate::deck_image::MAX_BYTES`] and [`crate::deck_image::MAX_SIDE`]
    /// pixels a side, named in the layout by [`crate::deck::image_id`].
    pub fn set_deck_images(&self, images: Vec<Vec<u8>>) {
        self.shared.deck.set_local_images(images);
    }

    /// The picture `id` on a connected PC's Deck tile, once this phone has it.
    pub fn deck_image(&self, peer: DeviceId, id: &str) -> Option<Vec<u8>> {
        self.shared.deck.peer_image(&peer, id).map(|png| png.to_vec())
    }

    /// Updates this PC's live Deck state and sends it to every connected phone
    /// when it changed and this device offers `deck.actions`.
    pub async fn set_deck_state(&self, state: crate::DeckState) -> Result<()> {
        self.shared.set_deck_state(state).await
    }

    /// Asks a paired PC to run the action bound to `tile` (`deck.press`).
    pub async fn deck_press(&self, peer: DeviceId, tile: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::press(&self.shared, &session, tile).await
    }

    /// Asks a paired PC to change its master speaker volume (`0..=100`) and/or
    /// mute state (`pc.audio.set`).
    pub async fn set_pc_audio(&self, peer: DeviceId, volume: Option<u8>, muted: Option<bool>) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_audio(&self.shared, &session, volume, muted, false).await
    }

    /// The same for this phone's volume buttons (#643): the PC may press its
    /// own volume keys, so its volume pop-up shows.
    pub async fn set_pc_audio_by_keys(
        &self,
        peer: DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_audio(&self.shared, &session, volume, muted, true).await
    }

    /// Asks a paired PC to make one of its `output_devices` (by `id`) its
    /// default audio output (`pc.audio.set { output }`).
    pub async fn set_pc_audio_output(&self, peer: DeviceId, output: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_audio_output(&self.shared, &session, output).await
    }

    /// Phone: asks a paired PC that offers `pc.audio.outputs` for its audio
    /// outputs, each with its own volume, now and after every change (`on`),
    /// or to stop (#1731). What comes is [`NodeEvent::PcOutputs`]. The PC
    /// forgets it when the session ends.
    pub async fn watch_pc_outputs(&self, peer: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::outputs::watch(&self.shared, &session, on).await
    }

    /// Asks a paired PC to change the volume (`0..=100`) and/or mute of one of
    /// its audio outputs (by its `id` in [`NodeEvent::PcOutputs`]), and of no
    /// other one (`pc.output.set`, #1731).
    pub async fn set_pc_output(
        &self,
        peer: DeviceId,
        output: String,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::outputs::set(&self.shared, &session, output, volume, muted).await
    }

    /// PC: its audio outputs changed, or the volume or mute of one. The phones
    /// that look at them get the new list; with none, nothing happens.
    pub fn pc_outputs_changed(&self) {
        crate::deck::outputs::changed(&self.shared);
    }

    /// Phone: asks a paired PC that offers `pc.brightness` for its screens, each
    /// with its brightness, now and after every change (`on`), or to stop. What
    /// comes is [`NodeEvent::PcBacklights`]. The PC forgets it when the session ends.
    pub async fn watch_pc_backlights(&self, peer: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::backlights::watch(&self.shared, &session, on).await
    }

    /// Asks a paired PC to set the brightness (`0..=100`) of one of its screens
    /// (by its `id` in [`NodeEvent::PcBacklights`]), and of no other one
    /// (`pc.backlight.set`).
    pub async fn set_pc_backlight(&self, peer: DeviceId, display: String, brightness: u8) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::backlights::set(&self.shared, &session, display, brightness).await
    }

    /// PC: its screens changed, or the brightness of one. The phones that look at
    /// them get the new list; with none, nothing happens.
    pub fn pc_backlights_changed(&self) {
        crate::deck::backlights::changed(&self.shared);
    }

    /// Asks a paired PC to turn its Wi-Fi and/or Bluetooth on or off
    /// (`pc.radio.set`, #636).
    pub async fn set_pc_radio(
        &self,
        peer: DeviceId,
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_radio(&self.shared, &session, wifi, bluetooth).await
    }
}
