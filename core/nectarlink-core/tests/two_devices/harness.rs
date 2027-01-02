// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Minimal valid 1x1 JPEG with a `tag` byte in a COM segment so thumbnails stay distinct.
pub(super) fn tiny_jpeg(tag: u8) -> Vec<u8> {
    vec![
        0xff, 0xd8, 0xff, 0xfe, 0x00, 0x03, tag, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01,
        0x01, 0x11, 0x00, 0xff, 0xd9,
    ]
}

/// A PNG's signature and header, saying it is `side` pixels a side.
pub(super) fn png_header(side: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend_from_slice(&side.to_be_bytes());
    png.extend_from_slice(&side.to_be_bytes());
    png
}

type MmsRecord = (Vec<String>, String, Vec<nectarlink_core::SmsAttachment>);
/// A delete the phone was asked for: the conversation, the messages named, and the bound (ms).
type DeleteRecord = (String, Vec<String>, Option<i64>);
type RichClipboardRecord = (String, Option<String>, Option<String>);
type LinuxUnlockPause = (tokio::sync::oneshot::Sender<()>, std::sync::mpsc::Receiver<()>);
type MirrorStopPause = (tokio::sync::oneshot::Sender<()>, std::sync::mpsc::Receiver<()>);

fn wait_for_linux_biometric(
    pause: &Mutex<Option<LinuxUnlockPause>>,
    attempt: &nectarlink_core::linux_unlock::Attempt,
) -> Result<(), nectarlink_core::unlock::KeyRefusal> {
    let pause = pause.lock().unwrap().take();
    let Some((started, resume)) = pause else { return Ok(()) };
    started.send(()).unwrap();
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        if attempt.is_cancelled() {
            return Err(nectarlink_core::unlock::KeyRefusal::Declined);
        }
        match resume.recv_timeout(Duration::from_millis(10)) {
            Ok(()) => return Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if std::time::Instant::now() < deadline => {}
            err => panic!("test did not resume the biometric: {err:?}"),
        }
    }
}

/// An output's ID, and the volume and mute asked for (#1731).
type OutputChange = (String, Option<u8>, Option<bool>);

#[derive(Debug, Default)]
pub(super) struct RecordingPlatform {
    pub(super) rings: Mutex<Vec<bool>>,
    pub(super) dismissed: Mutex<Vec<String>>,
    /// How long dismissing one notification takes, in ms.
    pub(super) dismiss_ms: std::sync::atomic::AtomicU64,
    pub(super) actions: Mutex<Vec<(String, String, Option<String>)>>,
    pub(super) clipboard: Mutex<Vec<String>>,
    pub(super) clipboard_private: Mutex<Vec<String>>,
    pub(super) clipboard_cleared: Mutex<Vec<String>>,
    pub(super) clipboard_rich: Mutex<Vec<RichClipboardRecord>>,
    pub(super) images: Mutex<Vec<(String, Vec<u8>)>>,
    pub(super) media: Mutex<Vec<(String, MediaAction, Option<u64>)>>,
    pub(super) power: Mutex<Vec<PowerAction>>,
    /// Makes locking fail, as when Windows doesn't lock.
    pub(super) lock_fails: std::sync::atomic::AtomicBool,
    pub(super) links: Mutex<Vec<String>>,
    /// How long opening one link takes, in ms.
    pub(super) link_opens_ms: std::sync::atomic::AtomicU64,
    pub(super) calls: Mutex<Vec<(String, nectarlink_core::CallCommand)>>,
    pub(super) dialed: Mutex<Vec<String>>,
    pub(super) texts: Mutex<Vec<(Vec<String>, String)>>,
    /// The date of a text newer than the usual ones in every conversation; 0 for none.
    pub(super) newest_text: std::sync::atomic::AtomicI64,
    /// How many conversations it has, two of each date; 0 for the usual five.
    pub(super) many_conversations: std::sync::atomic::AtomicU32,
    pub(super) mms_sent: Mutex<Vec<MmsRecord>>,
    pub(super) marked_read: Mutex<Vec<String>>,
    pub(super) marked_unread: Mutex<Vec<(String, Option<String>)>>,
    pub(super) deleted: Mutex<Vec<DeleteRecord>>,
    /// Makes the phone's messages refuse a delete.
    pub(super) delete_refused: std::sync::atomic::AtomicBool,
    /// Makes reading texts for a backup fail.
    pub(super) backup_texts_fail: std::sync::atomic::AtomicBool,
    /// The part of a picture message that can't be read at first can be now.
    pub(super) backup_part_back: std::sync::atomic::AtomicBool,
    /// How many contacts a backup finds, 0 for a phone that may not read them,
    /// and how many of their vCards it asked for.
    pub(super) backup_people: std::sync::atomic::AtomicI64,
    pub(super) backup_cards_read: std::sync::atomic::AtomicUsize,
    pub(super) mirror_asks: Mutex<Vec<String>>,
    pub(super) display_asks: Mutex<Vec<DeviceId>>,
    /// The apps whose sharper icons the core asked for, one list a request.
    pub(super) icon_asks: Mutex<Vec<Vec<nectarlink_core::AppIconKey>>>,
    pub(super) mirror_reject: std::sync::atomic::AtomicBool,
    /// This PC is locked.
    pub(super) locked: std::sync::atomic::AtomicBool,
    /// Another device sees this PC's screen.
    pub(super) screen_in_use: std::sync::atomic::AtomicBool,
    pub(super) ordered_pc_mirror_control: std::sync::atomic::AtomicBool,
    pub(super) mirror_stop_pause: Mutex<Option<MirrorStopPause>>,
    /// The number of what was started last for each device and session, if it had one.
    mirror_runs: Mutex<std::collections::HashMap<(DeviceId, u32), Option<u64>>>,
    /// The new pen samples a phone sent, and how often it only repeated itself.
    pub(super) pen: Mutex<Vec<nectarlink_core::PenSample>>,
    pub(super) pen_repeats: std::sync::atomic::AtomicUsize,
    /// Drops another PC's mouse, as an app without that does.
    pub(super) refuses_pc_mouse: std::sync::atomic::AtomicBool,
    /// Says no computer can be reaching it through adb.
    pub(super) adb_off: std::sync::atomic::AtomicBool,
    pub(super) watch_offers: Mutex<Vec<String>>,
    pub(super) mic_asks: Mutex<Vec<String>>,
    pub(super) mic: Arc<TestMicSink>,
    pub(super) call_audio_asks: Mutex<Vec<String>>,
    pub(super) call_audio: Arc<TestMicSink>,
    /// What came back of a PC's test sound.
    pub(super) call_audio_test: Arc<TestEchoSink>,
    /// What a PC got of a phone's screen.
    pub(super) screen: Arc<ScreenSink>,
    pub(super) webcam_asks: Mutex<Vec<String>>,
    pub(super) webcam: Arc<TestWebcamSink>,
    /// What a phone's camera answers a PC's controls with; a refusal when none is set.
    pub(super) webcam_control_answer: Mutex<Option<nectarlink_core::WebcamControls>>,
    /// The controls a phone was asked for, and the ones a PC was told.
    pub(super) webcam_control_asks: Mutex<Vec<nectarlink_core::WebcamControl>>,
    pub(super) webcam_controls_told: Mutex<Vec<nectarlink_core::WebcamControls>>,
    camera_asks: Mutex<Vec<String>>,
    /// Photos `open_photo` finds, by ID.
    pub(super) photos: Mutex<std::collections::HashMap<String, std::path::PathBuf>>,
    /// Optional barrier `open_photo` waits on to simulate a slow platform call.
    pub(super) photo_barrier: Mutex<Option<Arc<std::sync::Barrier>>>,
    /// This phone's user chose which photos it shares, as on iOS.
    pub(super) photos_limited: std::sync::atomic::AtomicBool,
    /// How long listing the photos takes, in ms.
    pub(super) photos_slow_ms: std::sync::atomic::AtomicU64,
    /// Opening a photo can take long, as on iOS, where it may be in the cloud.
    pub(super) photos_open_slowly: std::sync::atomic::AtomicBool,
    /// The videos of Live Photos, by the photo's ID.
    pub(super) live_videos: Mutex<std::collections::HashMap<String, std::path::PathBuf>>,
    /// The photos' files that aren't needed any more.
    pub(super) photo_files_done: Mutex<Vec<std::path::PathBuf>>,
    /// Reads opened for a PC, and those that ended.
    pub(super) photo_reads: Mutex<(Vec<String>, Vec<String>)>,
    /// Why a photo that's there can't be read.
    pub(super) photo_unreadable: Mutex<Option<String>>,
    /// The formats each `open_photo` was told the PC shows.
    pub(super) photo_shows: Mutex<Vec<Vec<String>>>,
    pub(super) remote_inputs: Mutex<Vec<nectarlink_core::RemoteInput>>,
    /// Game controller updates: the state (`None` = unplug) and whether the
    /// sender waits for it (a reliable request).
    pub(super) remote_pads: Mutex<Vec<(Option<nectarlink_core::PadState>, bool)>>,
    /// What a phone held, each time it said so.
    pub(super) remote_holds: Mutex<Vec<nectarlink_core::RemoteHold>>,
    /// Answers controller updates as if the PC's driver were missing.
    pub(super) pad_driver_missing: std::sync::atomic::AtomicBool,
    /// Answers magnifier steps as if this PC couldn't zoom right now.
    pub(super) magnifier_unavailable: std::sync::atomic::AtomicBool,
    /// Optional error returned by `pointer_enter` (e.g. missing macOS Accessibility).
    pub(super) pointer_enter_error: Mutex<Option<String>>,
    /// Optional delay inside `pointer_leave`, in ms, to test leave/enter ordering.
    pub(super) pointer_leave_delay_ms: std::sync::atomic::AtomicU64,
    /// Optional barrier `pointer_where` waits on twice to simulate a slow probe.
    pub(super) pointer_where_barrier: Mutex<Option<Arc<std::sync::Barrier>>>,
    /// The call of this platform that takes long, by name: it waits here once when it's
    /// reached and once more before it goes on ([`answers_during`]).
    pub(super) held: Mutex<Option<(&'static str, Arc<std::sync::Barrier>)>>,
    /// A stand-in for the phone's Keystore (ADR 0009): what it was asked, how
    /// it answers, and what it was told to forget.
    pub(super) unlock_asks: Mutex<Vec<nectarlink_core::unlock::Ask>>,
    pub(super) unlock_answer: Mutex<FakeKeystore>,
    pub(super) unlock_forgotten: Mutex<Vec<(nectarlink_core::DeviceId, Option<String>)>>,
    pub(super) unlock_initiator: Mutex<Option<nectarlink_core::DeviceId>>,
    /// Why the PC refuses an unlock a phone asks for, whichever phone asks.
    pub(super) unlock_from_phone_refusal: Mutex<Option<nectarlink_core::unlock::FromPhoneRefusal>>,
    /// Holds the next use of the phone's key until the test lets it go.
    pub(super) unlock_pause: Mutex<Option<LinuxUnlockPause>>,
    /// How often the phone was asked to sign for a Linux PC.
    pub(super) linux_sign_asks: std::sync::atomic::AtomicUsize,
    /// A signature the phone answers with instead of a new one.
    pub(super) linux_old_signature: Mutex<Option<Vec<u8>>>,
    pub(super) linux_unlock_asks: Mutex<Vec<nectarlink_core::linux_unlock::Ask>>,
    pub(super) linux_unlock_keys: Mutex<std::collections::HashMap<(nectarlink_core::DeviceId, u32), Vec<u8>>>,
    pub(super) linux_enrollment_pause: Mutex<Option<LinuxUnlockPause>>,
    pub(super) linux_signing_pause: Mutex<Option<LinuxUnlockPause>>,
    /// How long a Linux prompt that was taken back takes to close, in ms.
    pub(super) linux_prompt_closes_ms: std::sync::atomic::AtomicU64,
    pub(super) linux_forget_pause: Mutex<Option<LinuxUnlockPause>>,
    pub(super) phone_toggles: Mutex<Vec<(String, nectarlink_core::PhoneToggleValue)>>,
    pub(super) proximity_asks: Mutex<Vec<String>>,
    pub(super) proximity_allow: std::sync::atomic::AtomicBool,
    /// How long the owner takes to answer "Allow once?", in ms.
    pub(super) proximity_answer_ms: std::sync::atomic::AtomicU64,
    pub(super) deck_presses: Mutex<Vec<String>>,
    pub(super) pc_audio_changes: Mutex<Vec<(Option<u8>, Option<bool>)>>,
    pub(super) pc_audio_by_keys: Mutex<Vec<(Option<u8>, Option<bool>)>>,
    pub(super) pc_audio_outputs: Mutex<Vec<String>>,
    /// This PC's outputs, how often they were read, what was asked of one, and
    /// when the platform was told that someone looks, or nobody (#1731).
    pub(super) pc_outputs: Mutex<Vec<nectarlink_core::PcOutput>>,
    pub(super) pc_output_reads: std::sync::atomic::AtomicU32,
    pub(super) pc_output_changes: Mutex<Vec<OutputChange>>,
    pub(super) pc_outputs_watched: Mutex<Vec<bool>>,
    pub(super) pc_backlights: Mutex<Vec<nectarlink_core::PcBacklight>>,
    pub(super) pc_backlight_reads: std::sync::atomic::AtomicU32,
    pub(super) pc_backlight_changes: Mutex<Vec<(String, u8)>>,
    pub(super) pc_backlights_watched: Mutex<Vec<bool>>,
    pub(super) tasks: Mutex<Vec<nectarlink_core::TaskNotify>>,
    pub(super) storage: Mutex<Option<nectarlink_core::FolderStorage>>,
    /// How often a folder of `storage` was read, and how long that takes, in ms.
    pub(super) storage_lists: std::sync::atomic::AtomicUsize,
    pub(super) storage_list_ms: std::sync::atomic::AtomicU64,
    /// Bytes a file read from `storage` says it has beyond what it holds, as
    /// one that shrank since would.
    pub(super) storage_missing: std::sync::atomic::AtomicU64,
    pub(super) storage_thumbs:
        Mutex<std::collections::HashMap<String, Result<Vec<u8>, nectarlink_core::StorageError>>>,
    pub(super) storage_thumb_calls: Mutex<Vec<String>>,
    pub(super) pc_radio_changes: Mutex<Vec<(Option<bool>, Option<bool>)>>,
    /// What `phone_wallpaper` reads (none when unset), and how often it's read.
    pub(super) wallpaper: Mutex<Option<nectarlink_core::Wallpaper>>,
    pub(super) wallpaper_reads: std::sync::atomic::AtomicU32,
    /// Holds the next wallpaper read until the test lets it go.
    pub(super) wallpaper_pause: Mutex<Option<MirrorStopPause>>,
    /// Another phone's view of this one's screen: whether this one is unlocked
    /// (it's locked until a test says so), the questions that went up, what ended
    /// and what the viewer sent.
    pub(super) unlocked: std::sync::atomic::AtomicBool,
    /// What an unlocked phone says of itself instead of being ready.
    pub(super) screen_look: Mutex<Option<nectarlink_core::PhoneScreenLook>>,
    pub(super) screen_asks: Mutex<Vec<(DeviceId, nectarlink_core::PhoneScreenQuestion)>>,
    /// Answers a question instead of putting it up.
    pub(super) screen_ask_fails: Mutex<Option<nectarlink_core::PhoneScreenAsk>>,
    pub(super) screen_overs: Mutex<Vec<(u64, nectarlink_core::PhoneScreenEnd)>>,
    pub(super) screen_inputs: Mutex<Vec<nectarlink_core::MirrorInput>>,
}

impl RecordingPlatform {
    fn conversations(&self) -> Vec<nectarlink_core::SmsThread> {
        (0..self.many_conversations.load(std::sync::atomic::Ordering::Relaxed))
            .map(|i| nectarlink_core::SmsThread {
                id: (1000 - i).to_string(),
                addresses: vec![format!("+15550{}", 1000 - i)],
                names: vec![],
                snippet: format!("text {i}"),
                date: 1_790_000_000_000 - i64::from(i / 2),
                unread: 0,
                fresh: Some(0),
                photo: None,
            })
            .collect()
    }

    fn hold(&self, call: &str) {
        let held = self.held.lock().unwrap().clone();
        if let Some((name, barrier)) = held
            && name == call
        {
            barrier.wait();
            barrier.wait();
        }
    }
}

impl Platform for RecordingPlatform {
    fn diag_facts(&self) -> Option<(nectarlink_core::diag::report::DeviceFacts, Vec<(String, String)>)> {
        let facts = nectarlink_core::diag::report::DeviceFacts {
            app_version: "0.1.6".into(),
            os: "Android 16 (API 36)".into(),
            hardware: vec!["Google Pixel 9".into()],
            ..Default::default()
        };
        Some((facts, vec![("battery_unrestricted".into(), "off".into())]))
    }

    fn adb_may_be_connected(&self) -> bool {
        !self.adb_off.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn start_ringing(&self) {
        self.rings.lock().unwrap().push(true);
    }
    fn stop_ringing(&self) {
        self.rings.lock().unwrap().push(false);
    }
    fn dismiss_notification(&self, key: &str) -> Result<(), NotificationError> {
        let ms = self.dismiss_ms.load(std::sync::atomic::Ordering::SeqCst);
        if ms > 0 {
            // Latency a test injects on purpose.
            std::thread::sleep(Duration::from_millis(ms));
        }
        self.dismissed.lock().unwrap().push(key.to_owned());
        Ok(())
    }
    fn run_notification_action(
        &self,
        key: &str,
        action: &str,
        reply: Option<&str>,
    ) -> Result<(), NotificationError> {
        if key == "gone" {
            return Err(NotificationError::NotFound);
        }
        self.actions.lock().unwrap().push((key.to_owned(), action.to_owned(), reply.map(str::to_owned)));
        Ok(())
    }
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        self.clipboard.lock().unwrap().push(text.to_owned());
        Ok(())
    }
    fn set_clipboard_rich(&self, text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
        self.clipboard.lock().unwrap().push(text.to_owned());
        self.clipboard_rich.lock().unwrap().push((
            text.to_owned(),
            html.map(str::to_owned),
            rtf.map(str::to_owned),
        ));
        Ok(())
    }
    fn set_clipboard_private(&self, text: &str) -> Result<(), String> {
        self.clipboard_private.lock().unwrap().push(text.to_owned());
        Ok(())
    }
    fn clear_clipboard_private(&self, text: &str) {
        self.clipboard_cleared.lock().unwrap().push(text.to_owned());
    }
    fn set_clipboard_image(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        self.images.lock().unwrap().push((mime.to_owned(), bytes.to_vec()));
        Ok(())
    }
    fn power(&self, action: PowerAction) -> Result<(), String> {
        if action == PowerAction::Lock && self.lock_fails.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("Windows didn't lock".into());
        }
        self.power.lock().unwrap().push(action);
        Ok(())
    }
    fn open_link(&self, _from: &nectarlink_core::DeviceId, url: &str) -> Result<(), String> {
        let ms = self.link_opens_ms.load(std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(ms));
        self.links.lock().unwrap().push(url.to_owned());
        Ok(())
    }
    fn task_notify(
        &self,
        _from: &nectarlink_core::DeviceId,
        task: &nectarlink_core::TaskNotify,
    ) -> Result<(), String> {
        self.tasks.lock().unwrap().push(task.clone());
        Ok(())
    }
    fn mirror_sink(
        &self,
        _peer: &nectarlink_core::DeviceId,
        session: u32,
    ) -> Option<Arc<dyn nectarlink_core::MirrorSink>> {
        self.mirror_asks.lock().unwrap().push(format!("sink {session}"));
        Some(self.screen.clone())
    }
    fn phone_offers_screen(&self, _peer: &nectarlink_core::DeviceId) {
        self.mirror_asks.lock().unwrap().push("show the phone's screen".into());
    }
    fn ordered_pc_mirror_control(&self) -> bool {
        self.ordered_pc_mirror_control.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn monitor_may_come_back(&self) -> bool {
        !self.locked.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn screen_is_anothers(&self, _peer: &nectarlink_core::DeviceId) -> bool {
        self.screen_in_use.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn mirror_requested(
        &self,
        peer: &nectarlink_core::DeviceId,
        options: &nectarlink_core::MirrorStart,
    ) -> Result<(), String> {
        if self.mirror_reject.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("consent declined".into());
        }
        self.mirror_runs.lock().unwrap().insert((*peer, options.session), options.run);
        let sound = if options.audio { " with sound" } else { "" };
        let app = options
            .app
            .as_deref()
            .map(|a| match options.app_user {
                Some(u) => format!(" {a}@{u} as {}", options.session),
                None => format!(" {a} as {}", options.session),
            })
            .unwrap_or_default();
        let watch = options.watch.as_deref().map(|p| format!(" watching {p}")).unwrap_or_default();
        let only = if options.sound_only { ", sound only" } else { "" };
        let on = options.display.map(|d| format!(" on screen {d}")).unwrap_or_default();
        let from = options.notification_key.as_deref().map(|k| format!(" from {k}")).unwrap_or_default();
        let monitor =
            options.monitor.map(|m| format!(" as a {}x{} monitor", m.width, m.height)).unwrap_or_default();
        let goes_on = if options.continue_open { " going on" } else { "" };
        // The phone's app decides about this one; it has to know that nobody asked.
        let back = if options.no_prompt && !options.sound_only && options.monitor.is_none() {
            " by itself"
        } else {
            ""
        };
        self.mirror_asks.lock().unwrap().push(format!(
            "start {}{sound}{only}{app}{watch}{on}{from}{monitor}{goes_on}{back}",
            options.max_size
        ));
        Ok(())
    }
    fn phone_screen_look(&self) -> nectarlink_core::PhoneScreenLook {
        if !self.unlocked.load(std::sync::atomic::Ordering::SeqCst) {
            return nectarlink_core::PhoneScreenLook::Locked;
        }
        self.screen_look.lock().unwrap().unwrap_or(nectarlink_core::PhoneScreenLook::Ready)
    }
    fn phone_screen_asked(
        &self,
        peer: &DeviceId,
        question: nectarlink_core::PhoneScreenQuestion,
    ) -> nectarlink_core::PhoneScreenAsk {
        if let Some(fails) = *self.screen_ask_fails.lock().unwrap() {
            return fails;
        }
        self.screen_asks.lock().unwrap().push((*peer, question));
        nectarlink_core::PhoneScreenAsk::Asking
    }
    fn phone_screen_over(&self, _peer: &DeviceId, ask: u64, why: nectarlink_core::PhoneScreenEnd) {
        self.screen_overs.lock().unwrap().push((ask, why));
    }
    fn phone_screen_input(&self, _peer: &DeviceId, input: nectarlink_core::MirrorInput) {
        self.screen_inputs.lock().unwrap().push(input);
    }
    fn mirror_windows(&self, previews: bool) -> Vec<nectarlink_core::MirrorWindow> {
        vec![nectarlink_core::MirrorWindow {
            id: "123:456:789".into(),
            title: "Sample window".into(),
            preview: if previews { vec![1, 2, 3] } else { Vec::new() },
        }]
    }
    fn mirror_displays(&self, peer: &DeviceId, want_previews: bool) -> Vec<nectarlink_core::MirrorDisplay> {
        self.display_asks.lock().unwrap().push(*peer);
        [(0, 1920, 1080, true), (1, 2560, 1440, false)]
            .map(|(id, width, height, primary)| nectarlink_core::MirrorDisplay {
                id,
                width,
                height,
                primary,
                preview: if want_previews { vec![17] } else { Vec::new() },
                number: None,
                name: None,
                is_virtual: None,
            })
            .to_vec()
    }
    fn watch_offered(
        &self,
        _from: &nectarlink_core::DeviceId,
        player: &str,
        title: Option<&str>,
        file: Option<&nectarlink_core::WatchFile>,
    ) -> Result<(), String> {
        let file = file.map(|f| format!(" [{} {} at {}]", f.name, f.size, f.position)).unwrap_or_default();
        self.watch_offers.lock().unwrap().push(format!("{player}: {}{file}", title.unwrap_or("")));
        Ok(())
    }
    fn mirror_stop_requested(&self, _peer: &nectarlink_core::DeviceId, session: u32) {
        let pause = self.mirror_stop_pause.lock().unwrap().take();
        if let Some((started, resume)) = pause {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).expect("test did not resume the mirror stop");
        }
        self.mirror_asks.lock().unwrap().push(format!("stop {session}"));
    }
    fn mirror_forbidden(&self, _peer: &nectarlink_core::DeviceId) {
        self.mirror_asks.lock().unwrap().push("forbidden".into());
    }
    fn mirror_run_stopped(&self, peer: &nectarlink_core::DeviceId, session: u32, run: u64, asked_here: bool) {
        if asked_here {
            self.mirror_asks.lock().unwrap().push(format!("their stop {session}"));
            return;
        }
        self.mirror_asks.lock().unwrap().push(format!("stop {session} up to {run}"));
        // As every app does: what it started since goes on.
        let newest = self.mirror_runs.lock().unwrap().get(&(*peer, session)).copied().flatten();
        if newest.is_none_or(|newest| newest <= run) {
            self.mirror_stop_requested(peer, session);
        }
    }
    fn mirror_keyframe_requested(&self, _peer: &nectarlink_core::DeviceId, session: u32) {
        self.mirror_asks.lock().unwrap().push(format!("keyframe {session}"));
    }
    fn mirror_open_notification(&self, _peer: &nectarlink_core::DeviceId, session: u32, key: &str) {
        self.mirror_asks.lock().unwrap().push(format!("open notification {session} {key}"));
    }
    fn mirror_resize_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        session: u32,
        width: u32,
        height: u32,
        _zoom: u32,
        dpi: Option<u32>,
    ) {
        let entry = match dpi {
            Some(dpi) => format!("resize {session} {width}x{height}@{dpi}"),
            None => format!("resize {session} {width}x{height}"),
        };
        self.mirror_asks.lock().unwrap().push(entry);
    }
    fn mirror_sound_requested(&self, _peer: &nectarlink_core::DeviceId, on: bool) {
        self.mirror_asks.lock().unwrap().push(format!("sound on={on}"));
    }
    fn mirror_volume_changed(&self, _peer: &nectarlink_core::DeviceId, level: u8) {
        self.mirror_asks.lock().unwrap().push(format!("volume {level}"));
    }
    fn mirror_power_requested(&self, _peer: &nectarlink_core::DeviceId, stay_awake: bool, screen_off: bool) {
        self.mirror_asks.lock().unwrap().push(format!("power awake={stay_awake} off={screen_off}"));
    }
    fn mirror_input(
        &self,
        _peer: &nectarlink_core::DeviceId,
        session: u32,
        input: nectarlink_core::MirrorInput,
    ) {
        self.mirror_asks.lock().unwrap().push(format!("{input:?} on {session}"));
    }
    fn takes_pc_mouse(&self) -> bool {
        !self.refuses_pc_mouse.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn mirror_mouse(&self, _peer: &nectarlink_core::DeviceId, mouse: nectarlink_core::MirrorMouse) {
        self.mirror_asks.lock().unwrap().push(format!(
            "mouse {} {} held {} wheel {} {}",
            mouse.x, mouse.y, mouse.buttons, mouse.dx, mouse.dy
        ));
    }
    fn mirror_pen(&self, _peer: &nectarlink_core::DeviceId, samples: &[nectarlink_core::PenSample]) {
        if samples.is_empty() {
            self.pen_repeats.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        self.pen.lock().unwrap().extend_from_slice(samples);
    }
    fn mic_sink(&self, _peer: &nectarlink_core::DeviceId) -> Option<Arc<dyn nectarlink_core::MicSink>> {
        Some(self.mic.clone())
    }
    fn mic_requested(&self, _peer: &nectarlink_core::DeviceId) -> Result<(), String> {
        self.mic_asks.lock().unwrap().push("start".into());
        Ok(())
    }
    fn mic_stop_requested(&self, _peer: &nectarlink_core::DeviceId) {
        self.mic_asks.lock().unwrap().push("stop".into());
    }
    fn call_audio_sink(
        &self,
        _peer: &nectarlink_core::DeviceId,
    ) -> Option<Arc<dyn nectarlink_core::MicSink>> {
        Some(self.call_audio.clone())
    }
    fn call_audio_test_sink(
        &self,
        _peer: &nectarlink_core::DeviceId,
    ) -> Option<Arc<dyn nectarlink_core::MicSink>> {
        Some(self.call_audio_test.clone())
    }
    fn call_audio_requested(&self, _peer: &nectarlink_core::DeviceId, call_id: &str) -> Result<(), String> {
        self.hold("call_audio_requested");
        self.call_audio_asks.lock().unwrap().push(format!("start {call_id}"));
        Ok(())
    }
    fn call_audio_app_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        package: Option<&str>,
        _call_id: Option<&str>,
    ) -> Result<(), String> {
        self.call_audio_asks.lock().unwrap().push(format!("app {}", package.unwrap_or_default()));
        Ok(())
    }
    fn call_audio_apps(&self, _peer: &nectarlink_core::DeviceId) -> nectarlink_core::CallAudioApps {
        self.hold("call_audio_apps");
        let app = nectarlink_core::CallAudioApp { package: "com.example.party".into(), name: "Party".into() };
        nectarlink_core::CallAudioApps { apps: vec![app] }
    }
    fn call_audio_stop_requested(&self, _peer: &nectarlink_core::DeviceId) {
        self.call_audio_asks.lock().unwrap().push("stop".into());
    }
    fn call_audio_lost(&self, _peer: &nectarlink_core::DeviceId) {
        self.call_audio_asks.lock().unwrap().push("lost".into());
    }
    fn webcam_sink(&self, _peer: &nectarlink_core::DeviceId) -> Option<Arc<dyn nectarlink_core::WebcamSink>> {
        self.webcam_asks.lock().unwrap().push("sink".into());
        Some(self.webcam.clone())
    }
    fn webcam_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        options: &nectarlink_core::WebcamStart,
    ) -> Result<(), String> {
        self.webcam_asks
            .lock()
            .unwrap()
            .push(format!("start {} {}x{} @ {}", options.camera, options.width, options.height, options.fps));
        Ok(())
    }
    fn webcam_stop_requested(&self, _peer: &nectarlink_core::DeviceId) {
        self.webcam_asks.lock().unwrap().push("stop".into());
    }
    fn webcam_keyframe_requested(&self, _peer: &nectarlink_core::DeviceId) {
        self.webcam_asks.lock().unwrap().push("keyframe".into());
    }
    fn webcam_control_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        control: &nectarlink_core::WebcamControl,
    ) -> Result<nectarlink_core::WebcamControls, nectarlink_core::WebcamControlRefusal> {
        self.webcam_control_asks.lock().unwrap().push(control.clone());
        self.webcam_control_answer
            .lock()
            .unwrap()
            .clone()
            .ok_or(nectarlink_core::WebcamControlRefusal::NotStreaming)
    }
    fn webcam_controls_reported(
        &self,
        _peer: &nectarlink_core::DeviceId,
        controls: &nectarlink_core::WebcamControls,
    ) {
        self.webcam_controls_told.lock().unwrap().push(controls.clone());
    }
    fn camera_capture_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        request: &nectarlink_core::CameraCaptureRequest,
    ) -> Result<(), String> {
        self.camera_asks.lock().unwrap().push(format!("request {} {:?}", request.request_id, request.mode));
        Ok(())
    }
    fn camera_capture_cancelled(&self, _peer: &nectarlink_core::DeviceId, request_id: &str) {
        self.camera_asks.lock().unwrap().push(format!("cancel {request_id}"));
    }
    fn pointer_enter(
        &self,
        _peer: &nectarlink_core::DeviceId,
        edge: nectarlink_core::PointerEdge,
        y: f32,
    ) -> Result<nectarlink_core::PointerScreen, String> {
        if let Some(err) = self.pointer_enter_error.lock().unwrap().clone() {
            return Err(err);
        }
        self.mirror_asks.lock().unwrap().push(format!("pointer in {edge:?} {y}"));
        Ok(nectarlink_core::PointerScreen { width: 1080, height: 2400, scale: 2.0 })
    }
    fn pointer_move(&self, _peer: &nectarlink_core::DeviceId, moved: nectarlink_core::PointerMove) {
        let nectarlink_core::PointerMove { dx, dy, buttons, wheel } = moved;
        self.mirror_asks.lock().unwrap().push(format!("pointer {dx},{dy} b{buttons} w{wheel}"));
    }
    fn pointer_where(&self, _peer: &nectarlink_core::DeviceId) -> Option<nectarlink_core::PointerAt> {
        let barrier = self.pointer_where_barrier.lock().unwrap().clone();
        if let Some(barrier) = barrier {
            barrier.wait();
            barrier.wait();
        }
        Some(nectarlink_core::PointerAt { x: 0.0, y: 600.0 })
    }
    fn pointer_leave(&self, _peer: &nectarlink_core::DeviceId) {
        let delay = self.pointer_leave_delay_ms.load(std::sync::atomic::Ordering::Relaxed);
        if delay > 0 {
            // Latency a test injects on purpose.
            std::thread::sleep(Duration::from_millis(delay));
        }
        self.mirror_asks.lock().unwrap().push("pointer out".into());
    }
    fn app_manage_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        pkg: &str,
        action: &str,
    ) -> Result<(), nectarlink_core::AppManageRefusal> {
        use nectarlink_core::AppManageRefusal;
        self.mirror_asks.lock().unwrap().push(format!("manage {action} {pkg}"));
        match pkg {
            "com.android.systemui" => Err(AppManageRefusal::Protected),
            "com.example.locked" if nectarlink_core::app_manage::needs_switch(action) => {
                Err(AppManageRefusal::SwitchOff)
            }
            "com.example.broken" => Err(AppManageRefusal::Failed("exit 1".into())),
            _ => Ok(()),
        }
    }
    fn phone_app_icons(
        &self,
        apps: &[nectarlink_core::AppIconKey],
    ) -> Result<Vec<nectarlink_core::PhoneAppIcon>, String> {
        self.icon_asks.lock().unwrap().push(apps.to_vec());
        if apps.iter().any(|a| a.pkg == "com.example.broken") {
            return Err("no package manager".into());
        }
        let icon = |pkg: &str, user_id: Option<u32>, rev: &str, side: u32| nectarlink_core::PhoneAppIcon {
            pkg: pkg.into(),
            user_id,
            rev: Some(rev.into()),
            png: Some(png_header(side)),
        };
        // One nobody asked for, which the core leaves out.
        let mut icons = vec![icon("com.example.unasked", None, "ff", 96)];
        for app in apps {
            icons.extend(match app.pkg.as_str() {
                "com.example.chat" => Some(icon(&app.pkg, app.user_id, "0a1b", 96)),
                "com.example.huge" => Some(icon(&app.pkg, app.user_id, "0c2d", 512)),
                "com.example.maps" => Some(icon(&app.pkg, app.user_id, "../0e3f", 96)),
                _ => None,
            });
        }
        Ok(icons)
    }

    fn all_phone_apps(&self) -> Result<Vec<nectarlink_core::PhoneApp>, String> {
        let app = |pkg: &str, label: &str| nectarlink_core::PhoneApp {
            pkg: pkg.into(),
            label: label.into(),
            // Sent anyway: the core leaves them out of this list.
            icon: Some(vec![1; 100]),
            icon_rev: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: false,
            removed: false,
            no_launcher: false,
        };
        Ok(vec![
            app("com.example.chat", "Chat"),
            nectarlink_core::PhoneApp { off: true, ..app("com.example.radio", "Radio") },
            nectarlink_core::PhoneApp {
                system: true,
                no_launcher: true,
                ..app("com.example.carrier", "Carrier")
            },
            nectarlink_core::PhoneApp { system: true, removed: true, ..app("com.example.bloat", "Bloat") },
            // Another profile's app: not in this list.
            nectarlink_core::PhoneApp {
                user_id: Some(10),
                profile_kind: Some("work".into()),
                ..app("com.example.mail", "Mail")
            },
        ])
    }
    fn phone_apps(&self, _with_off: bool) -> Result<Vec<nectarlink_core::PhoneApp>, String> {
        let app = |pkg: &str, label: &str, icon: usize, user_id: Option<u32>, kind: Option<&str>| {
            nectarlink_core::PhoneApp {
                pkg: pkg.into(),
                label: label.into(),
                icon: Some(vec![1; icon]),
                icon_rev: None,
                user_id,
                profile_kind: kind.map(str::to_owned),
                off: false,
                system: false,
                removed: false,
                no_launcher: false,
            }
        };
        let off = |a: nectarlink_core::PhoneApp| nectarlink_core::PhoneApp { off: true, ..a };
        // Turned-off apps whether or not they were asked for: the core sends
        // them only to a PC that asked.
        Ok(vec![
            off(app("com.example.radio", "Radio", 100, None, None)),
            // Off is for the main user's apps only: never offered.
            off(app("com.example.radio", "Radio", 100, Some(10), Some("work"))),
            app("com.example.notes", "notes", 100, None, None),
            app("com.example.chat", "Chat", 100, None, None),
            app("com.example.chat", "Chat", 100, Some(10), Some("work")),
            app("com.example.chat", "Chat", 100, Some(999), Some("clone")),
            // Duplicate (pkg, user_id): ignored.
            app("com.example.chat", "Chat dup", 100, Some(999), Some("clone")),
            // Out-of-range user_id: never offered.
            app(
                "com.example.chat",
                "Chat bad user",
                100,
                Some(nectarlink_core::MIRROR_MAX_APP_USER + 1),
                Some("clone"),
            ),
            // Not a package name: never offered.
            app("not a package", "Bad", 10, None, None),
            // Too big an icon: shown without.
            app("com.example.maps", "Maps", 9 * 1024, None, None),
        ])
    }
    fn sms_threads(&self, limit: u32) -> Result<Vec<nectarlink_core::SmsThread>, String> {
        let many = self.conversations();
        if !many.is_empty() {
            return Ok(many.into_iter().take(limit as usize).collect());
        }
        let thread = |i: u32| nectarlink_core::SmsThread {
            id: i.to_string(),
            addresses: vec![format!("+1555010{i}")],
            names: vec![],
            snippet: format!("text {i}"),
            date: 1_790_000_000_000 - i64::from(i),
            unread: i % 2,
            fresh: None,
            photo: None,
        };
        Ok((0..5).map(thread).take(limit as usize).collect())
    }
    fn sms_messages(
        &self,
        thread: &str,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<nectarlink_core::SmsMessage>, String> {
        let message = |date: i64| nectarlink_core::SmsMessage {
            id: date.to_string(),
            thread: thread.to_owned(),
            address: "+15550100".into(),
            body: format!("at {date}"),
            date,
            outgoing: date % 2 == 0,
            status: None,
            parts: vec![nectarlink_core::SmsPart { id: "p1".into(), mime: "image/jpeg".into(), size: 3 }],
            sim: None,
        };
        let late = self.newest_text.load(std::sync::atomic::Ordering::SeqCst);
        let late = (late > 0 && before.is_none_or(|b| late < b)).then_some(late);
        let older = (0..before.unwrap_or(100).min(100)).rev();
        Ok(late.into_iter().chain(older).take(limit as usize).map(message).collect())
    }
    fn sms_threads_before(
        &self,
        before: &nectarlink_core::SmsPlace,
        limit: u32,
    ) -> Result<Vec<nectarlink_core::SmsThread>, String> {
        let after = |t: &nectarlink_core::SmsThread| before.is_followed_by(t.date, &t.id);
        Ok(self.conversations().into_iter().filter(after).take(limit as usize).collect())
    }
    fn sms_threads_with(&self, people: &[String]) -> Result<Vec<nectarlink_core::SmsThread>, String> {
        Ok(self.conversations().into_iter().filter(|t| t.addresses == people).collect())
    }
    // Conversation 1's texts, as `sms_messages` gives them.
    fn sms_search(
        &self,
        text: &str,
        before: Option<&nectarlink_core::SmsPlace>,
        limit: u32,
    ) -> Result<nectarlink_core::SmsResults, String> {
        let found: Vec<_> = self
            .sms_messages("1", None, u32::MAX)?
            .into_iter()
            .filter(|m| m.body.contains(text))
            .map(|m| nectarlink_core::SmsFound {
                thread: "1".into(),
                message: format!("sms:{}", m.date),
                date: m.date,
                outgoing: m.outgoing,
                text: m.body,
            })
            .filter(|f| before.is_none_or(|b| b.is_followed_by(f.date, &f.message)))
            .take(limit as usize)
            .collect();
        let late = self.newest_text.load(std::sync::atomic::Ordering::SeqCst);
        let thread = nectarlink_core::SmsThread {
            id: "1".into(),
            addresses: vec!["+15550100".into()],
            names: vec![],
            snippet: format!("at {late}"),
            date: late.max(99),
            unread: 1,
            fresh: None,
            photo: None,
        };
        Ok(nectarlink_core::SmsResults {
            threads: found.first().map(|_| thread).into_iter().collect(),
            found,
        })
    }
    fn sms_send(&self, to: &[String], body: &str) -> Result<(), String> {
        self.texts.lock().unwrap().push((to.to_vec(), body.to_owned()));
        Ok(())
    }
    fn send_sms_with_attachments(
        &self,
        to: &[String],
        body: &str,
        attachments: &[nectarlink_core::SmsAttachment],
    ) -> Result<(), String> {
        if attachments.is_empty() {
            return self.sms_send(to, body);
        }
        self.mms_sent.lock().unwrap().push((to.to_vec(), body.to_owned(), attachments.to_vec()));
        Ok(())
    }
    fn sms_sims(&self) -> Result<nectarlink_core::CallSims, String> {
        Ok(nectarlink_core::CallSims { default: Some("1".into()), ..self.call_sims()? })
    }
    fn send_sms_on(
        &self,
        to: &[String],
        body: &str,
        _attachments: &[nectarlink_core::SmsAttachment],
        sim: &str,
    ) -> Result<(), String> {
        self.texts.lock().unwrap().push((to.to_vec(), format!("{body} on {sim}")));
        Ok(())
    }
    fn send_group_sms(
        &self,
        to: &[String],
        body: &str,
        _attachments: &[nectarlink_core::SmsAttachment],
        sim: Option<&str>,
    ) -> Result<(), String> {
        let on = sim.map(|sim| format!(" on {sim}")).unwrap_or_default();
        self.texts.lock().unwrap().push((to.to_vec(), format!("group: {body}{on}")));
        Ok(())
    }
    fn sms_mark_read(&self, thread: &str) -> Result<(), String> {
        self.marked_read.lock().unwrap().push(thread.to_owned());
        Ok(())
    }
    fn sms_mark_unread(&self, thread: &str, message: Option<&str>) -> Result<(), String> {
        self.marked_unread.lock().unwrap().push((thread.to_owned(), message.map(str::to_owned)));
        Ok(())
    }
    fn sms_delete(&self, thread: &str, messages: &[String], before: Option<i64>) -> Result<(), String> {
        if self.delete_refused.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("not allowed".into());
        }
        self.deleted.lock().unwrap().push((thread.to_owned(), messages.to_vec(), before));
        Ok(())
    }
    fn sms_part(&self, id: &str) -> Result<(String, Vec<u8>), String> {
        if id == "p1" { Ok(("image/jpeg".into(), vec![1, 2, 3])) } else { Err("gone".into()) }
    }
    // 250 texts, one picture message with a 700 KiB picture and a part that can't
    // be read, and no call log permission.
    fn backup_rows(
        &self,
        set: nectarlink_core::backup::BackupSet,
        after: i64,
        limit: u32,
    ) -> Result<Option<Vec<nectarlink_core::backup::BackupRow>>, String> {
        use nectarlink_core::backup::{BackupColumns, BackupPartRow, BackupRow, BackupSet};
        let cols = |pairs: &[(&str, String)]| -> BackupColumns {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
        };
        let rows = match set {
            BackupSet::Sms if self.backup_texts_fail.load(std::sync::atomic::Ordering::Relaxed) => {
                return Err("the messages store failed".into());
            }
            BackupSet::Sms => (1..=250i64)
                .map(|id| BackupRow {
                    id,
                    cols: cols(&[
                        ("address", "+15550100".into()),
                        ("body", format!("text {id}")),
                        ("date", (1_700_000_000_000 + id).to_string()),
                        ("type", "1".into()),
                    ]),
                    addrs: Vec::new(),
                    parts: Vec::new(),
                })
                .collect::<Vec<_>>(),
            BackupSet::Mms => vec![BackupRow {
                id: 7,
                cols: cols(&[("date", "1700000000".into()), ("msg_box", "1".into()), ("m_id", "x1".into())]),
                addrs: vec![cols(&[("address", "+15550100".into()), ("type", "137".into())])],
                parts: vec![
                    BackupPartRow {
                        id: 1,
                        cols: cols(&[("ct", "text/plain".into()), ("text", "look".into())]),
                    },
                    BackupPartRow {
                        id: 2,
                        cols: cols(&[("ct", "image/jpeg".into()), ("_data", "/p/2".into())]),
                    },
                    BackupPartRow {
                        id: 3,
                        cols: cols(&[("ct", "image/png".into()), ("_data", "/p/3".into())]),
                    },
                ],
            }],
            BackupSet::Calls => return Ok(None),
        };
        Ok(Some(rows.into_iter().filter(|r| r.id > after).take(limit as usize).collect()))
    }
    fn backup_part(&self, id: i64, offset: u64, max: u32) -> Result<(u64, Vec<u8>), String> {
        if id == 3 && self.backup_part_back.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok((4, b"\x89PNG"[(offset as usize).min(4)..].to_vec()));
        }
        if id != 2 {
            return Err("gone".into());
        }
        let picture: Vec<u8> = (0..700 * 1024u32).map(|i| (i % 251) as u8).collect();
        let start = (offset as usize).min(picture.len());
        let end = (start + max as usize).min(picture.len());
        Ok((picture.len() as u64, picture[start..end].to_vec()))
    }
    // Contacts with a 9 KiB note each; the third can't be read.
    fn backup_contacts(
        &self,
        after: i64,
        limit: u32,
        seen: Option<&str>,
    ) -> Result<Option<nectarlink_core::backup::BackupContacts>, String> {
        use nectarlink_core::backup::{BackupCard, BackupContacts};
        let people = self.backup_people.load(std::sync::atomic::Ordering::Relaxed);
        if people == 0 {
            return Ok(None);
        }
        let mark = Some(format!("mark-{people}"));
        if seen.is_some() && seen == mark.as_deref() {
            return Ok(Some(BackupContacts { same: true, mark, ..BackupContacts::default() }));
        }
        let ids: Vec<i64> = (1..=people).filter(|id| *id > after).take(limit as usize).collect();
        let cards: Vec<BackupCard> = ids
            .iter()
            .filter(|id| **id != 3)
            .map(|id| BackupCard {
                id: *id,
                card: format!("BEGIN:VCARD\r\nFN:P{id}\r\nNOTE:{}\r\nEND:VCARD\r\n", "n".repeat(9 * 1024))
                    .into_bytes(),
            })
            .collect();
        self.backup_cards_read.fetch_add(cards.len(), std::sync::atomic::Ordering::Relaxed);
        Ok(Some(BackupContacts {
            left_out: (ids.len() - cards.len()) as u32,
            cards,
            next: ids.last().copied().filter(|last| *last < people),
            mark: (after == 0).then_some(mark).flatten(),
            same: false,
        }))
    }
    fn call_command(&self, id: &str, command: nectarlink_core::CallCommand) -> Result<(), String> {
        self.calls.lock().unwrap().push((id.to_owned(), command));
        Ok(())
    }
    fn call_log(
        &self,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<nectarlink_core::CallLogEntry>, String> {
        let entry = |date: i64| nectarlink_core::CallLogEntry {
            id: format!("log:{date}"),
            number: format!("+1555010{date}"),
            name: (date % 2 == 0).then(|| format!("Caller {date}")),
            direction: match date % 4 {
                0 => "incoming",
                1 => "outgoing",
                2 => "missed",
                _ => "rejected",
            }
            .into(),
            date,
            duration: if date % 2 == 0 { 42 } else { 0 },
            // Entry 3 has an oversized photo that the core should drop.
            photo: match date {
                4 => Some(vec![0xff, 0xd8]),
                3 => Some(vec![0; 20 * 1024]),
                _ => None,
            },
        };
        let newest = before.unwrap_or(5);
        Ok((0..newest).rev().take(limit as usize).map(entry).collect())
    }
    fn call_dial(&self, number: &str) -> Result<(), String> {
        self.dialed.lock().unwrap().push(number.to_owned());
        Ok(())
    }
    fn call_sims(&self) -> Result<nectarlink_core::CallSims, String> {
        Ok(nectarlink_core::CallSims {
            sims: vec![
                nectarlink_core::CallSim { id: "1".into(), label: "SIM 1 · Airtel".into() },
                nectarlink_core::CallSim { id: "2".into(), label: "SIM 2 · Jio".into() },
            ],
            default: None,
        })
    }
    fn call_dial_on(&self, number: &str, sim: &str) -> Result<(), String> {
        self.dialed.lock().unwrap().push(format!("{number} on {sim}"));
        Ok(())
    }
    fn contacts(
        &self,
        query: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<nectarlink_core::Contact>, String> {
        use nectarlink_core::{Contact, ContactNumber};
        let all = vec![
            Contact {
                id: "c1".into(),
                name: "Sam Rivera".into(),
                numbers: vec![ContactNumber { number: "+15550100".into(), label: Some("Mobile".into()) }],
                starred: true,
                photo: Some(vec![0xff, 0xd8]),
            },
            Contact {
                id: "c2".into(),
                name: "Alex Chen".into(),
                numbers: vec![ContactNumber { number: "+15550188".into(), label: Some("Mobile".into()) }],
                starred: true,
                // Oversized photo: should be dropped by core rather than dropping the contact.
                photo: Some(vec![0; 20 * 1024]),
            },
            Contact {
                id: "c3".into(),
                name: "Jordan Patel".into(),
                numbers: vec![ContactNumber { number: "+15550155".into(), label: Some("Work".into()) }],
                starred: false,
                photo: None,
            },
            Contact {
                id: "c4".into(),
                name: "Priya Nair".into(),
                numbers: vec![ContactNumber { number: "+15550172".into(), label: None }],
                starred: false,
                photo: None,
            },
        ];
        let q = query.map(str::to_lowercase);
        Ok(all
            .into_iter()
            .filter(|c| match &q {
                None => true,
                Some(q) => {
                    c.name.to_lowercase().contains(q)
                        || c.numbers.iter().any(|n| n.number.to_lowercase().contains(q))
                }
            })
            .skip(offset as usize)
            .take(limit as usize)
            .collect())
    }
    fn open_photo(&self, id: &str, shows: &[String]) -> Result<OutgoingFile, String> {
        let barrier = self.photo_barrier.lock().unwrap().clone();
        if let Some(barrier) = barrier {
            barrier.wait();
            barrier.wait();
        }
        self.photo_shows.lock().unwrap().push(shows.to_vec());
        let path = self.photos.lock().unwrap().get(id).cloned().ok_or("gone")?;
        let mut name = path.file_name().unwrap().to_string_lossy().into_owned();
        // As a phone does: a format the PC can't show goes as a JPEG of it.
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !shows.is_empty() && !shows.contains(&ext) {
            let stem = path.file_stem().unwrap().to_string_lossy();
            name = format!("{stem}.jpg");
        }
        Ok(OutgoingFile { name, folder: None, source: FileSource::Path(path) })
    }
    fn open_photo_as_jpeg(&self, id: &str) -> Result<OutgoingFile, String> {
        // As an iPhone does: only HEIC is converted.
        let mut file = self.open_photo(id, &[])?;
        if let Some(stem) = file.name.strip_suffix(".HEIC") {
            file.name = format!("{stem}.jpg");
        }
        Ok(file)
    }
    fn open_live_video(&self, id: &str) -> Option<OutgoingFile> {
        let path = self.live_videos.lock().unwrap().get(id).cloned()?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some(OutgoingFile { name, folder: None, source: FileSource::Path(path) })
    }
    fn open_photo_to_read(&self, id: &str) -> Result<Option<OutgoingFile>, String> {
        self.photo_reads.lock().unwrap().0.push(id.to_owned());
        if let Some(reason) = self.photo_unreadable.lock().unwrap().clone() {
            return Err(reason);
        }
        Ok(self.open_photo(id, &[]).ok())
    }
    fn photo_read_over(&self, id: &str) {
        self.photo_reads.lock().unwrap().1.push(id.to_owned());
    }
    fn photos_open_slowly(&self) -> bool {
        self.photos_open_slowly.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn photo_file_done(&self, path: &std::path::Path) {
        self.photo_files_done.lock().unwrap().push(path.to_owned());
    }
    fn photos_limited(&self) -> bool {
        self.photos_limited.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn photo_albums(&self) -> Result<Vec<nectarlink_core::PhotoAlbum>, String> {
        use nectarlink_core::PhotoAlbum;
        Ok(vec![
            PhotoAlbum { id: "cam".into(), name: "Camera".into(), count: 3, cover: Some("media:4".into()) },
            PhotoAlbum {
                id: "shots".into(),
                name: "Screenshots".into(),
                count: 2,
                cover: Some("media:3".into()),
            },
        ])
    }
    fn photo_list(
        &self,
        album: Option<&str>,
        before: Option<(i64, &str)>,
        limit: u32,
    ) -> Result<Vec<nectarlink_core::PhotoItem>, String> {
        use nectarlink_core::PhotoItem;
        let ms = self.photos_slow_ms.load(std::sync::atomic::Ordering::SeqCst);
        if ms > 0 {
            // Latency a test injects on purpose.
            std::thread::sleep(Duration::from_millis(ms));
        }
        let all = vec![
            PhotoItem {
                id: "media:4".into(),
                name: "IMG_4.jpg".into(),
                date: 4_000,
                size: 100,
                width: 1920,
                height: 1080,
                duration: None,
                album: Some("cam".into()),
                edited: None,
                live: false,
            },
            PhotoItem {
                id: "media:3".into(),
                name: "Screenshot_3.png".into(),
                date: 3_000,
                size: 80,
                width: 1080,
                height: 2400,
                duration: None,
                album: Some("shots".into()),
                edited: None,
                live: false,
            },
            PhotoItem {
                id: "media:2".into(),
                name: "VID_2.mp4".into(),
                // Taken the same millisecond as media:3, across a page break.
                date: 3_000,
                size: 5_000,
                width: 1920,
                height: 1080,
                duration: Some(14),
                album: Some("cam".into()),
                edited: None,
                live: false,
            },
            PhotoItem {
                id: "media:1".into(),
                name: "IMG_1.jpg".into(),
                date: 1_000,
                size: 90,
                width: 1920,
                height: 1080,
                duration: None,
                album: Some("cam".into()),
                edited: None,
                live: false,
            },
            PhotoItem {
                id: "media:0".into(),
                name: "Screenshot_0.png".into(),
                date: 500,
                size: 70,
                width: 1080,
                height: 2400,
                duration: None,
                album: Some("shots".into()),
                edited: None,
                live: false,
            },
        ];
        Ok(all
            .into_iter()
            .filter(|i| album.is_none_or(|a| i.album.as_deref() == Some(a)))
            .filter(|i| before.is_none_or(|(date, id)| i.date < date || (i.date == date && *i.id < *id)))
            .take(limit as usize)
            .collect())
    }
    fn photo_delete(&self, ids: &[String]) -> Result<u32, String> {
        self.hold("photo_delete");
        if ids.iter().any(|id| id == "overcount") {
            return Ok(u32::MAX);
        }
        Ok(ids.iter().filter(|id| id.as_str() != "gone").count() as u32)
    }
    fn photo_thumbs(&self, ids: &[String]) -> Result<Vec<nectarlink_core::PhotoThumb>, String> {
        use nectarlink_core::PhotoThumb;
        Ok(ids
            .iter()
            .filter_map(|id| match id.as_str() {
                "media:4" | "media:3" | "media:2" | "media:1" | "media:0" => Some(PhotoThumb {
                    id: id.clone(),
                    data: tiny_jpeg(id.as_bytes().last().copied().unwrap()),
                }),
                "oversized" => Some(PhotoThumb {
                    id: id.clone(),
                    data: vec![0; nectarlink_core::PHOTO_MAX_THUMB_BYTES + 1],
                }),
                _ => None,
            })
            .collect())
    }
    fn media_command(
        &self,
        player: &str,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<(), MediaError> {
        if player == "gone" {
            return Err(MediaError::NotFound);
        }
        self.media.lock().unwrap().push((player.to_owned(), action, position));
        Ok(())
    }
    fn remote_input(
        &self,
        _peer: &nectarlink_core::DeviceId,
        input: nectarlink_core::RemoteInput,
    ) -> Result<(), String> {
        if matches!(input, nectarlink_core::RemoteInput::Magnify { .. })
            && self.magnifier_unavailable.load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(nectarlink_core::MAGNIFIER_UNAVAILABLE.into());
        }
        self.remote_inputs.lock().unwrap().push(input);
        Ok(())
    }
    fn remote_pad(
        &self,
        _peer: &nectarlink_core::DeviceId,
        pad: Option<nectarlink_core::PadState>,
        wait: bool,
    ) -> Result<(), String> {
        if self.pad_driver_missing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(nectarlink_core::PAD_DRIVER_MISSING.into());
        }
        self.remote_pads.lock().unwrap().push((pad, wait));
        Ok(())
    }
    fn remote_hold(
        &self,
        _peer: &nectarlink_core::DeviceId,
        hold: nectarlink_core::RemoteHold,
    ) -> Result<(), String> {
        self.remote_holds.lock().unwrap().push(hold);
        Ok(())
    }
    fn set_phone_toggle(&self, id: &str, value: &nectarlink_core::PhoneToggleValue) -> Result<(), String> {
        self.phone_toggles.lock().unwrap().push((id.to_owned(), value.clone()));
        Ok(())
    }
    fn phone_wallpaper(&self) -> nectarlink_core::Wallpaper {
        let pause = self.wallpaper_pause.lock().unwrap().take();
        if let Some((started, resume)) = pause {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).expect("test did not let the wallpaper read go");
        }
        self.wallpaper_reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.wallpaper
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| nectarlink_core::Wallpaper::without(nectarlink_core::wallpaper::NONE))
    }
    fn unlock_from_phone(
        &self,
        phone: nectarlink_core::DeviceId,
    ) -> Result<(), nectarlink_core::unlock::FromPhoneRefusal> {
        if let Some(refusal) = *self.unlock_from_phone_refusal.lock().unwrap() {
            return Err(refusal);
        }
        if *self.unlock_initiator.lock().unwrap() == Some(phone) {
            Ok(())
        } else {
            Err(nectarlink_core::unlock::FromPhoneRefusal::NotEnrolled)
        }
    }
    fn linux_unlock_from_phone(
        &self,
        phone: nectarlink_core::DeviceId,
    ) -> Result<(), nectarlink_core::unlock::FromPhoneRefusal> {
        self.unlock_from_phone(phone)
    }
    fn unlock_wrap(
        &self,
        _pc: &nectarlink_core::DeviceId,
        ask: &nectarlink_core::unlock::Ask,
        key: &[u8],
    ) -> Result<Vec<u8>, nectarlink_core::unlock::KeyRefusal> {
        self.unlock_asks.lock().unwrap().push(ask.clone());
        match *self.unlock_answer.lock().unwrap() {
            FakeKeystore::Declines => Err(nectarlink_core::unlock::KeyRefusal::Declined),
            FakeKeystore::Dismissed => Err(nectarlink_core::unlock::KeyRefusal::Dismissed),
            _ => Ok(std::iter::once(0xAB).chain(key.iter().map(|b| b ^ FAKE_KEYSTORE_KEY)).collect()),
        }
    }
    fn unlock_unwrap(
        &self,
        _pc: &nectarlink_core::DeviceId,
        ask: &nectarlink_core::unlock::Ask,
        wrapped: &[u8],
    ) -> Result<Vec<u8>, nectarlink_core::unlock::KeyRefusal> {
        self.unlock_asks.lock().unwrap().push(ask.clone());
        wait_for_linux_biometric(&self.unlock_pause, &nectarlink_core::linux_unlock::Attempt::new())?;
        let key: Vec<u8> = wrapped.iter().skip(1).map(|b| b ^ FAKE_KEYSTORE_KEY).collect();
        match *self.unlock_answer.lock().unwrap() {
            FakeKeystore::Works => Ok(key),
            FakeKeystore::Declines => Err(nectarlink_core::unlock::KeyRefusal::Declined),
            FakeKeystore::WrongKey => Ok(key.iter().map(|b| b ^ 1).collect()),
            FakeKeystore::KeyGone => Err(nectarlink_core::unlock::KeyRefusal::KeyGone),
            FakeKeystore::Dismissed => Err(nectarlink_core::unlock::KeyRefusal::Dismissed),
        }
    }
    fn linux_unlock_enroll(
        &self,
        pc: &nectarlink_core::DeviceId,
        ask: &nectarlink_core::linux_unlock::Ask,
        attempt: &nectarlink_core::linux_unlock::Attempt,
    ) -> Result<Vec<u8>, nectarlink_core::unlock::KeyRefusal> {
        use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};

        self.linux_unlock_asks.lock().unwrap().push(ask.clone());
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        wait_for_linux_biometric(&self.linux_enrollment_pause, attempt)?;
        self.linux_unlock_keys.lock().unwrap().insert((*pc, ask.uid), pkcs8.as_ref().to_vec());
        Ok(key.public_key().as_ref().to_vec())
    }

    fn linux_unlock_sign(
        &self,
        pc: &nectarlink_core::DeviceId,
        uid: u32,
        transcript: &[u8],
        attempt: &nectarlink_core::linux_unlock::Attempt,
    ) -> Result<Vec<u8>, nectarlink_core::unlock::KeyRefusal> {
        use nectarlink_core::unlock::KeyRefusal;
        use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};

        self.linux_sign_asks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(old) = self.linux_old_signature.lock().unwrap().take() {
            return Ok(old);
        }
        match *self.unlock_answer.lock().unwrap() {
            FakeKeystore::Declines => return Err(KeyRefusal::Declined),
            FakeKeystore::Dismissed => return Err(KeyRefusal::Dismissed),
            FakeKeystore::KeyGone => return Err(KeyRefusal::KeyGone),
            _ => {}
        }
        let keys = self.linux_unlock_keys.lock().unwrap();
        let pkcs8 = keys.get(&(*pc, uid)).ok_or(KeyRefusal::KeyGone)?;
        let rng = ring::rand::SystemRandom::new();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8, &rng).unwrap();
        let signature = key.sign(&rng, transcript).unwrap().as_ref().to_vec();
        drop(keys);
        wait_for_linux_biometric(&self.linux_signing_pause, attempt).inspect_err(|_| {
            let ms = self.linux_prompt_closes_ms.load(std::sync::atomic::Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(ms));
        })?;
        Ok(signature)
    }

    fn linux_unlock_forget(&self, pc: &nectarlink_core::DeviceId, uid: Option<u32>) {
        let pause = self.linux_forget_pause.lock().unwrap().take();
        if let Some((started, resume)) = pause {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).unwrap();
        }
        self.linux_unlock_keys.lock().unwrap().retain(|(enrolled_pc, enrolled_uid), _| {
            enrolled_pc != pc || uid.is_some_and(|u| u != *enrolled_uid)
        });
    }

    fn unlock_forget(&self, pc: &nectarlink_core::DeviceId, user: Option<&str>) {
        self.unlock_forgotten.lock().unwrap().push((*pc, user.map(str::to_owned)));
    }
    fn deck_press(&self, _from: &nectarlink_core::DeviceId, tile: &str) -> Result<(), String> {
        self.deck_presses.lock().unwrap().push(tile.to_owned());
        Ok(())
    }
    fn set_pc_audio(
        &self,
        _from: &nectarlink_core::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        self.pc_audio_changes.lock().unwrap().push((volume, muted));
        Ok(())
    }
    fn set_pc_audio_by_keys(
        &self,
        _from: &nectarlink_core::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        self.pc_audio_by_keys.lock().unwrap().push((volume, muted));
        Ok(())
    }
    fn set_pc_audio_output(&self, _from: &nectarlink_core::DeviceId, id: &str) -> Result<(), String> {
        self.pc_audio_outputs.lock().unwrap().push(id.to_owned());
        for output in self.pc_outputs.lock().unwrap().iter_mut() {
            output.is_default = output.id == id;
        }
        Ok(())
    }
    fn pc_outputs(&self) -> Vec<nectarlink_core::PcOutput> {
        self.pc_output_reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.pc_outputs.lock().unwrap().clone()
    }
    fn set_pc_output(
        &self,
        _from: &nectarlink_core::DeviceId,
        id: &str,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        self.pc_output_changes.lock().unwrap().push((id.to_owned(), volume, muted));
        let mut outputs = self.pc_outputs.lock().unwrap();
        let output = outputs.iter_mut().find(|o| o.id == id).ok_or("no such output")?;
        output.volume = volume.or(output.volume);
        output.muted = muted.or(output.muted);
        Ok(())
    }
    fn watch_pc_outputs(&self, on: bool) {
        self.pc_outputs_watched.lock().unwrap().push(on);
    }
    fn pc_backlights(&self) -> Vec<nectarlink_core::PcBacklight> {
        self.pc_backlight_reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.pc_backlights.lock().unwrap().clone()
    }
    fn set_pc_backlight(
        &self,
        _from: &nectarlink_core::DeviceId,
        id: &str,
        brightness: u8,
    ) -> Result<(), String> {
        self.pc_backlight_changes.lock().unwrap().push((id.to_owned(), brightness));
        let mut backlights = self.pc_backlights.lock().unwrap();
        backlights.iter_mut().find(|d| d.id == id).ok_or("no such screen")?.brightness = brightness;
        Ok(())
    }
    fn watch_pc_backlights(&self, on: bool) {
        self.pc_backlights_watched.lock().unwrap().push(on);
    }
    fn set_pc_radio(
        &self,
        _from: &nectarlink_core::DeviceId,
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    ) -> Result<(), String> {
        self.hold("set_pc_radio");
        self.pc_radio_changes.lock().unwrap().push((wifi, bluetooth));
        Ok(())
    }
    fn proximity_allow_once(&self, _pc: &nectarlink_core::DeviceId, _pc_name: &str, what: &str) -> bool {
        self.proximity_asks.lock().unwrap().push(what.to_owned());
        let answer_ms = self.proximity_answer_ms.load(std::sync::atomic::Ordering::SeqCst);
        // Latency a test injects on purpose: the user taking a while to answer.
        std::thread::sleep(std::time::Duration::from_millis(answer_ms));
        self.proximity_allow.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn storage_list(
        &self,
        path: &str,
    ) -> Result<Vec<nectarlink_core::StorageEntry>, nectarlink_core::StorageError> {
        self.storage_lists.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // As long as a test says the disk takes.
        let takes = self.storage_list_ms.load(std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(takes));
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        storage.list(path)
    }
    fn storage_open_read(
        &self,
        path: &str,
    ) -> Result<nectarlink_core::StorageReadFile, nectarlink_core::StorageError> {
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        let mut file = storage.open_read(path)?;
        file.size += self.storage_missing.load(std::sync::atomic::Ordering::Relaxed);
        Ok(file)
    }
    fn storage_write(
        &self,
        path: &str,
        staged: &std::path::Path,
        modified: Option<i64>,
    ) -> Result<nectarlink_core::StorageWriteDone, nectarlink_core::StorageError> {
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        storage.write(path, staged, modified)
    }
    fn storage_mkdir(&self, path: &str) -> Result<(), nectarlink_core::StorageError> {
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        storage.mkdir(path)
    }
    fn storage_rename(
        &self,
        from: &str,
        to: &str,
        replace: bool,
    ) -> Result<(), nectarlink_core::StorageError> {
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        storage.rename(from, to, replace)
    }
    fn storage_delete(&self, path: &str, confirmed: bool) -> Result<(), nectarlink_core::StorageError> {
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        storage.delete(path, confirmed)
    }
    fn storage_remove_empty_folder(&self, path: &str) -> Result<(), nectarlink_core::StorageError> {
        let guard = self.storage.lock().unwrap();
        let storage = guard.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        storage.remove_empty_folder(path)
    }
    fn storage_thumb(&self, path: &str) -> Result<Vec<u8>, nectarlink_core::StorageError> {
        self.storage_thumb_calls.lock().unwrap().push(path.to_owned());
        if let Some(res) = self.storage_thumbs.lock().unwrap().get(path).cloned() {
            return res;
        }
        Err(nectarlink_core::StorageError::NotFound)
    }
}

#[derive(Debug, Default)]
pub(super) struct ScreenSink {
    pub(super) got: Mutex<Vec<String>>,
}

impl nectarlink_core::MirrorSink for ScreenSink {
    fn config(&self, config: nectarlink_core::MirrorConfig) {
        self.got.lock().unwrap().push(format!("config {}x{}", config.width, config.height));
    }
    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        self.got.lock().unwrap().push(format!(
            "{} {time_us} {}",
            if keyframe { "key" } else { "frame" },
            data.len()
        ));
    }
    fn ended(&self) {
        self.got.lock().unwrap().push("ended".into());
    }
    fn audio_config(&self, config: nectarlink_core::MirrorAudioConfig) {
        self.got.lock().unwrap().push(format!("sound {} Hz x{}", config.rate, config.channels));
    }
    fn audio(&self, time_us: u64, data: Vec<u8>) {
        self.got.lock().unwrap().push(format!("sound {time_us} {}", data.len()));
    }
    fn audio_ended(&self) {
        self.got.lock().unwrap().push("sound ended".into());
    }
}

#[derive(Debug, Default)]
pub(super) struct TestWebcamSink {
    pub(super) got: Mutex<Vec<String>>,
}

impl nectarlink_core::WebcamSink for TestWebcamSink {
    fn config(&self, config: nectarlink_core::WebcamConfig) {
        self.got
            .lock()
            .unwrap()
            .push(format!("config {} {}x{} @ {}", config.camera, config.width, config.height, config.fps));
    }
    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        self.got.lock().unwrap().push(format!(
            "{} {time_us} {}",
            if keyframe { "key" } else { "frame" },
            data.len()
        ));
    }
    fn ended(&self) {
        self.got.lock().unwrap().push("ended".into());
    }
}

#[derive(Debug, Default)]
pub(super) struct TestMicSink {
    pub(super) got: Mutex<Vec<String>>,
}

impl nectarlink_core::MicSink for TestMicSink {
    fn config(&self, config: nectarlink_core::MirrorAudioConfig) {
        self.got.lock().unwrap().push(format!("config {} Hz x{}", config.rate, config.channels));
    }
    fn audio(&self, _time_us: u64, data: Vec<u8>) {
        self.got.lock().unwrap().push(format!("audio {}", data.len()));
    }
    fn ended(&self) {
        self.got.lock().unwrap().push("ended".into());
    }
}

/// What a PC's test sound looked like when it came back: its time and size.
#[derive(Debug, Default)]
pub(super) struct TestEchoSink {
    pub(super) got: Mutex<Vec<(u64, usize)>>,
    pub(super) configs: Mutex<usize>,
    pub(super) ended: std::sync::atomic::AtomicBool,
}

impl nectarlink_core::MicSink for TestEchoSink {
    fn config(&self, _config: nectarlink_core::MirrorAudioConfig) {
        *self.configs.lock().unwrap() += 1;
    }
    fn audio(&self, time_us: u64, data: Vec<u8>) {
        self.got.lock().unwrap().push((time_us, data.len()));
    }
    fn ended(&self) {
        self.ended.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// How the stand-in Keystore answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum FakeKeystore {
    #[default]
    Works,
    Declines,
    /// Unwraps to the wrong key (as if the PC's copy were tampered with).
    WrongKey,
    KeyGone,
    /// The prompt closed before the owner answered (the phone's system cancelled it).
    Dismissed,
}

/// The stand-in's "hardware key": wrapping is XOR with it plus a marker.
const FAKE_KEYSTORE_KEY: u8 = 0x5a;

pub(super) fn incoming_staging_roots(data_dir: &std::path::Path) -> [std::path::PathBuf; 2] {
    [data_dir.join("received").join(nectarlink_core::INCOMING_STAGING_DIR), data_dir.join("incoming")]
}

pub(super) fn no_incoming_partials_left(data_dir: &std::path::Path) -> bool {
    incoming_staging_roots(data_dir).into_iter().all(|root| match std::fs::read_dir(&root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => false,
    })
}

pub(super) struct TestDevice {
    pub(super) node: Node,
    pub(super) events: Receiver<NodeEvent>,
    pub(super) platform: Arc<RecordingPlatform>,
    pub(super) dir: TempDir,
    pub(super) name: &'static str,
}

pub(super) fn info(name: &str, kind: DeviceKind) -> DeviceInfo {
    DeviceInfo {
        name: name.into(),
        kind,
        os: if kind == DeviceKind::Phone { "android" } else { "windows" }.into(),
        os_ver: "test".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    }
}

pub(super) fn init_logging() {
    // Set RUST_LOG=nectarlink_core=debug to see what the nodes are doing.
    use tracing_subscriber::{
        EnvFilter, Layer as _, filter, layer::SubscriberExt as _, util::SubscriberInitExt as _,
    };
    let of_the_router = |meta: &tracing::Metadata<'_>| {
        meta.target() == "iroh::protocol" && *meta.level() <= tracing::Level::WARN
    };
    let router = filter::filter_fn(of_the_router).with_max_level_hint(filter::LevelFilter::WARN);
    let shown =
        tracing_subscriber::fmt::layer().with_test_writer().with_filter(EnvFilter::from_default_env());
    let _ = tracing_subscriber::registry().with(RouterWarnings.with_filter(router)).with(shown).try_init();
}

/// The warnings of iroh's router, from all tests of this run: it writes one for each
/// connection that a door turns away with an error.
struct RouterWarnings;

static ROUTER_WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for RouterWarnings {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        ROUTER_WARNINGS.lock().unwrap().push(message.0);
    }
}

/// Those about a device that isn't paired. Anyone can cause as many as they like.
pub(super) fn warnings_about_strangers() -> Vec<String> {
    let about = Error::NotPaired.to_string();
    ROUTER_WARNINGS.lock().unwrap().iter().filter(|w| w.contains(&about)).cloned().collect()
}

/// A stranger's connection to `node` with the protocol name `alpn`, until `node` ends it.
pub(super) async fn knock(node: &Node, alpn: &[u8]) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(&rand::random()))
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let id = iroh::PublicKey::from_bytes(&node.device_id().0).unwrap();
    let addrs = node.direct_addrs().await;
    let addr = addrs.iter().fold(iroh::EndpointAddr::new(id), |to, a| to.with_ip_addr(*a));
    if let Ok(conn) = with_timeout("a connection", endpoint.connect(addr, alpn)).await {
        with_timeout("turned away", conn.closed()).await;
    }
    // The router says what it has to once the door is done, a moment after that.
    tokio::time::sleep(Duration::from_millis(100)).await;
}

pub(super) async fn start_in(dir: TempDir, name: &'static str, kind: DeviceKind) -> TestDevice {
    start_in_emptied(dir, name, kind, nectarlink_core::StartEmpty::default()).await
}

/// [`start_in`] for an app that deletes `start_empty` first.
pub(super) async fn start_in_emptied(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    start_empty: nectarlink_core::StartEmpty,
) -> TestDevice {
    start_as(dir, name, info(name, kind), false, start_empty).await
}

/// A pretend iPhone: a phone whose system stops the app whenever it isn't open.
pub(super) async fn start_iphone_in(dir: TempDir) -> TestDevice {
    let info = DeviceInfo { os: "ios".into(), ..info("iPhone", DeviceKind::Phone) };
    start_as(dir, "iPhone", info, false, nectarlink_core::StartEmpty::default()).await
}

/// One whose app its system started without showing it.
pub(super) async fn start_iphone_asleep_in(dir: TempDir) -> TestDevice {
    let info = DeviceInfo { os: "ios".into(), ..info("iPhone", DeviceKind::Phone) };
    start_as(dir, "iPhone", info, true, nectarlink_core::StartEmpty::default()).await
}

async fn start_as(
    dir: TempDir,
    name: &'static str,
    info: DeviceInfo,
    asleep: bool,
    start_empty: nectarlink_core::StartEmpty,
) -> TestDevice {
    init_logging();
    let mut config = NodeConfig::new(dir.path(), info, "0.0.1-test");
    config.private_clip_lifetime = Duration::from_millis(300);
    config.lan_discovery = false;
    config.asleep = asleep;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    config.start_empty = start_empty;
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

pub(super) async fn device(name: &'static str, kind: DeviceKind) -> TestDevice {
    start_in(tempfile::tempdir().unwrap(), name, kind).await
}

/// A device that offers more than the defaults.
pub(super) async fn device_with(name: &'static str, kind: DeviceKind, offers: &[&str]) -> TestDevice {
    let dev = device(name, kind).await;
    let mut caps = vec!["media.control".to_owned()];
    caps.extend(offers.iter().map(|c| (*c).to_owned()));
    dev.node.update_power(PowerLevel::NotApplicable, caps).await;
    dev
}

/// Waits for the first event matching `pick`, failing the test on timeout.
pub(super) async fn wait_for<T>(
    dev: &mut TestDevice,
    what: &str,
    pick: impl FnMut(&NodeEvent) -> Option<T>,
) -> T {
    wait_for_within(dev, what, WAIT, pick).await
}

/// [`wait_for`] with its own time limit.
pub(super) async fn wait_for_within<T>(
    dev: &mut TestDevice,
    what: &str,
    limit: Duration,
    mut pick: impl FnMut(&NodeEvent) -> Option<T>,
) -> T {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, dev.events.recv()).await {
            Ok(Ok(event)) => {
                if let Some(found) = pick(&event) {
                    return found;
                }
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(e)) => panic!("{}: event stream ended while waiting for {what}: {e}", dev.name),
            Err(_) => panic!("{}: timed out waiting for {what}", dev.name),
        }
    }
}

pub(super) async fn wait_online(dev: &mut TestDevice, peer: nectarlink_core::DeviceId) {
    wait_for(dev, "peer online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if *device == peer => Some(()),
        _ => None,
    })
    .await
}

/// [`wait_online`] for a device just started: it dials from the start and
/// may connect before the test subscribed to its events (`start_in`
/// subscribes once `Node::start` returns), so a peer it already shows online
/// counts too. Nothing is missed: later events wait in the receiver.
pub(super) async fn wait_online_after_start(dev: &mut TestDevice, peer: nectarlink_core::DeviceId) {
    let online = dev
        .node
        .paired_devices()
        .unwrap()
        .iter()
        .any(|d| d.id == peer && matches!(d.link, LinkState::Online { .. }));
    if !online {
        wait_online(dev, peer).await;
    }
}

pub(super) async fn with_timeout<T>(what: &str, fut: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, fut).await.unwrap_or_else(|_| panic!("timed out: {what}"))
}

/// Pairs `phone` with `pc` through the QR flow and waits until both are online.
pub(super) async fn pair_qr(pc: &mut TestDevice, phone: &mut TestDevice) {
    let uri = pc.node.pairing_start_qr().await.unwrap();
    assert!(!uri.addrs.is_empty(), "pairing link should carry direct addresses");
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");

    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    wait_for(pc, "paired", |e| match e {
        NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == phone_id => Some(()),
        _ => None,
    })
    .await;
    wait_online(phone, pc_id).await;
    // One that still had an old pairing dials meanwhile, and can be online before "paired".
    wait_online_after_start(pc, phone_id).await;
}

pub(super) fn note(key: &str, app: &str, title: &str, icon: bool) -> Notification {
    Notification {
        key: key.into(),
        app: app.into(),
        app_name: "Chat".into(),
        title: Some(title.into()),
        text: Some("Are you coming?".into()),
        sub: None,
        when: 1_760_000_000_000,
        actions: vec![
            NotificationAction { id: "0".into(), title: "Reply".into(), reply: true },
            NotificationAction { id: "1".into(), title: "Mark as read".into(), reply: false },
        ],
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: icon.then(|| vec![0x89, b'P', b'N', b'G', 1, 2, 3]),
        image: None,
        live: None,
        conversation: None,
    }
}

/// A phone that mirrors notifications (notification access granted).
pub(super) async fn grant_notification_access(phone: &TestDevice) {
    phone.node.update_power(PowerLevel::Basic, vec!["notify.mirror".into(), "notify.reply".into()]).await;
}

pub(super) fn player(id: &str, title: &str, art: Option<(&str, Vec<u8>)>) -> MediaPlayer {
    MediaPlayer {
        id: id.into(),
        app: "Music".into(),
        title: Some(title.into()),
        artist: Some("Artist".into()),
        album: None,
        playing: true,
        duration: Some(200_000),
        position: Some(12_000),
        actions: vec!["play".into(), "pause".into(), "next".into(), "seek".into(), "bogus".into()],
        art_key: art.as_ref().map(|(key, _)| (*key).into()),
        art: art.map(|(_, bytes)| bytes),
    }
}

/// Deterministic, incompressible-looking test data.
pub(super) fn data(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

pub(super) fn outgoing(dir: &std::path::Path, name: &str, contents: &[u8]) -> OutgoingFile {
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    OutgoingFile { name: name.into(), folder: None, source: FileSource::Path(path) }
}

/// Waits for a transfer to reach a state matching `pick`.
pub(super) async fn wait_transfer<T>(
    dev: &mut TestDevice,
    id: &str,
    what: &str,
    mut pick: impl FnMut(&Transfer) -> Option<T>,
) -> T {
    wait_for(dev, what, |e| match e {
        NodeEvent::Transfer(t) if t.id == id => pick(t),
        _ => None,
    })
    .await
}

pub(super) fn saved(t: &Transfer) -> Option<Vec<std::path::PathBuf>> {
    match &t.state {
        TransferState::Done { saved } => Some(saved.clone()),
        TransferState::Failed(f) => panic!("transfer failed: {f:?}"),
        TransferState::Cancelled => panic!("transfer cancelled"),
        _ => None,
    }
}

/// Waits until `done` holds.
pub(super) async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub(super) async fn start_usb_device(
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
) -> TestDevice {
    start_usb_device_in(tempfile::tempdir().unwrap(), name, kind, usb_port, offers).await
}

pub(super) async fn start_usb_device_in(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
) -> TestDevice {
    start_usb_node(dir, name, kind, usb_port, offers, false).await
}

pub(super) async fn start_usb_node(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
    pin_first_path: bool,
) -> TestDevice {
    start_usb_node_with(dir, name, kind, usb_port, offers, |config| config.pin_first_path = pin_first_path)
        .await
}

/// A phone that takes `slow` to ignore a connection that didn't come through the cable.
pub(super) async fn start_busy_usb_phone(slow: Duration) -> TestDevice {
    let busy = |config: &mut NodeConfig| config.slow_to_ignore = slow;
    start_usb_node_with(tempfile::tempdir().unwrap(), "Pixel", DeviceKind::Phone, Some(0), &[], busy).await
}

/// A PC with room for `window` bytes of each stream that it hasn't read yet.
pub(super) async fn pc_with_small_window(name: &'static str, window: u32) -> TestDevice {
    let small = |config: &mut NodeConfig| {
        config.transport.stream_window = window;
        config.transport.connection_window = 2 * window;
    };
    start_usb_node_with(tempfile::tempdir().unwrap(), name, DeviceKind::Desktop, None, &[], small).await
}

async fn start_usb_node_with(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
    set: impl FnOnce(&mut NodeConfig),
) -> TestDevice {
    init_logging();
    let mut config = NodeConfig::new(dir.path(), info(name, kind), "0.0.1-test");
    set(&mut config);
    config.lan_discovery = false;
    config.away_mode = false;
    config.usb_port = usb_port;
    config.adb_server = None;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    let mut caps = vec!["media.control".to_owned()];
    caps.extend(offers.iter().map(|c| (*c).to_owned()));
    config.capabilities = caps;
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("usb test node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

/// A fresh nonce for a USB tunnel, as a PC makes one.
pub(super) fn usb_nonce() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!("{:032x}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Opens `pc`'s USB tunnel into `phone` the way it goes through adb: the phone is given
/// a fresh nonce for that PC first (adb's probe), and the PC's hello carries it.
pub(super) async fn usb_tunnel_from_adb(pc: &TestDevice, phone: &TestDevice) -> nectarlink_core::DeviceId {
    let nonce = usb_nonce();
    let answer = phone.node.allow_usb_pairing(&pc.node.device_id().to_string(), &nonce);
    assert_eq!(answer, Some(phone.node.device_id().to_string()), "the probe names the phone");
    let usb_port = phone.node.usb_port().expect("phone bound its USB listener");
    let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
    pc.node.connect_usb_tunnel(tunnel_addr, Some(&nonce)).await.expect("connect USB tunnel")
}

/// Waits up to 10 s for `check` to hold.
pub(super) async fn until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

/// The phone's verdict for `pc_id` as the PC hears it, the first matching `pick`.
pub(super) async fn pc_hears_proximity(
    pc: &mut TestDevice,
    phone_id: nectarlink_core::DeviceId,
    what: &str,
    mut pick: impl FnMut(&nectarlink_core::ProximityView) -> bool,
) -> nectarlink_core::ProximityView {
    wait_for(pc, what, |e| match e {
        NodeEvent::Proximity { device, view: Some(view) } if *device == phone_id && pick(view) => {
            Some(view.clone())
        }
        _ => None,
    })
    .await
}

/// Starts `ask`, a request from `pc` that ends in `call` of `phone`'s platform, and keeps it
/// there. Says whether the phone answers something else meanwhile, then what came of `ask`.
pub(super) async fn answers_during<T: Send + 'static>(
    pc: &TestDevice,
    phone: &TestDevice,
    call: &'static str,
    ask: impl Future<Output = T> + Send + 'static,
) -> (bool, T) {
    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.held.lock().unwrap() = Some((call, barrier.clone()));
    let asked = tokio::spawn(ask);
    let reached = barrier.clone();
    tokio::task::spawn_blocking(move || reached.wait()).await.unwrap();
    // Refused as unknown, so the answer needs nothing but the control stream.
    let other = nectarlink_protocol::Envelope::empty("not.a.message");
    let answer = pc.node.request_for_test(phone.node.device_id(), other).await;
    // Let go before anything is asserted, so its thread never hangs.
    *phone.platform.held.lock().unwrap() = None;
    tokio::task::spawn_blocking(move || barrier.wait()).await.unwrap();
    (matches!(answer, Err(Error::Unsupported)), asked.await.unwrap())
}
