// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// PCs that asked for the screen or an app (whether they want the sound,
/// and the session), for `screen`.
/// PCs that asked for the microphone.
pub(crate) static MIC_ASKS: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<DeviceId>> =
    std::sync::OnceLock::new();

/// A Play on phone offer from a PC: (PC, player, title, a file to play itself).
type WatchOffer = (DeviceId, String, Option<String>, Option<nectarlink_core::WatchFile>);
/// Play on phone offers from PCs.
pub(crate) static WATCH_OFFERS: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<WatchOffer>> =
    std::sync::OnceLock::new();

pub(crate) static SCREEN_ASKS: std::sync::OnceLock<
    tokio::sync::mpsc::UnboundedSender<(DeviceId, bool, u32)>,
> = std::sync::OnceLock::new();
/// Whether `screen` offers apps in windows.
pub(crate) static SCREEN_APPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Active `screen` sessions: (session, pending resize (width, height), stream).
type ScreenSession = (
    u32,
    std::sync::Arc<std::sync::Mutex<Option<(u32, u32)>>>,
    std::sync::Arc<nectarlink_core::MirrorStream>,
);
pub(crate) static SCREEN_SESSIONS: std::sync::Mutex<Vec<ScreenSession>> = std::sync::Mutex::new(Vec::new());
pub(crate) static WEBCAM_ASKS: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<(DeviceId, String)>> =
    std::sync::OnceLock::new();
pub(crate) static WEBCAM_SESSIONS: std::sync::Mutex<
    Vec<(DeviceId, std::sync::Arc<nectarlink_core::MirrorStream>)>,
> = std::sync::Mutex::new(Vec::new());

/// Rings by printing to the terminal (the CLI has no speaker access).
#[derive(Debug)]
pub(crate) struct TerminalPlatform;

impl Platform for TerminalPlatform {
    fn mic_requested(&self, peer: &DeviceId) -> std::result::Result<(), String> {
        let asks = MIC_ASKS.get().ok_or("not lending the microphone (run `mic`)")?;
        say!("{} asks for the microphone.", peer.short());
        asks.send(*peer).map_err(|e| e.to_string())
    }
    fn mic_stop_requested(&self, peer: &DeviceId) {
        say!("{} stopped listening.", peer.short());
    }
    fn watch_offered(
        &self,
        from: &DeviceId,
        player: &str,
        title: Option<&str>,
        file: Option<&nectarlink_core::WatchFile>,
    ) -> std::result::Result<(), String> {
        let offers = WATCH_OFFERS.get().ok_or("not watching (run `watch`)")?;
        match file {
            Some(f) => say!(
                "{} offers {} ({} bytes, at {} ms) from {player}: {}",
                from.short(),
                f.name,
                f.size,
                f.position,
                title.unwrap_or("(untitled)")
            ),
            None => say!("{} offers to stream {player}: {}", from.short(), title.unwrap_or("(untitled)")),
        }
        offers
            .send((*from, player.to_owned(), title.map(str::to_owned), file.cloned()))
            .map_err(|e| e.to_string())
    }
    fn mirror_sink(
        &self,
        _peer: &DeviceId,
        _session: u32,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MirrorSink>> {
        RECORDING.get().map(|r| r.clone() as std::sync::Arc<dyn nectarlink_core::MirrorSink>)
    }
    fn mirror_requested(
        &self,
        peer: &DeviceId,
        options: &nectarlink_core::MirrorStart,
    ) -> std::result::Result<(), String> {
        let asks = SCREEN_ASKS.get().ok_or("not sharing a screen (run `screen`)")?;
        match &options.app {
            Some(app) if SAMPLE_APPS.iter().any(|(pkg, _)| pkg == app) => {
                say!("A PC opened {app} in a window (session {}).", options.session);
            }
            Some(_) => return Err("no such app".into()),
            None => {
                if options.audio {
                    say!("It wants the sound too.");
                }
                say!("A PC asked for the screen ({}px, {} fps); sharing it.", options.max_size, options.fps);
            }
        }
        asks.send((*peer, options.audio, options.session)).map_err(|e| e.to_string())
    }
    fn mirror_stop_requested(&self, _peer: &DeviceId, session: u32) {
        say!("The PC stopped watching (session {session}).");
        let mut sessions = SCREEN_SESSIONS.lock().unwrap();
        sessions.retain(|(s, _, stream)| {
            if *s == session {
                stream.close();
                false
            } else {
                true
            }
        });
    }
    fn mirror_resize_requested(
        &self,
        _peer: &DeviceId,
        session: u32,
        width: u32,
        height: u32,
        _zoom: u32,
        _dpi: Option<u32>,
    ) {
        let (w, h) = ((width & !1).max(64), (height & !1).max(64));
        say!("The PC resized session {session} to {w}x{h}.");
        for (s, pending, _) in SCREEN_SESSIONS.lock().unwrap().iter() {
            if *s == session {
                *pending.lock().unwrap() = Some((w, h));
            }
        }
    }
    fn mirror_input(&self, _peer: &DeviceId, session: u32, input: nectarlink_core::MirrorInput) {
        say!("Input on session {session}: {input:?}");
        if session != 0 && matches!(&input, nectarlink_core::MirrorInput::Key { key } if key == "home") {
            let mut sessions = SCREEN_SESSIONS.lock().unwrap();
            sessions.retain(|(s, _, stream)| {
                if *s == session {
                    stream.close();
                    false
                } else {
                    true
                }
            });
        }
    }
    fn phone_apps(&self, _with_off: bool) -> std::result::Result<Vec<nectarlink_core::PhoneApp>, String> {
        if !SCREEN_APPS.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("not offering apps (run `screen --apps`)".into());
        }
        Ok(SAMPLE_APPS
            .iter()
            .enumerate()
            .map(|(i, (pkg, label))| nectarlink_core::PhoneApp {
                pkg: (*pkg).into(),
                label: (*label).into(),
                icon: Some(sample_icon(i)),
                icon_rev: None,
                user_id: None,
                profile_kind: None,
                off: false,
                system: false,
                removed: false,
                no_launcher: false,
            })
            .collect())
    }
    fn mirror_keyframe_requested(&self, _peer: &DeviceId, _session: u32) {
        say!("The PC asked for a keyframe.");
    }
    fn webcam_requested(
        &self,
        peer: &DeviceId,
        options: &nectarlink_core::WebcamStart,
    ) -> std::result::Result<(), String> {
        let asks = WEBCAM_ASKS.get().ok_or("not sharing a webcam (run `webcam`)")?;
        say!(
            "A PC asked for the {} camera ({}x{} @ {} fps); sharing it.",
            options.camera,
            options.width,
            options.height,
            options.fps
        );
        asks.send((*peer, options.camera.clone())).map_err(|e| e.to_string())
    }
    fn webcam_stop_requested(&self, peer: &DeviceId) {
        say!("The PC stopped the webcam.");
        let mut sessions = WEBCAM_SESSIONS.lock().unwrap();
        sessions.retain(|(p, stream)| {
            if p == peer {
                stream.close();
                false
            } else {
                true
            }
        });
    }
    fn webcam_keyframe_requested(&self, _peer: &DeviceId) {
        say!("The PC asked for a webcam keyframe.");
    }
    fn sms_threads(&self, limit: u32) -> std::result::Result<Vec<nectarlink_core::SmsThread>, String> {
        let texts = TEXTS.lock().unwrap();
        let mut threads: Vec<nectarlink_core::SmsThread> = Vec::new();
        for (thread, number, name, incoming, body, date) in texts.iter() {
            match threads.iter_mut().find(|t| t.id == thread.to_string()) {
                Some(t) => {
                    t.unread += u32::from(*incoming);
                    if *date > t.date {
                        t.date = *date;
                        t.snippet = body.clone();
                    }
                }
                None => threads.push(nectarlink_core::SmsThread {
                    id: thread.to_string(),
                    addresses: vec![number.clone()],
                    names: vec![name.clone()],
                    snippet: body.clone(),
                    date: *date,
                    unread: u32::from(*incoming),
                    fresh: None,
                    photo: None,
                }),
            }
        }
        threads.sort_by_key(|t| std::cmp::Reverse(nectarlink_core::SmsPlace::order(t.date, &t.id)));
        threads.truncate(limit as usize);
        Ok(threads)
    }
    fn sms_threads_before(
        &self,
        before: &nectarlink_core::SmsPlace,
        limit: u32,
    ) -> std::result::Result<Vec<nectarlink_core::SmsThread>, String> {
        let mut threads = self.sms_threads(u32::MAX)?;
        threads.retain(|t| before.is_followed_by(t.date, &t.id));
        threads.truncate(limit as usize);
        Ok(threads)
    }
    fn sms_threads_with(
        &self,
        people: &[String],
    ) -> std::result::Result<Vec<nectarlink_core::SmsThread>, String> {
        let mut threads = self.sms_threads(u32::MAX)?;
        threads.retain(|t| t.addresses == people);
        Ok(threads)
    }
    fn sms_search(
        &self,
        text: &str,
        before: Option<&nectarlink_core::SmsPlace>,
        limit: u32,
    ) -> std::result::Result<nectarlink_core::SmsResults, String> {
        let text = text.to_lowercase();
        let mut threads = self.sms_threads(u32::MAX)?;
        let mut found = Vec::new();
        for t in &threads {
            for m in self.sms_messages(&t.id, None, u32::MAX)? {
                if m.body.to_lowercase().contains(&text)
                    && before.is_none_or(|b| b.is_followed_by(m.date, &m.id))
                {
                    found.push(nectarlink_core::SmsFound {
                        thread: m.thread,
                        message: m.id,
                        date: m.date,
                        outgoing: m.outgoing,
                        text: m.body,
                    });
                }
            }
        }
        found.sort_by_key(|f| std::cmp::Reverse(nectarlink_core::SmsPlace::order(f.date, &f.message)));
        found.truncate(limit as usize);
        threads.retain(|t| found.iter().any(|f| f.thread == t.id));
        Ok(nectarlink_core::SmsResults { found, threads })
    }
    fn sms_messages(
        &self,
        thread: &str,
        before: Option<i64>,
        limit: u32,
    ) -> std::result::Result<Vec<nectarlink_core::SmsMessage>, String> {
        let texts = TEXTS.lock().unwrap();
        let mut messages: Vec<nectarlink_core::SmsMessage> = texts
            .iter()
            .enumerate()
            .filter(|(_, (t, .., date))| t.to_string() == thread && before.is_none_or(|b| *date < b))
            .map(|(i, (t, number, _, incoming, body, date))| nectarlink_core::SmsMessage {
                id: format!("sms:{i}"),
                thread: t.to_string(),
                address: number.clone(),
                body: body.clone(),
                date: *date,
                outgoing: !incoming,
                status: (!incoming).then(|| "sent".into()),
                parts: Vec::new(),
                sim: None,
            })
            .collect();
        messages.sort_by_key(|m| std::cmp::Reverse(m.date));
        messages.truncate(limit as usize);
        Ok(messages)
    }
    fn sms_send(&self, to: &[String], body: &str) -> std::result::Result<(), String> {
        say!("A PC sent a text to {}: {body}", to.join(", "));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let name = contact_name_for(&to[0]).unwrap_or_default();
        let mut texts = TEXTS.lock().unwrap();
        let thread = texts.iter().find(|(_, n, ..)| *n == to[0]).map(|(t, ..)| *t);
        let thread = thread.unwrap_or_else(|| texts.iter().map(|(t, ..)| *t).max().unwrap_or(0) + 1);
        texts.push((thread, to[0].clone(), name, false, body.to_owned(), now));
        if let Some(node) = TEXTS_NODE.get().cloned() {
            tokio::runtime::Handle::current().spawn(async move { node.sms_changed(None).await });
        }
        Ok(())
    }
    fn send_sms_with_attachments(
        &self,
        to: &[String],
        body: &str,
        attachments: &[SmsAttachment],
    ) -> std::result::Result<(), String> {
        if attachments.is_empty() {
            return self.sms_send(to, body);
        }
        say!("A PC sent a message to {} ({} attachment(s)): {body}", to.join(", "), attachments.len());
        let summary = if body.is_empty() {
            format!("[{} image attachment(s)]", attachments.len())
        } else {
            format!("{body} [{} image attachment(s)]", attachments.len())
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let name = contact_name_for(&to[0]).unwrap_or_default();
        let mut texts = TEXTS.lock().unwrap();
        let thread = texts.iter().find(|(_, n, ..)| *n == to[0]).map(|(t, ..)| *t);
        let thread = thread.unwrap_or_else(|| texts.iter().map(|(t, ..)| *t).max().unwrap_or(0) + 1);
        texts.push((thread, to[0].clone(), name, false, summary, now));
        if let Some(node) = TEXTS_NODE.get().cloned() {
            tokio::runtime::Handle::current().spawn(async move { node.sms_changed(None).await });
        }
        Ok(())
    }
    fn call_command(
        &self,
        id: &str,
        command: nectarlink_core::CallCommand,
    ) -> std::result::Result<(), String> {
        use nectarlink_core::CallCommand as C;
        let mut current = CALL.lock().unwrap();
        let call = current.as_mut().filter(|c| c.id == id).ok_or("no such call")?;
        let controls = call.controls.get_or_insert_default();
        match command {
            C::Answer => {
                controls.can_hold = true;
                call.state = "active".into();
                call.photo = None;
                call.since = Some(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as i64),
                );
            }
            C::Decline => call.state = "ended".into(),
            C::Silence => say!("Silenced."),
            C::Mute(on) => controls.muted = on,
            C::Speaker(on) => controls.speaker = on,
            C::Hold(on) => controls.held = on,
            C::Dtmf(digit) => say!("Key {digit}."),
            C::Volume(up) => say!("Volume {}.", if up { "up" } else { "down" }),
        }
        say!("A PC asked: {command:?}.");
        // Only an answered call has controls, and only on a phone that offers them.
        if call.state != "active" || !CALL_CONTROLS.load(std::sync::atomic::Ordering::Relaxed) {
            call.controls = None;
        }
        let call = call.clone();
        if call.state == "ended" {
            *current = None;
        }
        if let Some(node) = CALL_NODE.get().cloned() {
            tokio::runtime::Handle::current().spawn(async move {
                if let Err(e) = node.call_changed(call).await {
                    say!("Couldn't tell PCs: {e}");
                }
            });
        }
        Ok(())
    }
    fn call_log(
        &self,
        before: Option<i64>,
        limit: u32,
    ) -> std::result::Result<Vec<nectarlink_core::CallLogEntry>, String> {
        let mut entries: Vec<nectarlink_core::CallLogEntry> =
            CALL_LOG.lock().unwrap().iter().filter(|e| before.is_none_or(|b| e.date < b)).cloned().collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.date));
        entries.truncate(limit as usize);
        Ok(entries)
    }
    /// Two pretend SIMs and no default, like a dual-SIM phone set to ask each
    /// time (offer `call.sims` to use them).
    fn call_sims(&self) -> std::result::Result<nectarlink_core::CallSims, String> {
        Ok(nectarlink_core::CallSims {
            sims: vec![
                nectarlink_core::CallSim { id: "sim-1".into(), label: "SIM 1 · Test Mobile".into() },
                nectarlink_core::CallSim { id: "sim-2".into(), label: "SIM 2 · Demo Net".into() },
            ],
            default: None,
        })
    }
    /// The same two SIMs for texts, the second as the default (offer
    /// `sms.sims` to use them).
    fn sms_sims(&self) -> std::result::Result<nectarlink_core::CallSims, String> {
        Ok(nectarlink_core::CallSims { default: Some("sim-2".into()), ..self.call_sims()? })
    }
    fn send_sms_on(
        &self,
        to: &[String],
        body: &str,
        attachments: &[SmsAttachment],
        sim: &str,
    ) -> std::result::Result<(), String> {
        say!("A PC asked for this text on {sim}.");
        self.send_sms_with_attachments(to, body, attachments)
    }
    fn call_dial_on(&self, number: &str, sim: &str) -> std::result::Result<(), String> {
        say!("A PC asked for this call on {sim}.");
        self.call_dial(number)
    }
    fn call_dial(&self, number: &str) -> std::result::Result<(), String> {
        say!("A PC started a call to {number}.");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let name = contact_name_for(number);
        let call = nectarlink_core::CallState {
            id: now.to_string(),
            state: "active".into(),
            incoming: false,
            number: Some(number.into()),
            name: name.clone(),
            photo: None,
            missed: false,
            since: Some(now),
            controls: CALL_CONTROLS
                .load(std::sync::atomic::Ordering::Relaxed)
                .then(|| nectarlink_core::CallControls { can_hold: true, ..Default::default() }),
            app: None,
            quiet: None,
            silenced: false,
        };
        *CALL.lock().unwrap() = Some(call.clone());
        CALL_LOG.lock().unwrap().push(nectarlink_core::CallLogEntry {
            id: format!("call:{now}"),
            number: number.into(),
            name,
            direction: "outgoing".into(),
            date: now,
            duration: 0,
            photo: None,
        });
        if let Some(node) = CALL_NODE.get().cloned() {
            tokio::runtime::Handle::current().spawn(async move {
                let _ = node.call_changed(call).await;
                node.call_log_changed().await;
            });
        }
        Ok(())
    }
    fn contacts(
        &self,
        query: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> std::result::Result<Vec<nectarlink_core::Contact>, String> {
        let q = query.map(str::trim).filter(|q| !q.is_empty()).map(str::to_lowercase);
        let q_digits: String =
            q.as_deref().map(|s| s.chars().filter(char::is_ascii_digit).collect()).unwrap_or_default();
        let mut items: Vec<nectarlink_core::Contact> = CONTACTS
            .lock()
            .unwrap()
            .iter()
            .filter(|c| match &q {
                None => true,
                Some(q) => {
                    c.name.to_lowercase().contains(q)
                        || c.numbers.iter().any(|n| {
                            n.number.to_lowercase().contains(q)
                                || (!q_digits.is_empty()
                                    && n.number
                                        .chars()
                                        .filter(char::is_ascii_digit)
                                        .collect::<String>()
                                        .contains(&q_digits))
                        })
                }
            })
            .cloned()
            .collect();
        items.sort_by_key(|a| (!a.starred, a.name.to_lowercase()));
        Ok(items.into_iter().skip(offset as usize).take(limit as usize).collect())
    }
    fn photo_albums(&self) -> std::result::Result<Vec<nectarlink_core::PhotoAlbum>, String> {
        Ok(GALLERY_ALBUMS.lock().unwrap().clone())
    }
    fn photo_list(
        &self,
        album: Option<&str>,
        before: Option<(i64, &str)>,
        limit: u32,
    ) -> std::result::Result<Vec<nectarlink_core::PhotoItem>, String> {
        let mut items: Vec<nectarlink_core::PhotoItem> = GALLERY_ITEMS
            .lock()
            .unwrap()
            .iter()
            .filter(|entry| {
                album.is_none_or(|a| entry.item.album.as_deref() == Some(a))
                    && before.is_none_or(|(date, id)| (entry.item.date, entry.item.id.as_str()) < (date, id))
            })
            .map(|entry| entry.item.clone())
            .collect();
        items.sort_by(|a, b| (b.date, &b.id).cmp(&(a.date, &a.id)));
        items.truncate(limit as usize);
        Ok(items)
    }
    fn photo_thumbs(&self, ids: &[String]) -> std::result::Result<Vec<nectarlink_core::PhotoThumb>, String> {
        let items = GALLERY_ITEMS.lock().unwrap();
        Ok(ids
            .iter()
            .filter_map(|id| {
                let entry = items.iter().find(|e| e.item.id == *id)?;
                Some(nectarlink_core::PhotoThumb { id: id.clone(), data: entry.thumb_jpeg.clone() })
            })
            .collect())
    }
    fn open_photo(
        &self,
        id: &str,
        _shows: &[String],
    ) -> std::result::Result<nectarlink_core::OutgoingFile, String> {
        if id == PHOTO_ID
            && let Some(path) = PHOTO.get()
        {
            say!("A PC asked for the photo; sending it.");
            return Ok(nectarlink_core::OutgoingFile {
                name: nectarlink_core::safe_file_name(&path.to_string_lossy()),
                folder: None,
                source: nectarlink_core::FileSource::Path(path.clone()),
            });
        }
        let items = GALLERY_ITEMS.lock().unwrap();
        let entry = items.iter().find(|e| e.item.id == id).ok_or("no such photo")?;
        say!("A PC asked for gallery item {id}; sending it.");
        Ok(nectarlink_core::OutgoingFile {
            name: entry.item.name.clone(),
            folder: None,
            source: nectarlink_core::FileSource::Path(entry.full_path.clone()),
        })
    }
    fn start_ringing(&self) {
        println!("\x07🔔 Ringing! (stop it from the other device)");
    }
    fn stop_ringing(&self) {
        say!("🔕 Stopped ringing.");
    }
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        say!("Clipboard from a paired device: {text}");
        Ok(())
    }
    fn set_clipboard_image(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        let extension = if mime == "image/jpeg" { "jpg" } else { "png" };
        let path = write_new_temp("nectarlink-clipboard", extension, bytes).map_err(|e| e.to_string())?;
        say!("Clipboard image from a paired device ({} bytes): {}", bytes.len(), path.display());
        Ok(())
    }
    fn media_command(
        &self,
        player: &str,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<(), MediaError> {
        say!(
            "A paired device asked {player} to {}{}",
            action.as_str(),
            match position {
                Some(ms) => format!(" to {}", clock(ms)),
                None => String::new(),
            }
        );
        let sender = MEDIA_COMMANDS.get().ok_or(MediaError::NotFound)?;
        sender.send((action, position)).map_err(|_| MediaError::NotFound)
    }
    fn open_link(&self, _from: &DeviceId, url: &str) -> Result<(), String> {
        say!("A paired device sent a link: {url}");
        Ok(())
    }
    fn power(&self, action: PowerAction) -> Result<(), String> {
        say!("A paired device asked this computer to {} (not done: this is the CLI)", action.as_str());
        Ok(())
    }
    fn dismiss_notification(&self, key: &str) -> Result<(), NotificationError> {
        say!("The PC dismissed {key}");
        Ok(())
    }
    fn run_notification_action(
        &self,
        key: &str,
        action: &str,
        reply: Option<&str>,
    ) -> Result<(), NotificationError> {
        match reply {
            Some(text) => {
                say!("The PC replied to {key}: {text}");
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64);
                let mut updated = None;
                {
                    let mut notes = CHAT_NOTES.lock().unwrap();
                    if let Some(n) = notes.iter_mut().find(|n| n.key == key) {
                        n.text = Some(text.to_owned());
                        n.when = now;
                        if let Some(conv) = n.conversation.as_mut() {
                            conv.messages.push(NotificationChatMessage {
                                sender: None,
                                text: text.to_owned(),
                                time: now,
                                self_sent: true,
                                avatar: None,
                            });
                        }
                        updated = Some(n.clone());
                    }
                }
                if let (Some(node), Some(note)) = (TEXTS_NODE.get().cloned(), updated) {
                    tokio::runtime::Handle::current().spawn(async move {
                        node.notification_posted(note).await;
                    });
                }
            }
            None => say!("The PC ran action {action} of {key}"),
        }
        Ok(())
    }
    fn remote_input(&self, _peer: &DeviceId, input: nectarlink_core::RemoteInput) -> Result<(), String> {
        say!("Remote input: {input:?}");
        Ok(())
    }
    fn remote_pad(
        &self,
        _peer: &DeviceId,
        pad: Option<nectarlink_core::PadState>,
        _wait: bool,
    ) -> Result<(), String> {
        // Only changes, so a phone's repeats every 100 ms don't flood the terminal.
        static LAST: std::sync::Mutex<Option<Option<nectarlink_core::PadState>>> =
            std::sync::Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() != Some(&pad) {
            match pad {
                Some(pad) => say!("Controller: {pad:?}"),
                None => say!("Controller unplugged"),
            }
            *last = Some(pad);
        }
        Ok(())
    }
    fn remote_hold(&self, _peer: &DeviceId, hold: nectarlink_core::RemoteHold) -> Result<(), String> {
        // Only changes, as for the controller.
        static LAST: std::sync::Mutex<(usize, usize)> = std::sync::Mutex::new((0, 0));
        let now = (hold.keys.len(), hold.buttons.len());
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if *last != now {
            say!("Held: {hold:?}");
            *last = now;
        }
        Ok(())
    }
    fn set_phone_toggle(
        &self,
        id: &str,
        value: &nectarlink_core::PhoneToggleValue,
    ) -> std::result::Result<(), String> {
        use nectarlink_core::PhoneToggleValue as V;
        let mut t = sample_toggles();
        match (id, value) {
            ("dnd", V::Bool(on)) => {
                t.dnd = *on;
                say!("Phone DND is now {}.", if *on { "on" } else { "off" });
            }
            ("ringer", V::Mode(mode)) => {
                t.ringer = mode.clone();
                say!("Phone ringer is now {mode}.");
            }
            ("flashlight", V::Bool(on)) => {
                t.flashlight = Some(*on);
                say!("Phone flashlight is now {}.", if *on { "on" } else { "off" });
            }
            ("volume", V::Level(level)) => {
                t.volume = *level;
                say!("Phone volume is now {level}%.");
            }
            ("brightness", V::Level(level)) => {
                t.brightness = *level;
                say!("Phone brightness is now {level}%.");
            }
            ("wifi", V::Bool(on)) => {
                t.wifi = *on;
                say!("Phone Wi-Fi is now {}.", if *on { "on" } else { "off" });
            }
            ("bluetooth", V::Bool(on)) => {
                t.bluetooth = *on;
                say!("Phone Bluetooth is now {}.", if *on { "on" } else { "off" });
            }
            ("location", V::Bool(on)) => {
                t.location = Some(*on);
                say!("Phone location is now {}.", if *on { "on" } else { "off" });
            }
            ("ring_volume", V::Level(level)) => {
                t.ring_volume = Some(*level);
                say!("Phone ring volume is now {level}%.");
            }
            ("notification_volume", V::Level(level)) => {
                t.notification_volume = Some(*level);
                say!("Phone notification volume is now {level}%.");
            }
            ("alarm_volume", V::Level(level)) => {
                t.alarm_volume = Some(*level);
                say!("Phone alarm volume is now {level}%.");
            }
            ("auto_brightness", V::Bool(on)) => {
                t.auto_brightness = Some(*on);
                say!("Phone automatic brightness is now {}.", if *on { "on" } else { "off" });
            }
            _ => return Err("invalid toggle".into()),
        }
        *TOGGLES.lock().unwrap() = Some(t.clone());
        if let Some(node) = TOGGLES_NODE.get().cloned() {
            tokio::runtime::Handle::current().spawn(async move {
                let _ = node.toggles_changed(t).await;
            });
        }
        Ok(())
    }
    fn deck_press(&self, _peer: &DeviceId, tile: &str) -> Result<(), String> {
        say!("A paired device pressed deck tile {tile}");
        Ok(())
    }
    fn set_pc_audio(&self, _peer: &DeviceId, volume: Option<u8>, muted: Option<bool>) -> Result<(), String> {
        say!("A paired device set PC audio: volume={volume:?} muted={muted:?}");
        Ok(())
    }
    fn storage_list(
        &self,
        path: &str,
    ) -> std::result::Result<Vec<nectarlink_core::StorageEntry>, nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        s.list(path)
    }
    fn storage_open_read(
        &self,
        path: &str,
    ) -> std::result::Result<nectarlink_core::StorageReadFile, nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        s.open_read(path)
    }
    fn storage_write(
        &self,
        path: &str,
        staged: &std::path::Path,
        modified: Option<i64>,
    ) -> std::result::Result<nectarlink_core::StorageWriteDone, nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        let done = s.write(path, staged, modified)?;
        say!("Saved {path} ({} bytes) to phone storage.", done.size);
        Ok(done)
    }
    fn storage_mkdir(&self, path: &str) -> std::result::Result<(), nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        s.mkdir(path)?;
        say!("Created folder {path} in phone storage.");
        Ok(())
    }
    fn storage_rename(
        &self,
        from: &str,
        to: &str,
        replace: bool,
    ) -> std::result::Result<(), nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        s.rename(from, to, replace)?;
        say!("Renamed {from} -> {to} in phone storage.");
        Ok(())
    }
    fn storage_remove_empty_folder(
        &self,
        path: &str,
    ) -> std::result::Result<(), nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        s.remove_empty_folder(path)?;
        println!("Deleted the empty folder {path} from phone storage.");
        Ok(())
    }
    fn storage_delete(
        &self,
        path: &str,
        confirmed: bool,
    ) -> std::result::Result<(), nectarlink_core::StorageError> {
        let s = PHONE_STORAGE.get().ok_or(nectarlink_core::StorageError::Unsupported)?;
        s.delete(path, confirmed)?;
        say!("Deleted {path} from phone storage.");
        Ok(())
    }
    fn webcam_sink(&self, peer: &DeviceId) -> Option<Arc<dyn nectarlink_core::WebcamSink>> {
        Some(Arc::new(CliWebcamSink { peer: *peer, frames: std::sync::atomic::AtomicU64::new(0) }))
    }
    fn task_notify(&self, _peer: &DeviceId, task: &TaskNotify) -> Result<(), String> {
        if task.active {
            say!("PC task running [{}]: {}", task.id, task.title);
        } else if let Some(code) = task.exit_code {
            let took = TaskNotify::format_took(task.elapsed_ms);
            if code == 0 {
                say!("PC task finished [{}]: {} ({took})", task.id, task.title);
            } else {
                say!("PC task failed [{}]: {} (exit {code}, {took})", task.id, task.title);
            }
        } else {
            say!("PC task dismissed [{}]", task.id);
        }
        Ok(())
    }
    fn camera_capture_requested(
        &self,
        peer: &DeviceId,
        request: &nectarlink_core::CameraCaptureRequest,
    ) -> Result<(), String> {
        let node = TOGGLES_NODE.get().cloned().ok_or("camera capture is only available with --as-phone")?;
        let peer_id = *peer;
        let req_id = request.request_id.clone();
        let mode = request.mode;
        say!("A PC asked for Continuity Camera ({}, request {}).", mode.as_str(), req_id);
        let delay_ms = std::env::var("NECTARLINK_CLI_CAMERA_DELAY_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1200);
        tokio::runtime::Handle::current().spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let (file_name, jpeg) = match mode {
                nectarlink_core::CameraCaptureMode::Photo => (
                    "IMG_continuity.jpg".to_owned(),
                    sample_jpeg(800, 600, (255, 140, 82), (180, 62, 92), (255, 232, 160)),
                ),
                nectarlink_core::CameraCaptureMode::Scan => (
                    "Scan_continuity.jpg".to_owned(),
                    sample_jpeg(800, 600, (246, 244, 238), (232, 228, 220), (52, 108, 176)),
                ),
            };
            let meta = nectarlink_core::CameraCaptureResultMeta {
                request_id: req_id,
                mode,
                mime: "image/jpeg".into(),
                file_name,
                size: jpeg.len() as u64,
                width: 800,
                height: 600,
            };
            let _ = node.send_camera_capture_result(peer_id, meta, jpeg).await;
        });
        Ok(())
    }
    fn camera_capture_cancelled(&self, _peer: &DeviceId, request_id: &str) {
        say!("Continuity Camera request {request_id} cancelled.");
    }
}
