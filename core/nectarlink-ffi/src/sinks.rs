// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

pub(super) struct FfiMirrorSink {
    pub(super) id: String,
    pub(super) listener: Arc<dyn EventListener>,
}

impl std::fmt::Debug for FfiMirrorSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FfiMirrorSink").field("id", &self.id).finish_non_exhaustive()
    }
}

impl FfiMirrorSink {
    /// Called on the core's own task, not the event thread: an exception the
    /// app's listener throws comes back as a panic, and must not end the task
    /// before it tidies up after the stream.
    fn deliver(&self, event: Event) {
        let delivered =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.listener.on_event(event)));
        if delivered.is_err() {
            tracing::error!("the app's event listener failed on a screen view event; carrying on");
        }
    }
}

impl core::MirrorSink for FfiMirrorSink {
    fn config(&self, config: core::MirrorConfig) {
        self.deliver(Event::PcMirrorConfig {
            id: self.id.clone(),
            codec: config.codec,
            width: config.width,
            height: config.height,
            display: config.display,
        });
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        self.deliver(Event::PcMirrorFrame { id: self.id.clone(), keyframe, time_us, data });
    }

    fn ended(&self) {
        self.deliver(Event::PcMirrorEnded { id: self.id.clone() });
    }
}

impl std::fmt::Debug for PlatformAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PlatformAdapter")
    }
}

fn place(p: &core::SmsPlace) -> SmsPlace {
    SmsPlace { date: p.date, id: p.id.clone() }
}

fn threads(threads: Vec<SmsThread>) -> Vec<core::SmsThread> {
    threads
        .into_iter()
        .map(|t| core::SmsThread {
            id: t.id,
            addresses: t.addresses,
            names: t.names,
            snippet: t.snippet,
            date: t.date,
            unread: t.unread,
            fresh: t.fresh,
            photo: t.photo,
        })
        .collect()
}

/// A backup row from the phone, its columns in name order.
pub(super) fn backup_row_to_core(row: BackupRow) -> core::backup::BackupRow {
    core::backup::BackupRow {
        id: row.id,
        cols: row.cols.into_iter().collect(),
        addrs: row.addrs.into_iter().map(|a| a.into_iter().collect()).collect(),
        parts: row
            .parts
            .into_iter()
            .map(|p| core::backup::BackupPartRow { id: p.id, cols: p.cols.into_iter().collect() })
            .collect(),
    }
}

impl core::Platform for PlatformAdapter {
    fn diag_facts(&self) -> Option<(core::diag::report::DeviceFacts, Vec<(String, String)>)> {
        self.0.diag_facts().map(ReportDevice::split)
    }
    fn start_ringing(&self) {
        self.0.start_ringing();
    }
    fn stop_ringing(&self) {
        self.0.stop_ringing();
    }
    fn dismiss_notification(&self, key: &str) -> Result<(), core::NotificationError> {
        Ok(self.0.dismiss_notification(key.to_owned())?)
    }
    fn run_notification_action(
        &self,
        key: &str,
        action: &str,
        reply: Option<&str>,
    ) -> Result<(), core::NotificationError> {
        Ok(self.0.run_notification_action(key.to_owned(), action.to_owned(), reply.map(str::to_owned))?)
    }
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        if self.0.set_clipboard(text.to_owned()) { Ok(()) } else { Err("the clipboard rejected it".into()) }
    }
    fn set_clipboard_private(&self, text: &str) -> Result<(), String> {
        if self.0.set_clipboard_private(text.to_owned()) {
            Ok(())
        } else {
            Err("the phone couldn't set the clipboard".to_owned())
        }
    }
    fn clear_clipboard_private(&self, text: &str) {
        self.0.clear_clipboard_private(text.to_owned());
    }
    fn set_clipboard_rich(&self, text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
        if self.0.set_clipboard_rich(text.to_owned(), html.map(str::to_owned), rtf.map(str::to_owned)) {
            Ok(())
        } else {
            Err("the clipboard rejected it".into())
        }
    }
    fn media_command(
        &self,
        player: &str,
        action: core::MediaAction,
        position: Option<u64>,
    ) -> Result<(), core::MediaError> {
        Ok(self.0.media_command(player.to_owned(), action.into(), position)?)
    }
    fn adb_may_be_connected(&self) -> bool {
        self.0.adb_may_be_connected()
    }
    fn open_link(&self, from: &DeviceId, url: &str) -> Result<(), String> {
        if self.0.open_link(from.to_string(), url.to_owned()) { Ok(()) } else { Err("not shown".into()) }
    }
    fn watch_offered(
        &self,
        from: &DeviceId,
        player: &str,
        title: Option<&str>,
        file: Option<&core::WatchFile>,
    ) -> Result<(), String> {
        let file =
            file.map(|f| WatchFileOffer { name: f.name.clone(), size: f.size, position_ms: f.position });
        if self.0.watch_offered(from.to_string(), player.to_owned(), title.map(str::to_owned), file) {
            Ok(())
        } else {
            Err("not shown".into())
        }
    }
    fn task_notify(&self, from: &DeviceId, task: &core::TaskNotify) -> Result<(), String> {
        if self.0.task_notify(from.to_string(), task.clone().into()) {
            Ok(())
        } else {
            Err("not shown".into())
        }
    }
    fn set_clipboard_image(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        if self.0.set_clipboard_image(mime.to_owned(), bytes.to_vec()) {
            Ok(())
        } else {
            Err("the clipboard rejected it".into())
        }
    }
    fn app_uninstall_requested(&self, peer: &DeviceId, pkg: &str) -> Result<(), String> {
        if self.0.app_uninstall_requested(peer.to_string(), pkg.to_owned()) {
            Ok(())
        } else {
            Err("the phone couldn't uninstall it".into())
        }
    }
    fn app_manage_requested(
        &self,
        peer: &DeviceId,
        pkg: &str,
        action: &str,
    ) -> Result<(), core::AppManageRefusal> {
        match self.0.app_manage_requested(peer.to_string(), pkg.to_owned(), action.to_owned()) {
            AppManageResult::Done => Ok(()),
            AppManageResult::SwitchOff => Err(core::AppManageRefusal::SwitchOff),
            AppManageResult::Protected => Err(core::AppManageRefusal::Protected),
            AppManageResult::Unsupported => Err(core::AppManageRefusal::Unsupported),
            AppManageResult::Failed => {
                Err(core::AppManageRefusal::Failed("the phone said it didn't work".into()))
            }
        }
    }
    fn mirror_requested(&self, peer: &DeviceId, options: &core::MirrorStart) -> Result<(), String> {
        let options = MirrorOptions {
            max_size: options.max_size,
            fps: options.fps,
            bitrate: options.bitrate,
            audio: options.audio,
            session: options.session,
            app: options.app.clone(),
            stay_awake: options.stay_awake,
            screen_off: options.screen_off,
            sound_only: options.sound_only,
            app_user: options.app_user,
            no_prompt: options.no_prompt,
            notification_key: options.notification_key.clone(),
            continue_open: options.continue_open,
            run: options.run,
        };
        if self.0.mirror_requested(peer.to_string(), options) {
            Ok(())
        } else {
            Err("the phone couldn't".into())
        }
    }
    fn phone_screen_look(&self) -> core::PhoneScreenLook {
        match self.0.phone_screen_look() {
            PhoneScreenLook::Ready => core::PhoneScreenLook::Ready,
            PhoneScreenLook::Locked => core::PhoneScreenLook::Locked,
            PhoneScreenLook::NoSign => core::PhoneScreenLook::NoSign,
            PhoneScreenLook::Untouched => core::PhoneScreenLook::Untouched,
        }
    }
    fn phone_screen_asked(
        &self,
        peer: &DeviceId,
        question: core::PhoneScreenQuestion,
    ) -> core::PhoneScreenAsk {
        let core::PhoneScreenQuestion { ask, max_size, fps, bitrate } = question;
        let question = PhoneScreenQuestion { ask, max_size, fps, bitrate };
        match self.0.phone_screen_asked(peer.to_string(), question) {
            PhoneScreenAsk::Asking => core::PhoneScreenAsk::Asking,
            PhoneScreenAsk::Busy => core::PhoneScreenAsk::Busy,
            PhoneScreenAsk::CantAsk => core::PhoneScreenAsk::CantAsk,
        }
    }
    fn phone_screen_over(&self, peer: &DeviceId, ask: u64, why: core::PhoneScreenEnd) {
        self.0.phone_screen_over(peer.to_string(), ask, why.into());
    }
    fn phone_screen_input(&self, peer: &DeviceId, input: core::MirrorInput) {
        self.0.phone_screen_input(peer.to_string(), input.into());
    }
    fn mirror_stop_requested(&self, peer: &DeviceId, session: u32) {
        self.0.mirror_stop_requested(peer.to_string(), session);
    }
    fn mirror_run_stopped(&self, peer: &DeviceId, session: u32, run: u64, asked_here: bool) {
        self.0.mirror_run_stopped(peer.to_string(), session, run, asked_here);
    }
    fn mirror_forbidden(&self, peer: &DeviceId) {
        self.0.mirror_forbidden(peer.to_string());
    }
    fn mirror_keyframe_requested(&self, peer: &DeviceId, session: u32) {
        self.0.mirror_keyframe_requested(peer.to_string(), session);
    }
    fn mirror_open_notification(&self, peer: &DeviceId, session: u32, key: &str) {
        self.0.mirror_open_notification(peer.to_string(), session, key.to_owned());
    }
    fn mirror_resize_requested(
        &self,
        peer: &DeviceId,
        session: u32,
        width: u32,
        height: u32,
        zoom: u32,
        dpi: Option<u32>,
    ) {
        self.0.mirror_resize_requested(peer.to_string(), session, width, height, zoom, dpi);
    }
    fn mirror_power_requested(&self, peer: &DeviceId, stay_awake: bool, screen_off: bool) {
        self.0.mirror_power_requested(peer.to_string(), stay_awake, screen_off);
    }
    fn mirror_rotate_requested(&self, peer: &DeviceId, landscape: bool) {
        self.0.mirror_rotate_requested(peer.to_string(), landscape);
    }
    fn mirror_sound_requested(&self, peer: &DeviceId, on: bool) {
        self.0.mirror_sound_requested(peer.to_string(), on);
    }
    fn mirror_volume_changed(&self, peer: &DeviceId, level: u8) {
        self.0.mirror_volume_changed(peer.to_string(), level);
    }
    fn mirror_input(&self, peer: &DeviceId, session: u32, input: core::MirrorInput) {
        self.0.mirror_input(peer.to_string(), session, input.into());
    }
    fn pointer_enter(
        &self,
        peer: &DeviceId,
        edge: core::PointerEdge,
        y: f32,
    ) -> Result<core::PointerScreen, String> {
        let edge = match edge {
            core::PointerEdge::Left => "left",
            core::PointerEdge::Right => "right",
            core::PointerEdge::Top => "top",
            core::PointerEdge::Bottom => "bottom",
        };
        match self.0.pointer_enter(peer.to_string(), edge.to_owned(), y) {
            PointerEntry::Entered { screen: PointerScreen { width, height, scale } } => {
                Ok(core::PointerScreen { width, height, scale })
            }
            PointerEntry::AsksFirst => Err(core::ASKS_FIRST.into()),
            PointerEntry::Unable => Err("the phone can't show a pointer".into()),
        }
    }
    fn pointer_move(&self, peer: &DeviceId, moved: core::PointerMove) {
        self.0.pointer_move(peer.to_string(), moved.dx, moved.dy, moved.buttons, moved.wheel);
    }
    fn pointer_where(&self, peer: &DeviceId) -> Option<core::PointerAt> {
        self.0.pointer_where(peer.to_string()).map(|PointerPosition { x, y }| core::PointerAt { x, y })
    }
    fn pointer_leave(&self, peer: &DeviceId) {
        self.0.pointer_leave(peer.to_string());
    }
    fn webcam_requested(&self, peer: &DeviceId, options: &core::WebcamStart) -> Result<(), String> {
        let options = WebcamOptions {
            camera: options.camera.clone(),
            width: options.width,
            height: options.height,
            fps: options.fps,
            bitrate: options.bitrate,
        };
        if self.0.webcam_requested(peer.to_string(), options) {
            Ok(())
        } else {
            Err("the phone couldn't".into())
        }
    }
    fn webcam_control_requested(
        &self,
        peer: &DeviceId,
        control: &core::WebcamControl,
    ) -> Result<core::WebcamControls, core::WebcamControlRefusal> {
        let info = self.0.webcam_control_requested(peer.to_string(), control.into())?;
        Ok(info.into())
    }
    fn webcam_stop_requested(&self, peer: &DeviceId) {
        self.0.webcam_stop_requested(peer.to_string());
    }
    fn mic_requested(&self, peer: &DeviceId) -> Result<(), String> {
        if self.0.mic_requested(peer.to_string()) { Ok(()) } else { Err("not asked".into()) }
    }
    fn mic_stop_requested(&self, peer: &DeviceId) {
        self.0.mic_stop_requested(peer.to_string());
    }
    fn proximity_allow_once(&self, pc: &DeviceId, pc_name: &str, what: &str) -> bool {
        self.0.proximity_allow_once(pc.to_string(), pc_name.to_owned(), what.to_owned())
    }
    fn call_audio_requested(&self, peer: &DeviceId, call_id: &str) -> Result<(), String> {
        if self.0.call_audio_requested(peer.to_string(), call_id.to_owned()) {
            Ok(())
        } else {
            Err("the phone can't reach the call's sound".into())
        }
    }
    fn call_audio_apps(&self, peer: &DeviceId) -> core::CallAudioApps {
        let apps = self.0.call_audio_apps(peer.to_string());
        core::CallAudioApps {
            apps: apps.into_iter().map(|a| core::CallAudioApp { package: a.pkg, name: a.name }).collect(),
        }
    }
    fn call_audio_app_requested(
        &self,
        peer: &DeviceId,
        package: Option<&str>,
        call_id: Option<&str>,
    ) -> Result<(), String> {
        let (package, call_id) = (package.map(str::to_owned), call_id.map(str::to_owned));
        if self.0.call_audio_app_requested(peer.to_string(), package, call_id) {
            Ok(())
        } else {
            Err("the phone can't reach the app's sound".into())
        }
    }
    fn call_audio_stop_requested(&self, peer: &DeviceId) {
        self.0.call_audio_stop_requested(peer.to_string());
    }
    fn webcam_keyframe_requested(&self, peer: &DeviceId) {
        self.0.webcam_keyframe_requested(peer.to_string());
    }
    fn camera_capture_requested(
        &self,
        peer: &DeviceId,
        request: &core::CameraCaptureRequest,
    ) -> Result<(), String> {
        let mode = match request.mode {
            core::CameraCaptureMode::Photo => "photo",
            core::CameraCaptureMode::Scan => "scan",
        };
        if self.0.camera_capture_requested(peer.to_string(), request.request_id.clone(), mode.to_owned()) {
            Ok(())
        } else {
            Err("camera capture unavailable".into())
        }
    }
    fn camera_capture_cancelled(&self, peer: &DeviceId, request_id: &str) {
        self.0.camera_capture_cancelled(peer.to_string(), request_id.to_owned());
    }
    fn phone_apps(&self, with_off: bool) -> Result<Vec<core::PhoneApp>, String> {
        Ok(self
            .0
            .phone_apps(with_off)
            .into_iter()
            .map(|a| core::PhoneApp {
                pkg: a.pkg,
                label: a.label,
                icon: a.icon,
                icon_rev: a.icon_rev,
                user_id: a.user_id.filter(|&u| u > 0),
                profile_kind: a.profile_kind,
                off: with_off && a.off,
                system: false,
                removed: false,
                no_launcher: false,
            })
            .collect())
    }
    fn phone_app_icons(&self, apps: &[core::AppIconKey]) -> Result<Vec<core::PhoneAppIcon>, String> {
        let apps = apps.iter().map(|a| AppIconKey { pkg: a.pkg.clone(), user_id: a.user_id }).collect();
        Ok(self
            .0
            .phone_app_icons(apps)
            .into_iter()
            .map(|a| core::PhoneAppIcon { pkg: a.pkg, user_id: a.user_id, rev: a.rev, png: a.png })
            .collect())
    }
    fn all_phone_apps(&self) -> Result<Vec<core::PhoneApp>, String> {
        Ok(self
            .0
            .all_phone_apps()
            .into_iter()
            .filter(|a| a.user_id.is_none_or(|u| u == 0))
            .map(|a| core::PhoneApp {
                pkg: a.pkg,
                label: a.label,
                icon: None,
                icon_rev: None,
                user_id: None,
                profile_kind: None,
                off: a.off,
                system: a.system,
                removed: a.removed,
                no_launcher: a.no_launcher,
            })
            .collect())
    }
    fn sms_threads(&self, limit: u32) -> Result<Vec<core::SmsThread>, String> {
        Ok(threads(self.0.sms_threads(limit).map_err(|e| e.to_string())?))
    }
    fn sms_threads_before(
        &self,
        before: &core::SmsPlace,
        limit: u32,
    ) -> Result<Vec<core::SmsThread>, String> {
        Ok(threads(self.0.sms_threads_before(place(before), limit).map_err(|e| e.to_string())?))
    }
    fn sms_threads_with(&self, people: &[String]) -> Result<Vec<core::SmsThread>, String> {
        Ok(threads(self.0.sms_threads_with(people.to_vec()).map_err(|e| e.to_string())?))
    }
    fn sms_search(
        &self,
        text: &str,
        before: Option<&core::SmsPlace>,
        limit: u32,
    ) -> Result<core::SmsResults, String> {
        let results =
            self.0.sms_search(text.to_owned(), before.map(place), limit).map_err(|e| e.to_string())?;
        Ok(core::SmsResults {
            found: results
                .found
                .into_iter()
                .map(|f| core::SmsFound {
                    thread: f.thread,
                    message: f.message,
                    date: f.date,
                    outgoing: f.outgoing,
                    text: f.text,
                })
                .collect(),
            threads: threads(results.threads),
        })
    }
    fn sms_messages(
        &self,
        thread: &str,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<core::SmsMessage>, String> {
        Ok(self
            .0
            .sms_messages(thread.to_owned(), before, limit)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|m| core::SmsMessage {
                id: m.id,
                thread: m.thread,
                address: m.address,
                body: m.body,
                date: m.date,
                outgoing: m.outgoing,
                status: m.status,
                parts: m
                    .parts
                    .into_iter()
                    .map(|p| core::SmsPart { id: p.id, mime: p.mime, size: p.size })
                    .collect(),
                sim: m.sim,
            })
            .collect())
    }
    fn sms_send(&self, to: &[String], body: &str) -> Result<(), String> {
        if self.0.sms_send(to.to_vec(), body.to_owned()) { Ok(()) } else { Err("not sent".into()) }
    }
    fn send_sms_with_attachments(
        &self,
        to: &[String],
        body: &str,
        attachments: &[core::SmsAttachment],
    ) -> Result<(), String> {
        if attachments.is_empty() {
            return self.sms_send(to, body);
        }
        let att: Vec<SmsAttachment> =
            attachments.iter().cloned().map(|a| SmsAttachment { mime: a.mime, data: a.data }).collect();
        if self.0.send_sms_with_attachments(to.to_vec(), body.to_owned(), att) {
            Ok(())
        } else {
            Err("not sent".into())
        }
    }
    fn sms_sims(&self) -> Result<core::CallSims, String> {
        let sims = self.0.sms_sims();
        let default = sims.iter().find(|s| s.is_default).map(|s| s.id.clone());
        Ok(core::CallSims {
            sims: sims.into_iter().map(|s| core::CallSim { id: s.id, label: s.label }).collect(),
            default,
        })
    }
    fn send_sms_on(
        &self,
        to: &[String],
        body: &str,
        attachments: &[core::SmsAttachment],
        sim: &str,
    ) -> Result<(), String> {
        let att: Vec<SmsAttachment> =
            attachments.iter().cloned().map(|a| SmsAttachment { mime: a.mime, data: a.data }).collect();
        if self.0.sms_send_on(to.to_vec(), body.to_owned(), att, sim.to_owned()) {
            Ok(())
        } else {
            Err("not sent".into())
        }
    }
    fn send_group_sms(
        &self,
        to: &[String],
        body: &str,
        attachments: &[core::SmsAttachment],
        sim: Option<&str>,
    ) -> Result<(), String> {
        let att: Vec<SmsAttachment> =
            attachments.iter().cloned().map(|a| SmsAttachment { mime: a.mime, data: a.data }).collect();
        if self.0.sms_send_group(to.to_vec(), body.to_owned(), att, sim.map(str::to_owned)) {
            Ok(())
        } else {
            Err("not sent".into())
        }
    }
    fn sms_mark_read(&self, thread: &str) -> Result<(), String> {
        if self.0.sms_mark_read(thread.to_owned()) { Ok(()) } else { Err("not marked read".into()) }
    }
    fn sms_mark_unread(&self, thread: &str, message: Option<&str>) -> Result<(), String> {
        if self.0.sms_mark_unread(thread.to_owned(), message.map(str::to_owned)) {
            Ok(())
        } else {
            Err("not marked unread".into())
        }
    }
    fn sms_delete(&self, thread: &str, messages: &[String], before: Option<i64>) -> Result<(), String> {
        if self.0.sms_delete(thread.to_owned(), messages.to_vec(), before) {
            Ok(())
        } else {
            Err("not deleted".into())
        }
    }
    fn sms_part(&self, id: &str) -> Result<(String, Vec<u8>), String> {
        let part = self.0.sms_part(id.to_owned()).ok_or("it's gone")?;
        Ok((part.mime, part.data))
    }
    fn backup_rows(
        &self,
        set: core::backup::BackupSet,
        after: i64,
        limit: u32,
    ) -> Result<Option<Vec<core::backup::BackupRow>>, String> {
        let set = match set {
            core::backup::BackupSet::Sms => BackupSet::Sms,
            core::backup::BackupSet::Mms => BackupSet::Mms,
            core::backup::BackupSet::Calls => BackupSet::Calls,
        };
        let page = self.0.backup_rows(set, after, limit).ok_or("couldn't read the rows")?;
        if !page.readable {
            return Ok(None);
        }
        Ok(Some(page.rows.into_iter().map(backup_row_to_core).collect()))
    }
    fn backup_part(&self, id: i64, offset: u64, max: u32) -> Result<(u64, Vec<u8>), String> {
        let chunk = self.0.backup_part(id, offset, max).ok_or("it's gone")?;
        let mut data = chunk.data;
        data.truncate(max as usize);
        Ok((chunk.size, data))
    }
    fn backup_contacts(
        &self,
        after: i64,
        limit: u32,
        seen: Option<&str>,
    ) -> Result<Option<core::backup::BackupContacts>, String> {
        let page = self
            .0
            .backup_contacts(after, limit, seen.map(str::to_owned))
            .ok_or("couldn't read the contacts")?;
        Ok(page.readable.then(|| core::backup::BackupContacts {
            cards: page
                .cards
                .into_iter()
                .map(|c| core::backup::BackupCard { id: c.id, card: c.card })
                .collect(),
            next: page.next,
            left_out: page.left_out,
            mark: page.mark,
            same: page.same,
        }))
    }
    fn end_call_if_idle(&self, id: &str) -> bool {
        self.0.end_call_if_idle(id.to_owned())
    }
    fn call_command(&self, id: &str, command: core::CallCommand) -> Result<(), String> {
        let command = match command {
            core::CallCommand::Answer => CallCommand::Answer,
            core::CallCommand::Decline => CallCommand::Decline,
            core::CallCommand::Silence => CallCommand::Silence,
            core::CallCommand::Mute(on) => CallCommand::Mute { on },
            core::CallCommand::Speaker(on) => CallCommand::Speaker { on },
            core::CallCommand::Hold(on) => CallCommand::Hold { on },
            core::CallCommand::Dtmf(digit) => CallCommand::Dtmf { digit: digit.to_string() },
            core::CallCommand::Volume(up) => CallCommand::Volume { up },
        };
        if self.0.call_command(id.to_owned(), command) { Ok(()) } else { Err("the phone couldn't".into()) }
    }
    fn call_log(&self, before: Option<i64>, limit: u32) -> Result<Vec<core::CallLogEntry>, String> {
        Ok(self
            .0
            .call_log(before, limit)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|e| core::CallLogEntry {
                id: e.id,
                number: e.number,
                name: e.name,
                direction: e.direction,
                date: e.date,
                duration: e.duration,
                photo: e.photo,
            })
            .collect())
    }
    fn call_dial(&self, number: &str) -> Result<(), String> {
        if self.0.call_dial(number.to_owned()) { Ok(()) } else { Err("the phone couldn't".into()) }
    }
    fn call_sims(&self) -> Result<core::CallSims, String> {
        let sims = self.0.call_sims();
        let default = sims.iter().find(|s| s.is_default).map(|s| s.id.clone());
        Ok(core::CallSims {
            sims: sims.into_iter().map(|s| core::CallSim { id: s.id, label: s.label }).collect(),
            default,
        })
    }
    fn call_dial_on(&self, number: &str, sim: &str) -> Result<(), String> {
        if self.0.call_dial_on(number.to_owned(), sim.to_owned()) {
            Ok(())
        } else {
            Err("the phone couldn't".into())
        }
    }
    fn contacts(&self, query: Option<&str>, offset: u32, limit: u32) -> Result<Vec<core::Contact>, String> {
        Ok(self
            .0
            .contacts(query.map(str::to_owned), offset, limit)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|c| core::Contact {
                id: c.id,
                name: c.name,
                numbers: c
                    .numbers
                    .into_iter()
                    .map(|n| core::ContactNumber { number: n.number, label: n.label })
                    .collect(),
                starred: c.starred,
                photo: c.photo,
            })
            .collect())
    }
    fn open_photo(&self, id: &str, shows: &[String]) -> Result<core::OutgoingFile, String> {
        let file = self.0.open_photo(id.to_owned(), shows.to_vec()).ok_or("it's gone")?;
        file_to_send(file).map_err(|e| e.to_string())
    }
    fn open_photo_as_jpeg(&self, id: &str) -> Result<core::OutgoingFile, String> {
        let file = self.0.open_photo_as_jpeg(id.to_owned()).ok_or("it's gone")?;
        file_to_send(file).map_err(|e| e.to_string())
    }
    fn open_live_video(&self, id: &str) -> Option<core::OutgoingFile> {
        file_to_send(self.0.open_live_video(id.to_owned())?).ok()
    }
    fn open_photo_to_read(&self, id: &str) -> Result<Option<core::OutgoingFile>, String> {
        let file = self.0.open_photo_to_read(id.to_owned()).map_err(|e| e.to_string())?;
        file.map(file_to_send).transpose().map_err(|e| e.to_string())
    }
    fn photo_read_over(&self, id: &str) {
        self.0.photo_read_over(id.to_owned());
    }
    fn photos_open_slowly(&self) -> bool {
        self.0.photos_open_slowly()
    }
    fn photo_file_done(&self, path: &std::path::Path) {
        self.0.photo_file_done(path.to_string_lossy().into_owned());
    }
    fn photos_limited(&self) -> bool {
        self.0.photos_limited()
    }
    fn open_uri(&self, uri: &str) -> Result<std::fs::File, String> {
        #[cfg(unix)]
        {
            use std::os::fd::FromRawFd;
            let fd = self.0.open_uri(uri.to_owned()).ok_or_else(|| "can't open URI".to_owned())?;
            if fd < 0 {
                return Err("invalid file descriptor".into());
            }
            // SAFETY: the platform hands over a detached descriptor it no
            // longer uses (documented on `Platform::open_uri`); `File` closes it.
            #[allow(unsafe_code)]
            Ok(unsafe { std::fs::File::from_raw_fd(fd) })
        }
        #[cfg(not(unix))]
        {
            let _ = uri;
            Err("content URIs exist only on Android".into())
        }
    }
    fn photo_albums(&self) -> Result<Vec<core::PhotoAlbum>, String> {
        Ok(self
            .0
            .photo_albums()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|a| core::PhotoAlbum { id: a.id, name: a.name, count: a.count, cover: a.cover })
            .collect())
    }
    fn photo_list(
        &self,
        album: Option<&str>,
        before: Option<(i64, &str)>,
        limit: u32,
    ) -> Result<Vec<core::PhotoItem>, String> {
        let (date, id) = before.map_or((None, String::new()), |(date, id)| (Some(date), id.to_owned()));
        Ok(self
            .0
            .photo_list(album.map(str::to_owned), date, id, limit)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|i| core::PhotoItem {
                id: i.id,
                name: i.name,
                date: i.date,
                size: i.size,
                width: i.width,
                height: i.height,
                duration: i.duration,
                album: i.album,
                edited: i.edited,
                live: i.live,
            })
            .collect())
    }
    fn photo_delete(&self, ids: &[String]) -> Result<u32, String> {
        Ok(self.0.photo_delete(ids.to_vec()))
    }
    fn photo_thumbs(&self, ids: &[String]) -> Result<Vec<core::PhotoThumb>, String> {
        Ok(self
            .0
            .photo_thumbs(ids.to_vec())
            .into_iter()
            .map(|t| core::PhotoThumb { id: t.id, data: t.data })
            .collect())
    }
    fn unlock_wrap(
        &self,
        pc: &core::DeviceId,
        ask: &core::unlock::Ask,
        key: &[u8],
    ) -> Result<Vec<u8>, core::unlock::KeyRefusal> {
        Ok(self.0.unlock_wrap(
            pc.to_string(),
            ask.pc_name.clone(),
            ask.user_name.clone(),
            ask.user.clone(),
            key.to_vec(),
        )?)
    }
    fn unlock_unwrap(
        &self,
        pc: &core::DeviceId,
        ask: &core::unlock::Ask,
        wrapped: &[u8],
    ) -> Result<Vec<u8>, core::unlock::KeyRefusal> {
        Ok(self.0.unlock_unwrap(
            pc.to_string(),
            ask.pc_name.clone(),
            ask.user_name.clone(),
            ask.user.clone(),
            wrapped.to_vec(),
        )?)
    }
    fn unlock_forget(&self, pc: &core::DeviceId, user: Option<&str>) {
        self.0.unlock_forget(pc.to_string(), user.map(str::to_owned));
    }
    fn linux_unlock_enroll(
        &self,
        pc: &core::DeviceId,
        ask: &core::linux_unlock::Ask,
        attempt: &core::linux_unlock::Attempt,
    ) -> Result<Vec<u8>, core::unlock::KeyRefusal> {
        let timeout_ms = u64::try_from(ask.timeout.as_millis()).unwrap_or(u64::MAX);
        Ok(self.0.linux_unlock_enroll(
            pc.to_string(),
            ask.pc_name.clone(),
            ask.user_name.clone(),
            ask.uid,
            timeout_ms,
            Arc::new(LinuxUnlockAttempt(attempt.clone())),
        )?)
    }
    fn linux_unlock_sign(
        &self,
        pc: &core::DeviceId,
        uid: u32,
        transcript: &[u8],
        attempt: &core::linux_unlock::Attempt,
    ) -> Result<Vec<u8>, core::unlock::KeyRefusal> {
        Ok(self.0.linux_unlock_sign(
            pc.to_string(),
            uid,
            transcript.to_vec(),
            Arc::new(LinuxUnlockAttempt(attempt.clone())),
        )?)
    }
    fn linux_unlock_forget(&self, pc: &core::DeviceId, uid: Option<u32>) {
        self.0.linux_unlock_forget(pc.to_string(), uid);
    }
    fn set_phone_toggle(&self, id: &str, value: &core::PhoneToggleValue) -> Result<(), String> {
        let value = match value {
            core::PhoneToggleValue::Bool(on) => PhoneToggleValue::Bool { on: *on },
            core::PhoneToggleValue::Level(level) => PhoneToggleValue::Level { level: *level },
            core::PhoneToggleValue::Mode(mode) => PhoneToggleValue::Mode { mode: mode.clone() },
        };
        if self.0.set_phone_toggle(id.to_owned(), value) { Ok(()) } else { Err("the phone couldn't".into()) }
    }
    fn phone_wallpaper(&self) -> core::Wallpaper {
        let read = self.0.phone_wallpaper();
        core::Wallpaper { jpeg: read.jpeg, why: read.why }
    }
    fn storage_list(&self, path: &str) -> Result<Vec<core::StorageEntry>, core::StorageError> {
        let items = self.0.storage_list(path.to_owned())?;
        Ok(items
            .into_iter()
            .map(|e| core::StorageEntry {
                name: e.name,
                size: e.size,
                modified: e.modified,
                is_dir: e.is_dir,
            })
            .collect())
    }
    fn storage_id(&self, path: &str) -> Option<String> {
        self.0.storage_id(path.to_owned())
    }
    fn storage_space(&self, path: &str) -> Option<core::StorageSpace> {
        let space = self.0.storage_space(path.to_owned())?;
        Some(core::StorageSpace { free: space.free, total: space.total })
    }
    fn storage_open_read(&self, path: &str) -> Result<core::StorageReadFile, core::StorageError> {
        let file = self.0.storage_open_read(path.to_owned())?;
        let outgoing = file_to_send(file.source).map_err(|e| core::StorageError::Failed(e.to_string()))?;
        Ok(core::StorageReadFile { source: outgoing.source, size: file.size, modified: file.modified })
    }
    fn storage_staging_dir(&self, path: &str) -> Option<std::path::PathBuf> {
        self.0.storage_staging_dir(path.to_owned()).map(Into::into)
    }
    fn storage_write(
        &self,
        path: &str,
        staged: &std::path::Path,
        modified: Option<i64>,
    ) -> Result<core::StorageWriteDone, core::StorageError> {
        let staged_str = staged.to_string_lossy().into_owned();
        let done = self.0.storage_write(path.to_owned(), staged_str, modified)?;
        // The app reports the date the file really has (PhoneStorage.write).
        Ok(core::StorageWriteDone { size: done.size, modified: done.modified, actual: true })
    }
    fn storage_mkdir(&self, path: &str) -> Result<(), core::StorageError> {
        Ok(self.0.storage_mkdir(path.to_owned())?)
    }
    fn storage_rename(&self, from: &str, to: &str, replace: bool) -> Result<(), core::StorageError> {
        Ok(self.0.storage_rename(from.to_owned(), to.to_owned(), replace)?)
    }
    fn storage_delete(&self, path: &str, confirmed: bool) -> Result<(), core::StorageError> {
        Ok(self.0.storage_delete(path.to_owned(), confirmed)?)
    }
    fn storage_remove_empty_folder(&self, path: &str) -> Result<(), core::StorageError> {
        Ok(self.0.storage_remove_empty_folder(path.to_owned())?)
    }
    fn storage_thumb(&self, path: &str) -> Result<Vec<u8>, core::StorageError> {
        Ok(self.0.storage_thumb(path.to_owned())?)
    }
    fn remote_input(&self, peer: &DeviceId, input: core::RemoteInput) -> Result<(), String> {
        let input = DeviceInput::from_core(input).ok_or("this device doesn't take that input")?;
        if self.0.device_input(peer.to_string(), input) {
            Ok(())
        } else {
            Err("this device can't take input now".into())
        }
    }
    fn mirror_sink(&self, peer: &DeviceId, session: u32) -> Option<Arc<dyn core::MirrorSink>> {
        if session != core::MIRROR_SCREEN {
            return None;
        }
        Some(Arc::new(FfiMirrorSink { id: peer.to_string(), listener: self.1.clone() }))
    }
}

/// Written into the key file, so one phone's file is never taken for another
/// system's: 2 is the Android Keystore's (and the Mac's Keychain), 3 the
/// iPhone's Keychain.
const APP_PROTECTOR: u8 = if cfg!(target_os = "ios") { 3 } else { 2 };

impl core::KeyProtector for KeyProtectorAdapter {
    fn id(&self) -> u8 {
        APP_PROTECTOR
    }
    fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
        self.0.protect(plaintext.to_vec()).map_err(std::io::Error::other)
    }
    fn unprotect(&self, ciphertext: &[u8]) -> std::io::Result<Vec<u8>> {
        self.0.unprotect(ciphertext.to_vec()).map_err(std::io::Error::other)
    }
}

/// Cancellation of a single Linux unlock or enrollment on the phone.
#[derive(Debug, uniffi::Object)]
pub struct LinuxUnlockAttempt(core::linux_unlock::Attempt);

#[uniffi::export]
impl LinuxUnlockAttempt {
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    pub async fn wait_cancelled(&self) {
        self.0.cancelled().await;
    }
}
