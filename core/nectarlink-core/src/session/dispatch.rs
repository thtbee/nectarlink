// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) async fn reader(session: &Arc<Session>, recv: RecvStream, shared: &Weak<Shared>) {
    let slots = Slots::new();
    let mut pace = Pace::new();
    let mut recv = tokio::io::BufReader::with_capacity(16 * 1024, recv);
    let mut frame = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
    loop {
        match read_frame_buf(&mut recv, &mut frame).await {
            Ok(true) => session.touch_rx(),
            Ok(false) => return,
            Err(ProtocolError::FrameTooLarge(len)) => {
                tracing::warn!(peer = %session.peer.short(), len, "peer sent an oversized frame");
                session.close(ErrorCode::FrameTooLarge.close_code(), b"frame too large");
                return;
            }
            Err(e) => {
                tracing::debug!(peer = %session.peer.short(), error = %e, "control stream read failed");
                return;
            }
        };
        let decoded = Envelope::from_cbor(&frame);
        let received_len = frame.len();
        if frame.capacity() > FRAME_SCRATCH_SHRINK_CAP {
            frame = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
        }
        let env = match decoded {
            Ok(env) => env,
            Err(e) => {
                session.traffic.received("malformed", received_len);
                tracing::warn!(peer = %session.peer.short(), error = %e, "dropping malformed message");
                pace.next().await;
                continue;
            }
        };
        session.traffic.received(&env.t, received_len);
        if env.re.is_some() {
            #[cfg(feature = "test-support")]
            if let Some(shared) = shared.upgrade() {
                shared.holds.pass(&format!("reply:{}", env.t)).await;
            }
            // An answer nobody waits for any more isn't a request, though many have the
            // same type as one.
            if let Err(late) = session.complete(env) {
                tracing::debug!(peer = %session.peer.short(), t = %late.t, "an answer came too late");
            }
            continue;
        }
        // What runs beside the stream has its slots.
        if !is_live(&env.t) && !is_background_rpc(&env.t) {
            pace.next().await;
        }
        let Some(shared) = shared.upgrade() else { return };
        if session.on_bluetooth() && !crate::bluetooth::allows(&env.t) {
            tracing::debug!(peer = %session.peer.short(), t = %env.t, "not over Bluetooth");
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Unsupported, "not over Bluetooth");
                let _ = session.send(reply.reply_to(env.id)).await;
            }
            continue;
        }
        if session.is_visit() && !shared.visit_takes(&env.t) {
            tracing::debug!(peer = %session.peer.short(), t = %env.t, "not in a visit");
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Unsupported, "not in a visit");
                let _ = session.send(reply.reply_to(env.id)).await;
            }
            continue;
        }
        // By what kind of device asks, before any switch: texts are for a PC, say.
        if !shared.takes_message(&session.peer, &env.t) {
            tracing::debug!(peer = %session.peer.short(), t = %env.t, "not for this kind of device");
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Denied, "not for this kind of device");
                let _ = session.send(reply.reply_to(env.id)).await;
            }
            continue;
        }
        // While this phone answers a PC's administrator prompt, or takes the
        // code for that, nobody drives it from elsewhere.
        if shared.secure_desktop.refuses(&env) {
            crate::input_drops::dropped(&session.peer, "screen", "secure_desktop");
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Denied, "answering an administrator prompt");
                let _ = session.send(reply.reply_to(env.id)).await;
            }
            continue;
        }
        // The opted-in platform schedules capture without waiting for permission.
        let ordered_start = env.t == types::MIRROR_START
            && shared.platform.ordered_pc_mirror_control()
            && env.body::<MirrorSession>().is_ok_and(|command| command.session == mirror::SCREEN);
        if (is_background_rpc(&env.t) && !ordered_start)
            || (asks_when_unsure(&env.t) && shared.proximity_may_ask(&session.peer))
        {
            // Waiting for a slot would hold up heartbeats behind slow
            // requests, so past the limit a request is turned away instead.
            // An opt-out must reach the phone even when unrelated background requests are full.
            let forget_all =
                env.t == types::LINUX_UNLOCK_FORGET && matches!(env.body(), Ok(LinuxUnlockForget::All));
            // Beside a slot, room in memory. The opt-out's one slot needs none.
            let permit = slots.take(&env.t, forget_all).and_then(|slot| {
                let memory = if forget_all { None } else { Some(shared.message_memory.take(&env)?) };
                Some((slot, memory))
            });
            let Some(permit) = permit else {
                tracing::warn!(peer = %session.peer.short(), t = %env.t, "too many requests at once");
                if env.id.is_some() {
                    let reply = Envelope::error(ErrorCode::Busy, "too many requests at once");
                    let _ = session.send(reply.reply_to(env.id)).await;
                }
                pace.next().await;
                continue;
            };
            if matches!(env.t.as_str(), types::LINUX_UNLOCK_ENROLL | types::LINUX_UNLOCK_SIGN) {
                // Whether the other device is on this network goes by the networks as they are now.
                shared.local_nets.settled_for_unlock().await;
            }
            let unlock = match crate::linux_unlock::prepare_background(&shared, session, &env) {
                Ok(unlock) => unlock,
                Err(reply) => {
                    let _ = session.send(reply.reply_to(env.id)).await;
                    continue;
                }
            };
            let session = session.clone();
            tokio::spawn(async move {
                dispatch(&shared, &session, env, unlock).await;
                drop(permit);
            });
        } else {
            dispatch(&shared, session, env, None).await;
        }
    }
}

pub(super) async fn dispatch(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    env: Envelope,
    unlock: Option<crate::linux_unlock::Incoming>,
) {
    let req_id = env.id;
    let msg_type = env.t.clone();
    if let Err(e) = handle(shared, session, env, unlock).await {
        tracing::warn!(peer = %session.peer.short(), t = %msg_type, error = %e, "failed to handle message");
        if let Some(reply) = bad_message_reply(req_id, &msg_type, &e) {
            let _ = session.send(reply).await;
        }
    }
}

/// Builds a `BadMessage` reply only when an identified request failed body
/// decoding before any handler sent a reply. Non-decode failures (such as a
/// failed reply write returning `Error::Offline`) never retry or duplicate a
/// response.
pub(super) fn bad_message_reply(req_id: Option<u64>, msg_type: &str, err: &Error) -> Option<Envelope> {
    let id = req_id?;
    let Error::Protocol(msg) = err else {
        return None;
    };
    let is_body_decode = msg
        .strip_prefix("malformed message: ")
        .and_then(|rest| rest.strip_prefix(msg_type))
        .is_some_and(|rest| rest.starts_with(": "));
    if !is_body_decode {
        return None;
    }
    Some(Envelope::error(ErrorCode::BadMessage, format!("malformed {msg_type}")).reply_to(Some(id)))
}

/// Requests that stay in order on the stream, but wait for the phone's owner
/// ("Allow once?", #862) while the phone can't tell if it's near its PC, and
/// then run beside it like [`is_background_rpc`].
pub(super) fn asks_when_unsure(t: &str) -> bool {
    matches!(t, types::MIC_START | types::PHOTOS_DELETE | types::PHONE_TOGGLE_SET)
}

/// Requests that can take a while (the phone's user or apps, a whole photo
/// to send) run on a task of their own so they never stall the control
/// stream (heartbeats, and other messages). Ones whose order matters
/// (clipboard, media and call commands: pause after play, unmute after
/// mute) stay in order on the stream.
pub(super) fn is_background_rpc(t: &str) -> bool {
    matches!(
        t,
        types::DIAG_ASK
            | types::ELEVATED_USB_START
            // The PC asks its adb, which may take a while.
            | types::ADB_PROVE
            | types::NOTIFY_DISMISS
            | types::NOTIFY_ACTION
            | types::PC_POWER
            | types::LINK_OPEN
            | types::PHOTOS_ALBUMS
            | types::PHOTOS_LIST
            | types::PHOTOS_THUMBS
            | types::PHOTOS_GET
            | types::CALL_LOG
            | types::CALL_DIAL
            | types::CALL_SIMS
            | types::CONTACTS_LIST
            | types::SMS_THREADS
            | types::SMS_MESSAGES
            | types::SMS_SEND
            | types::SMS_PART
            | types::SMS_SIMS
            | types::SMS_MARK_READ
            | types::SMS_MARK_UNREAD
            | types::SMS_DELETE
            | types::BACKUP_LIST
            | types::BACKUP_PART
            | types::BACKUP_CONTACTS
            | types::MIRROR_START
            | types::MIRROR_APPS
            // The phone draws a batch of icons.
            | types::MIRROR_APP_ICONS
            // A Windows PC captures a preview of each window or screen.
            | types::MIRROR_WINDOWS
            | types::MIRROR_DISPLAYS
            // The phone waits up to 8 s for the app to be gone.
            | types::MIRROR_APP_UNINSTALL
            // The phone runs a command and checks it worked.
            | types::MIRROR_APP_MANAGE
            // Read-only position query; Android's helper runs `dumpsys input`
            // and can wait up to 2 s, so running it inline stalls `pointer.move`
            // and heartbeats (#1455).
            | types::POINTER_WHERE
            | types::WEBCAM_START
            | types::CAMERA_CAPTURE_REQUEST
            | types::STORAGE_LIST
            | types::STORAGE_MKDIR
            | types::STORAGE_RENAME
            | types::STORAGE_DELETE
            | types::STORAGE_THUMB
            | types::WAKE_RELAY
            // The phone's owner answers a biometric prompt.
            | types::UNLOCK_ENROLL
            | types::UNLOCK_REQUEST
            | types::LINUX_UNLOCK_ENROLL
            | types::LINUX_UNLOCK_SIGN
            | types::LINUX_UNLOCK_FORGET
            // Waits a moment for the connection's direct path.
            | types::LINUX_UNLOCK_FROM_PHONE
            // Starting Bluetooth can take seconds.
            | types::DOORBELL_SETUP
    )
}

/// Handles one incoming message that isn't a reply.
pub(super) async fn handle(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    env: Envelope,
    unlock: Option<crate::linux_unlock::Incoming>,
) -> Result<()> {
    let peer = session.peer;
    match env.t.as_str() {
        types::PING => {
            let ping: Ping = env.body()?;
            session.send(Envelope::new(types::PONG, &ping)?.reply_to(env.id)).await?;
        }
        types::LINK_REST => {
            let rest: LinkRest = env.body()?;
            session.peer_screen(rest.screen_off);
        }
        types::EVENT_BATTERY => {
            let battery = env.body::<Battery>()?.sanitized();
            shared.bridges.note_battery(peer, &battery);
            shared.emit(NodeEvent::Battery { device: peer, battery });
        }
        types::EVENT_UPDATE => {
            let hint = env.body::<nectarlink_protocol::messages::UpdateHint>()?;
            match hint.sanitized() {
                Some(hint) => shared.emit(NodeEvent::UpdateHint {
                    device: peer,
                    channel: hint.channel,
                    version: hint.version,
                }),
                None => tracing::debug!(peer = %peer.short(), "ignored a malformed update hint"),
            }
        }
        types::EVENT_DEVICE => {
            let info = env.body::<DeviceInfo>()?.sanitized();
            shared.peer_described_itself(&peer, &info)?;
        }
        types::HELLO_UPDATE => {
            let update: HelloUpdate = env.body()?;
            if let Some(info) = update.device.map(DeviceInfo::sanitized) {
                shared.peer_described_itself(&peer, &info)?;
            }
            let caps = update.caps.map(crate::features::sanitize_capabilities);
            let power = update.power.map(PowerLevel::effective);
            let had_caps = caps.is_some();
            if caps.is_some() || power.is_some() {
                shared.store.update_capabilities(&peer, caps.as_ref(), power)?;
            }
            if let Some(power) = power {
                shared.emit(NodeEvent::PeerPowerChanged { device: peer, power });
            }
            if let Some(allows) = update.allows {
                shared.peer_allows_changed(&peer, allows);
            }
            if let Some(on) = update.usb_only {
                // Never closed for it here: only the device that wants a cable can say whether
                // this is one. Not every system tells USB tethering from another network.
                shared.note_usb_only_there(peer, on);
                shared.note_goes_along(session);
            }
            shared.refresh_capabilities(&peer);
            if had_caps {
                // A PC that was updated, or turned it on, takes the key from now on. Its own
                // task: it waits for an answer, which comes through here.
                let (shared, session) = (shared.clone(), session.clone());
                tokio::spawn(async move { shared.tell_send_helper(&session).await });
            }
            if had_caps {
                shared.send_toggles_state(session).await;
            }
        }
        types::PERM_ASK => {
            let ask: PermAsk = env.body()?;
            // Only a device that offers it handles it, and only well-formed asks.
            if shared.we_offer(PermAsk::CAP) && ask.is_valid() {
                shared.emit(NodeEvent::PermissionAsked { device: peer, what: ask.what });
            } else {
                tracing::debug!(peer = %peer.short(), "ignored a permission ask");
            }
        }
        types::DEVICE_RING => {
            let ring: Ring = env.body()?;
            let may = !ring.on
                || shared.remote.lock().unwrap_or_else(|e| e.into_inner()).allow_noticed(
                    peer,
                    crate::remote::Noticed::Ring,
                    Instant::now(),
                );
            let reply = if may {
                shared.receive_ring(session, ring).await;
                Envelope::empty(types::OK)
            } else {
                Envelope::error(ErrorCode::Busy, "rang too often")
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::DEVICE_RING_STOPPED => {
            let stopped: RingStopped = env.body()?;
            shared.clear_remote_ring(peer, Some(stopped.token));
        }
        types::PAIR_REVOKE => {
            tracing::info!(peer = %peer.short(), "peer unpaired this device");
            // Forgetting the peer closes this session before its cleanup finishes.
            // Keep the cleanup alive when closing the session drops the reader.
            let shared = shared.clone();
            tokio::spawn(async move { shared.forget_peer(&peer).await })
                .await
                .map_err(|err| Error::Internal(err.to_string()))??;
        }
        t if t.starts_with("notify.") && crate::notifications::handle(shared, session, &env).await? => {}
        t if t.starts_with("chat.") && crate::chat::handle(shared, session, &env).await? => {}
        t if t.starts_with("media.") && crate::media::handle(shared, session, &env).await? => {}
        t if (t.starts_with("pc.") || t.starts_with("link.") || t.starts_with("task."))
            && crate::actions::handle(shared, session, &env).await? => {}
        t if t.starts_with("clip.") && crate::clipboard::handle(shared, session, &env).await? => {}
        t if t.starts_with("photos.") && crate::photos::handle(shared, session, &env).await? => {}
        t if t.starts_with("call.audio.") && crate::call_audio::handle(shared, session, &env).await? => {}
        t if t.starts_with("call.") && crate::calls::handle(shared, session, &env).await? => {}
        t if t.starts_with("contacts.") && crate::contacts::handle(shared, session, &env).await? => {}
        t if t.starts_with("sms.") && crate::sms::handle(shared, session, &env).await? => {}
        t if t.starts_with("backup.") && crate::backup::handle(shared, session, &env).await? => {}
        t if (t.starts_with("mirror.") || t.starts_with("pointer."))
            && crate::mirror::handle(shared, session, &env).await? => {}
        t if t.starts_with("webcam.") && crate::webcam::handle(shared, session, &env).await? => {}
        t if t.starts_with("mic.") && crate::mic::handle(shared, session, &env).await? => {}
        t if t.starts_with("diag.") && crate::diag_ask::handle(shared, session, &env).await? => {}
        t if t.starts_with("elevated.usb") && crate::elevated_usb::handle(shared, session, &env).await? => {}
        types::ADB_PROVE if crate::adb_proof::handle(shared, session, &env).await? => {}
        t if t.starts_with("camera.capture.")
            && crate::continuity_camera::handle(shared, session, &env).await? => {}
        t if t.starts_with("remote.") && crate::remote::handle(shared, session, &env).await? => {}
        t if t.starts_with("doorbell.") && crate::doorbell::handle(shared, session, &env).await? => {}
        types::BRIDGE_STATE => shared.bridge_told(&peer, env.body()?),
        t if t.starts_with("sd.") && crate::secure_desktop::handle(shared, session, &env).await? => {}
        t if t.starts_with("phone.toggle") && crate::toggles::handle(shared, session, &env).await? => {}
        t if t.starts_with("wifi.") && crate::wifi_share::handle(shared, session, &env).await? => {}
        t if t.starts_with("wallpaper.") && crate::wallpaper::handle(shared, session, &env).await? => {}
        t if (t.starts_with("proximity.") || t == nectarlink_protocol::messages::proximity::BEACON_STATE)
            && crate::proximity::handle(shared, session, &env).await? => {}
        t if (t.starts_with("deck.")
            || t.starts_with("pc.output")
            || t.starts_with("pc.backlight")
            || t == types::PC_AUDIO_SET
            || t == types::PC_RADIO_SET)
            && crate::deck::handle(shared, session, &env).await? => {}
        t if t.starts_with("storage.") && crate::storage::handle(shared, session, &env).await? => {}
        t if t.starts_with("unlock.linux.v1.")
            && crate::linux_unlock::handle(shared, session, &env, unlock).await? => {}
        t if t.starts_with("unlock.") && crate::unlock::handle(shared, session, &env).await? => {}
        t if (t == types::FILES_RESUME || t == types::FILES_CANCEL || t == types::FILES_PAUSED)
            && crate::transfer::handle_control(shared, peer, &env).await? => {}
        t if t.starts_with("send.helper.") && crate::send_helper::handle(shared, session, &env).await? => {}
        types::DOORBELL_VISIT => crate::node::answer_visit(shared, session, &env).await?,
        types::DOORBELL_ENOUGH => crate::node::end_visit_soon(shared, session, &env),
        types::WAKE_RELAY => {
            let req = env.body::<WakeRelay>().ok();
            let shared_clone = shared.clone();
            let result = tokio::task::spawn_blocking(move || {
                // Only for a PC paired with this device, by an address it gave as its own.
                let info = req.as_ref().and_then(|r| known_wake_info(&shared_clone, &r.mac));
                let (Some(req), Some(info)) = (req, info) else { return Err(ErrorCode::Denied) };
                // Only to a subnet that PC gave as its own; anything else goes
                // to this network's broadcast, never to an address a peer picks.
                let bcast = req
                    .broadcast
                    .as_deref()
                    .map(str::trim)
                    .filter(|b| info.broadcasts.iter().any(|own| own.trim() == *b))
                    .and_then(|b| b.parse().ok());
                wake::send_magic_packet(req.mac, bcast).map_err(|_| ErrorCode::Internal)
            })
            .await
            .unwrap_or(Err(ErrorCode::Internal));
            if matches!(&result, Err(ErrorCode::Denied)) {
                tracing::debug!(peer = %peer.short(), "refusing to wake an address no paired PC gave");
            } else if result.is_err() {
                tracing::debug!("couldn't send Wake-on-LAN packet");
            }
            if env.id.is_some() {
                let reply = match result {
                    Ok(()) => Envelope::empty(types::OK),
                    Err(ErrorCode::Denied) => {
                        Envelope::error(ErrorCode::Denied, "not a paired PC's wake address")
                    }
                    Err(code) => Envelope::error(code, "couldn't send Wake-on-LAN packet"),
                };
                session.send(reply.reply_to(env.id)).await?;
            }
        }
        types::AUDIO_PCM => {
            // A rate or layout out of range would play at the wrong speed: dropped.
            if shared.toggle_on(&peer, crate::media::TOGGLE)
                && let Ok(frame) = env.body::<AudioPcmFrame>()
                && pcm_frame_ok(frame.sample_rate, frame.channels, frame.pcm.len())
            {
                shared.emit(NodeEvent::PcAudioFrame {
                    device: peer,
                    sample_rate: frame.sample_rate,
                    channels: frame.channels,
                    pcm: frame.pcm,
                });
            }
        }
        other => {
            if env.id.is_some() {
                let reply = Envelope::error(ErrorCode::Unsupported, format!("unknown message type {other}"));
                session.send(reply.reply_to(env.id)).await?;
            }
            // Unknown one-way messages are ignored (forward compatibility).
        }
    }
    Ok(())
}

/// Background requests one peer may have running at a time.
pub(super) const MAX_BACKGROUND_RPCS: usize = 32;

/// Of those, how many may be the phone's folders (`storage.*`): Explorer or
/// an indexer walking them, or a burst of changes read again, mustn't take
/// every slot and turn away an app window, its app list or the call log (#1283).
pub(super) const MAX_STORAGE_RPCS: usize = 8;

/// Requests about the phone's folders, which share [`MAX_STORAGE_RPCS`].
pub(super) fn is_storage_rpc(t: &str) -> bool {
    matches!(
        t,
        types::STORAGE_LIST
            | types::STORAGE_MKDIR
            | types::STORAGE_RENAME
            | types::STORAGE_DELETE
            | types::STORAGE_THUMB
    )
}

/// The slots one peer's background requests run in.
pub(super) struct Slots {
    background: Arc<tokio::sync::Semaphore>,
    storage: Arc<tokio::sync::Semaphore>,
    /// For the Linux unlock opt-out alone, so it gets through a full house.
    unlock_cleanup: Arc<tokio::sync::Semaphore>,
}

/// What a background request holds while it runs.
pub(super) struct SlotPermit {
    _background: tokio::sync::OwnedSemaphorePermit,
    _storage: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl Slots {
    pub(super) fn new() -> Self {
        Slots {
            background: Arc::new(tokio::sync::Semaphore::new(MAX_BACKGROUND_RPCS)),
            storage: Arc::new(tokio::sync::Semaphore::new(MAX_STORAGE_RPCS)),
            unlock_cleanup: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }

    /// A slot for a request of type `t` (`forget_all`: the unlock opt-out),
    /// or None when its share is full.
    pub(super) fn take(&self, t: &str, forget_all: bool) -> Option<SlotPermit> {
        if forget_all {
            let permit = self.unlock_cleanup.clone().try_acquire_owned().ok()?;
            return Some(SlotPermit { _background: permit, _storage: None });
        }
        let storage =
            if is_storage_rpc(t) { Some(self.storage.clone().try_acquire_owned().ok()?) } else { None };
        let background = self.background.clone().try_acquire_owned().ok()?;
        Some(SlotPermit { _background: background, _storage: storage })
    }
}
