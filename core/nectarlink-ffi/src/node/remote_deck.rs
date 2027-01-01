// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

fn mouse_button(name: &str) -> Result<core::MouseButton> {
    Ok(match name {
        "left" => core::MouseButton::Left,
        "right" => core::MouseButton::Right,
        "middle" => core::MouseButton::Middle,
        _ => return Err(NectarlinkError::Internal { reason: format!("invalid mouse button: {name}") }),
    })
}

#[uniffi::export]
impl NectarlinkNode {
    /// Requests an unlock prompt for an already signed-in, locked Windows session, or a
    /// Linux one whose lock screen waits for the phone.
    pub async fn unlock_from_phone(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.unlock_from_phone(id).await?) }).await
    }

    /// Locks a paired PC (`sleep`: puts it to sleep instead).
    pub async fn pc_power(&self, id: String, sleep: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        let action = if sleep { core::PowerAction::Sleep } else { core::PowerAction::Lock };
        self.run(async move { Ok(node.pc_power(id, action).await?) }).await
    }

    /// Asks a paired PC to play this phone's sound (#398).
    pub async fn ask_pc_for_phone_sound(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.ask_pc_for_phone_sound(id).await?) }).await
    }

    /// Asks a paired PC to show this phone's screen. The PC then asks for it as it
    /// always does, with `mirror_requested`, which its user already said yes to.
    pub async fn ask_pc_to_show_screen(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.ask_pc_to_show_screen(id).await?) }).await
    }

    /// Shuts a paired PC down (only one that offers `pc.power.shutdown`).
    pub async fn pc_shutdown(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::Shutdown).await?) }).await
    }

    /// Restarts a paired PC (only one that offers `pc.power.restart`).
    pub async fn pc_restart(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::Restart).await?) }).await
    }

    /// Turns a paired PC's screens off and nothing else (only one that offers
    /// `pc.power.screen-off`).
    pub async fn pc_screen_off(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::ScreenOff).await?) }).await
    }

    /// Hibernates a paired PC (only one that offers `pc.power.hibernate`).
    pub async fn pc_hibernate(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::Hibernate).await?) }).await
    }

    /// Sends Wake-on-LAN magic packets for a paired PC over UDP to its stored
    /// subnet broadcasts, its last local address and `255.255.255.255` on
    /// ports 9 and 7, repeated a few times over ~2 s. With `network` (the
    /// phone's Wi-Fi or Ethernet `Network.getNetworkHandle()`), each packet
    /// also goes out on that network. `NectarlinkError::Network` when not
    /// one packet went out.
    pub async fn wake(&self, id: String, network: Option<u64>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.wake_on(id, network).await?) }).await
    }

    /// Opens a web link on a paired PC.
    pub async fn open_link(&self, id: String, url: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.open_link(id, url).await?) }).await
    }

    // ---- Remote input (touchpad, keyboard, presentation) ----

    /// Checks whether a paired PC allows remote mouse/keyboard input from this
    /// phone (`NectarlinkError::Denied` when `remote_input` is off on the PC,
    /// which also triggers a one-time confirmation prompt there).
    pub async fn remote_check(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_check(id).await?) }).await
    }

    /// Moves a paired PC's mouse cursor by `(dx, dy)` logical pixels over
    /// QUIC datagrams (or the `remote/motion` stream fallback).
    pub async fn remote_move(&self, id: String, dx: f32, dy: f32) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_move(id, dx, dy).await?) }).await
    }

    /// Scrolls on a paired PC (`dy` > 0 scrolls down, `dx` > 0 scrolls right,
    /// in wheel notches). When `fast` is true, sends over QUIC datagrams.
    pub async fn remote_scroll(&self, id: String, dx: f32, dy: f32, fast: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move {
            if fast {
                Ok(node.remote_scroll_fast(id, dx, dy).await?)
            } else {
                Ok(node.remote_input(id, core::RemoteInput::Scroll { dx, dy }).await?)
            }
        })
        .await
    }

    /// Presses, releases or clicks a mouse button (`"left"`, `"right"` or
    /// `"middle"`; `action`: `"down"`, `"up"` or `"click"`) on a paired PC.
    pub async fn remote_button(&self, id: String, button: String, action: String) -> Result<()> {
        let id = parse_id(&id)?;
        let button = mouse_button(&button)?;
        let action = match action.as_str() {
            "down" => core::ButtonAction::Down,
            "up" => core::ButtonAction::Up,
            "click" => core::ButtonAction::Click,
            _ => {
                return Err(NectarlinkError::Internal { reason: format!("invalid button action: {action}") });
            }
        };
        let node = self.node.clone();
        self.run(
            async move { Ok(node.remote_input(id, core::RemoteInput::Button { button, action }).await?) },
        )
        .await
    }

    /// Types Unicode text on a paired PC.
    pub async fn remote_text(&self, id: String, text: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Text { text }).await?) }).await
    }

    /// Presses a named key or shortcut (`key`) with optional modifiers
    /// (`"ctrl"`, `"alt"`, `"shift"`, `"win"`) on a paired PC.
    pub async fn remote_key(&self, id: String, key: String, mods: Vec<String>) -> Result<()> {
        let id = parse_id(&id)?;
        let mut parsed_mods = Vec::with_capacity(mods.len());
        for m in mods {
            let km = match m.as_str() {
                "ctrl" => core::KeyMod::Ctrl,
                "alt" => core::KeyMod::Alt,
                "shift" => core::KeyMod::Shift,
                "win" => core::KeyMod::Win,
                _ => return Err(NectarlinkError::Internal { reason: format!("invalid key modifier: {m}") }),
            };
            parsed_mods.push(km);
        }
        let node = self.node.clone();
        self.run(async move {
            Ok(node.remote_input(id, core::RemoteInput::Key { key, mods: parsed_mods }).await?)
        })
        .await
    }

    /// Tells a paired PC that offers `input.hold` everything this phone has down
    /// on it now: `keys` by name (`"w"`, `"ctrl"`, `"left"`, at most 8) and
    /// `buttons` (`"left"`, `"right"`, `"middle"`). To be called on every change
    /// and again every 100 ms while anything is down; the PC lets go of it all a
    /// second after the last one. Doesn't wait for the PC: an error can be its
    /// answer to the call before.
    pub async fn remote_hold(&self, id: String, keys: Vec<String>, buttons: Vec<String>) -> Result<()> {
        let id = parse_id(&id)?;
        let buttons = buttons.iter().map(|name| mouse_button(name)).collect::<Result<Vec<_>>>()?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_hold(id, keys, buttons).await?) }).await
    }

    /// Sends a touchpad gesture to a paired PC that offers `input.gestures`:
    /// `"search"`, `"notifications"`, `"task_view"`, `"show_desktop"`,
    /// `"switcher_next"`, `"switcher_previous"`, `"switcher_done"`,
    /// `"desktop_next"`, `"desktop_previous"`, `"zoom_in"` or `"zoom_out"`.
    pub async fn remote_gesture(&self, id: String, gesture: String) -> Result<()> {
        let id = parse_id(&id)?;
        use core::TouchGesture as G;
        let gesture = match gesture.as_str() {
            "search" => G::Search,
            "notifications" => G::Notifications,
            "task_view" => G::TaskView,
            "show_desktop" => G::ShowDesktop,
            "switcher_next" => G::SwitcherNext,
            "switcher_previous" => G::SwitcherPrevious,
            "switcher_done" => G::SwitcherDone,
            "desktop_next" => G::DesktopNext,
            "desktop_previous" => G::DesktopPrevious,
            "zoom_in" => G::ZoomIn,
            "zoom_out" => G::ZoomOut,
            _ => return Err(NectarlinkError::Internal { reason: format!("invalid gesture: {gesture}") }),
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Gesture { gesture }).await?) })
            .await
    }

    /// Steps the screen magnifier of a paired PC that offers
    /// `input.magnifier`: `"in"`, `"out"` or `"off"`. `Unsupported` when that
    /// PC can't zoom right now (a Mac with its zoom shortcuts off).
    pub async fn remote_magnify(&self, id: String, action: String) -> Result<()> {
        let id = parse_id(&id)?;
        let action = match action.as_str() {
            "in" => core::MagnifyAction::In,
            "out" => core::MagnifyAction::Out,
            "off" => core::MagnifyAction::Off,
            _ => {
                return Err(NectarlinkError::Internal {
                    reason: format!("invalid magnifier step: {action}"),
                });
            }
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Magnify { action }).await?) }).await
    }

    /// Sends a presentation slide command (`"next"`, `"previous"`, `"start"`,
    /// `"stop"` or `"black"`) to a paired PC.
    pub async fn remote_slide(&self, id: String, action: String) -> Result<()> {
        let id = parse_id(&id)?;
        let action = match action.as_str() {
            "next" => core::SlideAction::Next,
            "previous" | "prev" => core::SlideAction::Previous,
            "start" => core::SlideAction::Start,
            "stop" => core::SlideAction::Stop,
            "black" => core::SlideAction::Black,
            _ => return Err(NectarlinkError::Internal { reason: format!("invalid slide action: {action}") }),
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Slide { action }).await?) }).await
    }

    /// Moves or hides the laser pointer overlay on a paired PC (`x`, `y` in
    /// `0.0..=1.0`).
    pub async fn remote_laser(&self, id: String, on: bool, x: f32, y: f32) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_laser(id, on, x, y).await?) }).await
    }

    /// Sends the phone's game controller as it is now to a paired PC
    /// (`input.gamepad`). With `reliable`, it goes on the control stream and
    /// answers whether the PC could plug a controller in
    /// (`NectarlinkError::Unsupported` when its driver is missing); otherwise
    /// in a QUIC datagram, repeated by the caller while the controller is open.
    /// `buttons` uses the XInput bits; sticks run -32768 to 32767, `y` up.
    #[allow(clippy::too_many_arguments)]
    pub async fn remote_pad(
        &self,
        id: String,
        buttons: u16,
        lt: u8,
        rt: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
        reliable: bool,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let pad = core::PadState { buttons, lt, rt, lx, ly, rx, ry };
        let node = self.node.clone();
        self.run(async move {
            if reliable {
                Ok(node.remote_input(id, core::RemoteInput::Pad { pad }).await?)
            } else {
                Ok(node.remote_pad(id, pad).await?)
            }
        })
        .await
    }

    /// Unplugs this phone's game controller on a paired PC.
    pub async fn remote_pad_off(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::PadOff).await?) }).await
    }

    // ---- Deck (macro pad) ----

    /// The latest Deck layout reported by a connected PC, if any.
    pub fn deck_layout(&self, id: String) -> Result<Option<DeckLayout>> {
        let id = parse_id(&id)?;
        Ok(self.node.deck_layout(id).map(Into::into))
    }

    /// The latest live Deck state reported by a connected PC, if any.
    pub fn deck_state(&self, id: String) -> Result<Option<DeckState>> {
        let id = parse_id(&id)?;
        Ok(self.node.deck_state(id).map(Into::into))
    }

    /// The picture `image` on a tile of paired PC `id`'s Deck, a PNG, once
    /// this phone has fetched it (a `DeckLayout` event follows when it has).
    pub fn deck_image(&self, id: String, image: String) -> Result<Option<Vec<u8>>> {
        Ok(self.node.deck_image(parse_id(&id)?, &image))
    }

    /// Asks a paired PC to run the action bound to `tile` (`deck.press`).
    pub async fn deck_press(&self, id: String, tile: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.deck_press(id, tile).await?) }).await
    }

    /// Asks a paired PC to set its master volume (`0..=100`) and/or mute state (`pc.audio.set`).
    pub async fn set_pc_audio(&self, id: String, volume: Option<u8>, muted: Option<bool>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_audio(id, volume, muted).await?) }).await
    }

    /// The same for this phone's volume buttons (#643): the PC may press its
    /// own volume keys, so its volume pop-up shows.
    pub async fn set_pc_audio_by_keys(
        &self,
        id: String,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_audio_by_keys(id, volume, muted).await?) }).await
    }

    /// Asks a paired PC to turn its Wi-Fi and/or Bluetooth on or off
    /// (`pc.radio.set`, #636).
    pub async fn set_pc_radio(&self, id: String, wifi: Option<bool>, bluetooth: Option<bool>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_radio(id, wifi, bluetooth).await?) }).await
    }

    /// Asks a paired PC to make one of its audio outputs (by its `id` in
    /// `DeckState.output_devices`) the default (`pc.audio.set { output }`).
    pub async fn set_pc_audio_output(&self, id: String, output: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_audio_output(id, output).await?) }).await
    }

    /// Asks a paired PC for its audio outputs, each with its own volume, now
    /// and after every change (`on`), or to stop (#1731). They come as
    /// `PcOutputs` events until then, or until the connection ends.
    /// `Unsupported` from a PC that doesn't list them.
    pub async fn watch_pc_outputs(&self, id: String, on: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.watch_pc_outputs(id, on).await?) }).await
    }

    /// Asks a paired PC to change the volume (`0..=100`) and/or mute of one of
    /// its audio outputs, and of no other one (`pc.output.set`).
    pub async fn set_pc_output(
        &self,
        id: String,
        output: String,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_output(id, output, volume, muted).await?) }).await
    }

    /// Asks a paired PC for its screens, each with its brightness, now and after
    /// every change (`on`), or to stop. They come as `PcBacklights` events until
    /// then, or until the connection ends. `Unsupported` from a PC that can't.
    pub async fn watch_pc_backlights(&self, id: String, on: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.watch_pc_backlights(id, on).await?) }).await
    }

    /// Asks a paired PC to set the brightness (`0..=100`) of one of its screens,
    /// and of no other one (`pc.backlight.set`).
    pub async fn set_pc_backlight(&self, id: String, display: String, brightness: u8) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_backlight(id, display, brightness).await?) }).await
    }

    /// Asks a connected paired peer on the target LAN to broadcast a Wake-on-LAN
    /// magic packet for `mac` (`wake.relay`).
    pub fn wake_via_relay(&self, relay_peer: String, mac: String, broadcast: Option<String>) -> Result<()> {
        let peer_id = parse_id(&relay_peer)?;
        let mac_bytes = core::parse_mac(&mac)
            .ok_or_else(|| NectarlinkError::Internal { reason: "invalid MAC address".into() })?;
        let bcast = match broadcast.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => Some(s.parse::<std::net::Ipv4Addr>().map_err(|_| NectarlinkError::Internal {
                reason: "invalid broadcast IPv4 address".into(),
            })?),
            None => None,
        };
        let node = self.node.clone();
        self.block_on_rt(async move { Ok(node.wake_via_relay(&peer_id, mac_bytes, bcast).await?) })
    }

    /// The owner's answer to `pc_id`'s administrator prompt. `yes` is this phone's
    /// answer key's signature over the event's `yes_to_sign`; without it it's a No.
    /// Fails while there's no live picture.
    pub async fn answer_secure_desktop(
        &self,
        pc_id: String,
        session_id: Vec<u8>,
        yes: Option<Vec<u8>>,
    ) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let session_id: [u8; 16] = session_id
            .try_into()
            .map_err(|_| NectarlinkError::Internal { reason: "invalid session ID".into() })?;
        let node = self.node.clone();
        self.run(async move { Ok(node.answer_secure_desktop(id, session_id, yes).await?) }).await
    }

    /// Stops the consent-prompt session with `pc_id` (the user tapped Stop).
    pub async fn stop_secure_desktop(&self, pc_id: String, session_id: Vec<u8>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let session_id: [u8; 16] = session_id
            .try_into()
            .map_err(|_| NectarlinkError::Internal { reason: "invalid session ID".into() })?;
        let node = self.node.clone();
        self.run(async move { Ok(node.stop_secure_desktop(id, session_id).await?) }).await
    }

    /// The owner opened the code box for `pc_id`.
    pub async fn open_secure_desktop_code(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.open_secure_desktop_code(id).await?) }).await
    }

    /// The user typed the code `pc_id` shows on its screen. `answer_key` is the public
    /// half (an uncompressed P-256 point) of a new key that signs this phone's Yes.
    pub async fn submit_secure_desktop_code(
        &self,
        pc_id: String,
        code: String,
        answer_key: Vec<u8>,
    ) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let answer_key: [u8; 65] = answer_key
            .try_into()
            .map_err(|_| NectarlinkError::Internal { reason: "invalid answer key".into() })?;
        let node = self.node.clone();
        self.run(async move { Ok(node.submit_secure_desktop_code(id, code, answer_key).await?) }).await
    }

    /// The user cancelled the enrollment code dialog for `pc_id`.
    pub async fn cancel_secure_desktop_enroll(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.cancel_secure_desktop_enroll(id).await?) }).await
    }
}
