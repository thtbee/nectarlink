// SPDX-License-Identifier: MPL-2.0
//! End-to-end tests: two real nodes talking over localhost.

use std::{
    future::Future,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use nectarlink_core::{
    Battery, DeviceId, DeviceInfo, DeviceKind, Direction, Error, FeatureState, FileSource, LinkState,
    MediaAction, MediaError, MediaPlayer, Node, NodeConfig, NodeEvent, Notification, NotificationAction,
    NotificationError, OutgoingFile, PairingEvent, PairingFailure, PairingUri, PlainKeyProtector, Platform,
    PowerAction, PowerLevel, Transfer, TransferFailure, TransferState,
    features::{Effort, Upgrade, UpgradeAction},
};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

const WAIT: Duration = Duration::from_secs(20);

// The opt-in chaos and soak runs (all `#[ignore]`, and built only with the
// `perf-tests` feature). This file is a crate root, so `mod` looks in tests/
// itself; the path points into tests/two_devices/. Drop the `#[path]` once
// this file becomes tests/two_devices/main.rs, where chaos.rs sits beside it.
#[cfg(feature = "perf-tests")]
#[path = "two_devices/chaos.rs"]
mod chaos;

/// Minimal valid 1x1 JPEG with a `tag` byte in a COM segment so thumbnails stay distinct.
fn tiny_jpeg(tag: u8) -> Vec<u8> {
    vec![
        0xff, 0xd8, 0xff, 0xfe, 0x00, 0x03, tag, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01,
        0x01, 0x11, 0x00, 0xff, 0xd9,
    ]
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

#[derive(Debug, Default)]
struct RecordingPlatform {
    rings: Mutex<Vec<bool>>,
    dismissed: Mutex<Vec<String>>,
    /// How long dismissing one notification takes, in ms.
    dismiss_ms: std::sync::atomic::AtomicU64,
    actions: Mutex<Vec<(String, String, Option<String>)>>,
    clipboard: Mutex<Vec<String>>,
    clipboard_private: Mutex<Vec<String>>,
    clipboard_cleared: Mutex<Vec<String>>,
    clipboard_rich: Mutex<Vec<RichClipboardRecord>>,
    images: Mutex<Vec<(String, Vec<u8>)>>,
    media: Mutex<Vec<(String, MediaAction, Option<u64>)>>,
    power: Mutex<Vec<PowerAction>>,
    /// Makes locking fail, as when Windows doesn't lock.
    lock_fails: std::sync::atomic::AtomicBool,
    links: Mutex<Vec<String>>,
    calls: Mutex<Vec<(String, nectarlink_core::CallCommand)>>,
    dialed: Mutex<Vec<String>>,
    texts: Mutex<Vec<(Vec<String>, String)>>,
    mms_sent: Mutex<Vec<MmsRecord>>,
    marked_read: Mutex<Vec<String>>,
    marked_unread: Mutex<Vec<(String, Option<String>)>>,
    deleted: Mutex<Vec<DeleteRecord>>,
    /// Makes the phone's messages refuse a delete.
    delete_refused: std::sync::atomic::AtomicBool,
    /// Makes reading texts for a backup fail.
    backup_texts_fail: std::sync::atomic::AtomicBool,
    mirror_asks: Mutex<Vec<String>>,
    display_asks: Mutex<Vec<DeviceId>>,
    mirror_reject: std::sync::atomic::AtomicBool,
    ordered_pc_mirror_control: std::sync::atomic::AtomicBool,
    mirror_stop_pause: Mutex<Option<MirrorStopPause>>,
    /// The new pen samples a phone sent, and how often it only repeated itself.
    pen: Mutex<Vec<nectarlink_core::PenSample>>,
    pen_repeats: std::sync::atomic::AtomicUsize,
    /// Says no computer can be reaching it through adb.
    adb_off: std::sync::atomic::AtomicBool,
    watch_offers: Mutex<Vec<String>>,
    mic_asks: Mutex<Vec<String>>,
    mic: Arc<TestMicSink>,
    call_audio_asks: Mutex<Vec<String>>,
    call_audio: Arc<TestMicSink>,
    /// What came back of a PC's test sound.
    call_audio_test: Arc<TestEchoSink>,
    /// What a PC got of a phone's screen.
    screen: Arc<ScreenSink>,
    webcam_asks: Mutex<Vec<String>>,
    webcam: Arc<TestWebcamSink>,
    camera_asks: Mutex<Vec<String>>,
    /// Photos `open_photo` finds, by ID.
    photos: Mutex<std::collections::HashMap<String, std::path::PathBuf>>,
    /// Optional barrier `open_photo` waits on to simulate a slow platform call.
    photo_barrier: Mutex<Option<Arc<std::sync::Barrier>>>,
    /// The formats each `open_photo` was told the PC shows.
    photo_shows: Mutex<Vec<Vec<String>>>,
    remote_inputs: Mutex<Vec<nectarlink_core::RemoteInput>>,
    /// Game controller updates: the state (`None` = unplug) and whether the
    /// sender waits for it (a reliable request).
    remote_pads: Mutex<Vec<(Option<nectarlink_core::PadState>, bool)>>,
    /// Answers controller updates as if the PC's driver were missing.
    pad_driver_missing: std::sync::atomic::AtomicBool,
    /// Answers magnifier steps as if this PC couldn't zoom right now.
    magnifier_unavailable: std::sync::atomic::AtomicBool,
    /// Optional error returned by `pointer_enter` (e.g. missing macOS Accessibility).
    pointer_enter_error: Mutex<Option<String>>,
    /// Optional delay inside `pointer_leave`, in ms, to test leave/enter ordering.
    pointer_leave_delay_ms: std::sync::atomic::AtomicU64,
    /// Optional barrier `pointer_where` waits on twice to simulate a slow probe.
    pointer_where_barrier: Mutex<Option<Arc<std::sync::Barrier>>>,
    /// A stand-in for the phone's Keystore (ADR 0009): what it was asked, how
    /// it answers, and what it was told to forget.
    unlock_asks: Mutex<Vec<nectarlink_core::unlock::Ask>>,
    unlock_answer: Mutex<FakeKeystore>,
    unlock_forgotten: Mutex<Vec<(nectarlink_core::DeviceId, Option<String>)>>,
    unlock_initiator: Mutex<Option<nectarlink_core::DeviceId>>,
    /// Why the PC refuses an unlock a phone asks for, whichever phone asks.
    unlock_from_phone_refusal: Mutex<Option<nectarlink_core::unlock::FromPhoneRefusal>>,
    linux_unlock_asks: Mutex<Vec<nectarlink_core::linux_unlock::Ask>>,
    linux_unlock_keys: Mutex<std::collections::HashMap<(nectarlink_core::DeviceId, u32), Vec<u8>>>,
    linux_enrollment_pause: Mutex<Option<LinuxUnlockPause>>,
    linux_signing_pause: Mutex<Option<LinuxUnlockPause>>,
    linux_forget_pause: Mutex<Option<LinuxUnlockPause>>,
    phone_toggles: Mutex<Vec<(String, nectarlink_core::PhoneToggleValue)>>,
    proximity_asks: Mutex<Vec<String>>,
    proximity_allow: std::sync::atomic::AtomicBool,
    /// How long the owner takes to answer "Allow once?", in ms.
    proximity_answer_ms: std::sync::atomic::AtomicU64,
    deck_presses: Mutex<Vec<String>>,
    pc_audio_changes: Mutex<Vec<(Option<u8>, Option<bool>)>>,
    pc_audio_by_keys: Mutex<Vec<(Option<u8>, Option<bool>)>>,
    pc_audio_outputs: Mutex<Vec<String>>,
    tasks: Mutex<Vec<nectarlink_core::TaskNotify>>,
    storage: Mutex<Option<nectarlink_core::FolderStorage>>,
    storage_thumbs: Mutex<std::collections::HashMap<String, Result<Vec<u8>, nectarlink_core::StorageError>>>,
    storage_thumb_calls: Mutex<Vec<String>>,
    pc_radio_changes: Mutex<Vec<(Option<bool>, Option<bool>)>>,
    /// What `phone_wallpaper` reads (none when unset), and how often it's read.
    wallpaper: Mutex<Option<nectarlink_core::Wallpaper>>,
    wallpaper_reads: std::sync::atomic::AtomicU32,
    /// Holds the next wallpaper read until the test lets it go.
    wallpaper_pause: Mutex<Option<MirrorStopPause>>,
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
    fn ordered_pc_mirror_control(&self) -> bool {
        self.ordered_pc_mirror_control.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn mirror_requested(
        &self,
        _peer: &nectarlink_core::DeviceId,
        options: &nectarlink_core::MirrorStart,
    ) -> Result<(), String> {
        if self.mirror_reject.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("consent declined".into());
        }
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
        self.mirror_asks
            .lock()
            .unwrap()
            .push(format!("start {}{sound}{only}{app}{watch}{on}{from}", options.max_size));
        Ok(())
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
    ) {
        self.mirror_asks.lock().unwrap().push(format!("resize {session} {width}x{height}"));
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
        self.call_audio_asks.lock().unwrap().push(format!("start {call_id}"));
        Ok(())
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
    fn all_phone_apps(&self) -> Result<Vec<nectarlink_core::PhoneApp>, String> {
        let app = |pkg: &str, label: &str| nectarlink_core::PhoneApp {
            pkg: pkg.into(),
            label: label.into(),
            // Sent anyway: the core leaves them out of this list.
            icon: Some(vec![1; 100]),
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
        let newest = before.unwrap_or(100);
        Ok((0..newest).rev().take(limit as usize).map(message).collect())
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
        if id != 2 {
            return Err("gone".into());
        }
        let picture: Vec<u8> = (0..700 * 1024u32).map(|i| (i % 251) as u8).collect();
        let start = (offset as usize).min(picture.len());
        let end = (start + max as usize).min(picture.len());
        Ok((picture.len() as u64, picture[start..end].to_vec()))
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

        match *self.unlock_answer.lock().unwrap() {
            FakeKeystore::Declines => return Err(KeyRefusal::Declined),
            FakeKeystore::Dismissed => return Err(KeyRefusal::Dismissed),
            _ => {}
        }
        let keys = self.linux_unlock_keys.lock().unwrap();
        let pkcs8 = keys.get(&(*pc, uid)).ok_or(KeyRefusal::KeyGone)?;
        let rng = ring::rand::SystemRandom::new();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8, &rng).unwrap();
        let signature = key.sign(&rng, transcript).unwrap().as_ref().to_vec();
        drop(keys);
        wait_for_linux_biometric(&self.linux_signing_pause, attempt)?;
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
        Ok(())
    }
    fn set_pc_radio(
        &self,
        _from: &nectarlink_core::DeviceId,
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    ) -> Result<(), String> {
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
        storage.open_read(path)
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
    fn storage_thumb(&self, path: &str) -> Result<Vec<u8>, nectarlink_core::StorageError> {
        self.storage_thumb_calls.lock().unwrap().push(path.to_owned());
        if let Some(res) = self.storage_thumbs.lock().unwrap().get(path).cloned() {
            return res;
        }
        Err(nectarlink_core::StorageError::NotFound)
    }
}

/// The phone's sound as Opus (#1043): a PC that offers mirror.audio.opus
/// decodes it, and its app gets PCM as before.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sound_sent_as_opus_plays_as_pcm() {
    use nectarlink_core::{MirrorSend, PacketKind};
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: true,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    let mut pc = device_with(
        "Desktop",
        DeviceKind::Desktop,
        &[nectarlink_core::MIRROR_LISTEN, nectarlink_core::MIRROR_AUDIO_OPUS],
    )
    .await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert!(
        phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_AUDIO_OPUS),
        "the phone sees the PC can take Opus"
    );
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();

    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_OPUS.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, format.to_cbor()),
            // 20 ms of stereo silence in Opus (CELT, fullband): 3 bytes.
            sender.send(PacketKind::Frame, 20_000, vec![0xFC, 0xFF, 0xFE]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 2).await;
    // The app gets 48 kHz stereo PCM: 960 sample frames, 3,840 bytes.
    assert_eq!(*screen.got.lock().unwrap(), ["sound 48000 Hz x2", "sound 20000 3840"]);
    pc.node.mirror_stop(phone_id, 0).await;
}

/// A PC that doesn't offer mirror.audio.opus (an older app, or a build
/// without the decoder) and gets an Opus config anyway ends the sound as a
/// format it can't play: its app hears the sound ended, and gets no format.
#[tokio::test(flavor = "multi_thread")]
async fn opus_sound_to_a_pc_that_doesnt_offer_it_ends_as_bad_format() {
    use nectarlink_core::PacketKind;
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: true,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_LISTEN]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert!(!phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_AUDIO_OPUS), "this PC doesn't take Opus");
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();

    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_OPUS.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    tokio::task::spawn_blocking(move || {
        let _ = sender.send(PacketKind::Config, 0, format.to_cbor());
        // Whether this one is still queued depends on how soon the PC ends it.
        let _ = sender.send(PacketKind::Frame, 20_000, vec![0xFC, 0xFF, 0xFE]);
    })
    .await
    .unwrap();
    let screen = pc.platform.screen.clone();
    eventually("the first packet on screen", || !screen.got.lock().unwrap().is_empty()).await;
    // Give a wrongly played packet time to show up, then check none did.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let got = screen.got.lock().unwrap().clone();
    assert_eq!(got.first().map(String::as_str), Some("sound ended"), "{got:?}");
    assert!(got.iter().all(|g| !g.starts_with("sound ") || g == "sound ended"), "{got:?}");
}

#[derive(Debug, Default)]
struct ScreenSink {
    got: Mutex<Vec<String>>,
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
struct TestWebcamSink {
    got: Mutex<Vec<String>>,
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
struct TestMicSink {
    got: Mutex<Vec<String>>,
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
struct TestEchoSink {
    got: Mutex<Vec<(u64, usize)>>,
    configs: Mutex<usize>,
    ended: std::sync::atomic::AtomicBool,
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
enum FakeKeystore {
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

fn incoming_staging_roots(data_dir: &std::path::Path) -> [std::path::PathBuf; 2] {
    [data_dir.join("received").join(nectarlink_core::INCOMING_STAGING_DIR), data_dir.join("incoming")]
}

fn incoming_part_dir(data_dir: &std::path::Path, peer: DeviceId, offer_id: &str) -> std::path::PathBuf {
    let [preferred, fallback] = incoming_staging_roots(data_dir);
    let peer_str = peer.to_string();
    let cand = preferred.join(&peer_str).join(offer_id);
    if cand.exists() {
        cand
    } else {
        let fb = fallback.join(&peer_str).join(offer_id);
        if fb.exists() { fb } else { cand }
    }
}

fn no_incoming_partials_left(data_dir: &std::path::Path) -> bool {
    incoming_staging_roots(data_dir).into_iter().all(|root| match std::fs::read_dir(&root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => false,
    })
}

struct TestDevice {
    node: Node,
    events: Receiver<NodeEvent>,
    platform: Arc<RecordingPlatform>,
    dir: TempDir,
    name: &'static str,
}

fn info(name: &str, kind: DeviceKind) -> DeviceInfo {
    DeviceInfo {
        name: name.into(),
        kind,
        os: if kind == DeviceKind::Phone { "android" } else { "windows" }.into(),
        os_ver: "test".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
    }
}

fn init_logging() {
    // Set RUST_LOG=nectarlink_core=debug to see what the nodes are doing.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

async fn start_in(dir: TempDir, name: &'static str, kind: DeviceKind) -> TestDevice {
    init_logging();
    let mut config = NodeConfig::new(dir.path(), info(name, kind), "0.0.1-test");
    config.private_clip_lifetime = Duration::from_millis(300);
    config.lan_discovery = false;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

async fn device(name: &'static str, kind: DeviceKind) -> TestDevice {
    start_in(tempfile::tempdir().unwrap(), name, kind).await
}

/// A device that offers more than the defaults.
async fn device_with(name: &'static str, kind: DeviceKind, offers: &[&str]) -> TestDevice {
    let dev = device(name, kind).await;
    let mut caps = vec!["media.control".to_owned()];
    caps.extend(offers.iter().map(|c| (*c).to_owned()));
    dev.node.update_power(PowerLevel::NotApplicable, caps).await;
    dev
}

/// Waits for the first event matching `pick`, failing the test on timeout.
async fn wait_for<T>(dev: &mut TestDevice, what: &str, mut pick: impl FnMut(&NodeEvent) -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + WAIT;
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

async fn wait_online(dev: &mut TestDevice, peer: nectarlink_core::DeviceId) {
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
async fn wait_online_after_start(dev: &mut TestDevice, peer: nectarlink_core::DeviceId) {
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

async fn with_timeout<T>(what: &str, fut: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, fut).await.unwrap_or_else(|_| panic!("timed out: {what}"))
}

/// Pairs `phone` with `pc` through the QR flow and waits until both are online.
async fn pair_qr(pc: &mut TestDevice, phone: &mut TestDevice) {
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
    wait_online(pc, phone_id).await;
}

/// A quiet healthy link pings once, to check the new session end to end,
/// and then lives on QUIC's own keepalives: no ping of its own every 15 s.
/// It stays online, and its round-trip time is known.
#[tokio::test(flavor = "multi_thread")]
async fn a_quiet_session_sends_no_pings_after_the_first() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // A real quiet window, longer than the 15 s heartbeat: a ping would have gone out by now.
    tokio::time::sleep(Duration::from_secs(21)).await;

    // Still the same live session (a count needs one), with at most one
    // more ping: a window can look empty when a keepalive arrives just
    // after the look (about RTT / 5 s of them).
    for (who, pings) in
        [("PC", pc.node.heartbeat_pings(&phone_id)), ("phone", phone.node.heartbeat_pings(&pc_id))]
    {
        assert!((1..=2).contains(&pings), "{who} sent {pings} pings in 21 s");
    }
    // And neither side saw the other go offline meanwhile.
    for (dev, peer) in [(&mut pc, phone_id), (&mut phone, pc_id)] {
        while let Ok(event) = dev.events.try_recv() {
            let went = matches!(event, NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if device == peer);
            assert!(!went, "{} saw its peer go offline", dev.name);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn qr_pairing_connects_both_devices() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;

    assert!(!pc.node.is_pairing(), "pairing mode ends after a successful pairing");
    let pc_peers = pc.node.paired_devices().unwrap();
    assert_eq!(pc_peers.len(), 1);
    assert_eq!(pc_peers[0].id, phone.node.device_id());
    assert_eq!(pc_peers[0].info.name, "Pixel");
    assert!(matches!(pc_peers[0].link, LinkState::Online { .. }));

    let phone_peers = phone.node.paired_devices().unwrap();
    assert_eq!(phone_peers.len(), 1);
    assert_eq!(phone_peers[0].info.name, "Desktop");
}

#[tokio::test(flavor = "multi_thread")]
async fn update_hints_reach_peers_now_and_on_connect() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    // Heard before the phone connects: it gets it once they're connected.
    pc.node.announce_update("stable".into(), "0.1.5".into()).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let hint = |e: &NodeEvent| match e {
        NodeEvent::UpdateHint { device, channel, version } if *device == pc_id => {
            Some((channel.clone(), version.clone()))
        }
        _ => None,
    };
    assert_eq!(wait_for(&mut phone, "stored hint", hint).await, ("stable".to_owned(), "0.1.5".to_owned()));

    // Heard while connected: sent right away. A malformed one isn't sent.
    pc.node.announce_update("beta".into(), "0.1.6".into()).await;
    pc.node.announce_update("nightly".into(), "0.1.6-nightly.3".into()).await;
    assert_eq!(
        wait_for(&mut phone, "live hint", hint).await,
        ("nightly".to_owned(), "0.1.6-nightly.3".to_owned())
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Reads `dev`'s events until `peer` is online and `expected` kinds of what
/// `peer` sends on connect have arrived, failing if any arrived first.
async fn sent_on_connect_after_online(
    dev: &mut TestDevice,
    peer: nectarlink_core::DeviceId,
    expected: usize,
    sent_on_connect: impl Fn(&NodeEvent) -> Option<&'static str>,
) {
    let name = dev.name;
    let mut online = false;
    let mut seen = std::collections::BTreeSet::new();
    with_timeout("state sent on connect", async {
        while !online || seen.len() < expected {
            match dev.events.recv().await {
                Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }) if device == peer => {
                    online = true;
                }
                Ok(event) => {
                    if let Some(what) = sent_on_connect(&event) {
                        assert!(online, "{name}: {what} came before the peer was online");
                        seen.insert(what);
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("{name}: event stream ended: {e}"),
            }
        }
    })
    .await;
}

/// What a device sends as soon as it's connected is announced after the
/// peer is online, on both sides and on every reconnect. The side that
/// registers the session second used to handle it while still registering,
/// so an app waiting for "online" first missed it.
#[tokio::test(flavor = "multi_thread")]
async fn state_sent_on_connect_comes_after_the_peer_is_online() {
    use nectarlink_core::{PC_WAKE, PcWakeInfo, PhoneToggles, TOGGLES_READ, TOGGLES_SHOW, ringer_modes};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_WAKE, TOGGLES_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[TOGGLES_READ]).await;
    pc.node.set_wake_info(PcWakeInfo { macs: vec!["00:00:5E:00:53:01".into()], broadcasts: vec![] }).await;
    pc.node.announce_update("stable".into(), "0.1.5".into()).await;
    let toggles = PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: None,
        volume: 50,
        brightness: 50,
        wifi: true,
        bluetooth: true,
        location: None,
    };
    phone.node.toggles_changed(toggles).await.unwrap();

    let uri = pc.node.pairing_start_qr().await.unwrap();
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    for round in 0..4 {
        if round > 0 {
            phone.node.set_reconnect(pc_id, false).unwrap();
            for (dev, peer) in [(&mut phone, pc_id), (&mut pc, phone_id)] {
                wait_for(dev, "peer offline", |e| match e {
                    NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => {
                        Some(())
                    }
                    _ => None,
                })
                .await;
            }
            phone.node.set_reconnect(pc_id, true).unwrap();
        }
        sent_on_connect_after_online(&mut phone, pc_id, 2, |e| match e {
            NodeEvent::WakeInfoChanged { device, .. } if *device == pc_id => Some("wake info"),
            NodeEvent::UpdateHint { device, .. } if *device == pc_id => Some("update hint"),
            _ => None,
        })
        .await;
        sent_on_connect_after_online(&mut pc, phone_id, 1, |e| match e {
            NodeEvent::PhoneToggles { device, .. } if *device == phone_id => Some("toggles"),
            _ => None,
        })
        .await;
    }
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn local_stop_clears_the_initiators_ring_state() {
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut tablet = device("Tablet", DeviceKind::Phone).await;
    pair_qr(&mut phone, &mut pc).await;
    pair_qr(&mut phone, &mut tablet).await;

    for target in [&pc, &tablet] {
        let target_id = target.node.device_id();
        phone.node.ring(target_id, true).await.unwrap();
        wait_for(&mut phone, "remote ring started", |event| match event {
            NodeEvent::RemoteRing { device, on: true } if *device == target_id => Some(()),
            _ => None,
        })
        .await;

        target.node.stop_ringing().await;
        wait_for(&mut phone, "remote ring stopped", |event| match event {
            NodeEvent::RemoteRing { device, on: false } if *device == target_id => Some(()),
            _ => None,
        })
        .await;
        assert_eq!(*target.platform.rings.lock().unwrap(), [true, false]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ring_and_battery_flow_between_devices() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring succeeds");
    with_timeout("stop ring", pc.node.ring(phone_id, false)).await.expect("stop succeeds");
    assert_eq!(*phone.platform.rings.lock().unwrap(), vec![true, false]);

    let battery = Battery {
        level: 82,
        charging: true,
        plugged: Some("usb".into()),
        full_in: Some(28),
        cell_bars: Some(4),
        cell_type: Some("5G".into()),
        wifi_bars: Some(3),
        unplug_at: None,
        plug_in_at: None,
    };
    phone.node.update_battery(battery.clone()).await;
    let received = wait_for(&mut pc, "battery", |e| match e {
        NodeEvent::Battery { device, battery } if *device == phone_id => Some(battery.clone()),
        _ => None,
    })
    .await;
    assert_eq!(received, battery);

    let mut renamed = info("Pixel 9 Pro", DeviceKind::Phone);
    renamed.accent = Some(0xFF65558F);
    renamed.screen = Some(nectarlink_core::ScreenShape {
        v: 1,
        aspect: 0.45,
        corners: Some(nectarlink_core::ScreenCorners { tl: 0.088, tr: 0.088, br: 0.088, bl: 0.088 }),
        cutouts: vec![nectarlink_core::ScreenRect { x: 0.46, y: 0.018, w: 0.08, h: 0.036 }],
        cutout_path: None,
    });
    phone.node.update_device_info(renamed.clone()).await;
    let info = wait_for(&mut pc, "rename", |e| match e {
        NodeEvent::PeerInfoChanged { device, info } if *device == phone_id && info.name == "Pixel 9 Pro" => {
            Some(info.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(info, renamed);
    let stored = &pc.node.paired_devices().unwrap()[0].info;
    assert_eq!(stored.name, "Pixel 9 Pro", "rename is persisted");
    assert_eq!(stored.screen, renamed.screen, "screen geometry is persisted");
    let _ = pc_id;
}

/// The link test (#726) measures the round trip and both directions on the
/// path in use, moves no more than its cap, and either side can run it again
/// once the first is done; an unpaired or offline device can't be tested.
#[tokio::test(flavor = "multi_thread")]
async fn link_test_measures_round_trip_and_both_directions() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let test = tokio::time::timeout(Duration::from_secs(30), pc.node.link_test(phone_id, false))
        .await
        .expect("a link test takes seconds")
        .expect("link test runs");
    assert_eq!(test.path, nectarlink_core::ConnectionPath::Lan);
    assert!(test.samples > 0 && test.samples + test.lost <= 50, "{test:?}");
    assert!(test.rtt_p50_ms > 0.0 && test.rtt_p50_ms <= test.rtt_p95_ms, "{test:?}");
    assert_eq!(test.skipped, None, "{test:?}");
    assert!(test.up_mbps.is_some_and(|m| m > 0.0), "{test:?}");
    assert!(test.down_mbps.is_some_and(|m| m > 0.0), "{test:?}");

    // The answering side is free again: the phone tests the PC too.
    let back = tokio::time::timeout(Duration::from_secs(30), phone.node.link_test(pc_id, false))
        .await
        .expect("a link test takes seconds")
        .expect("link test runs the other way");
    assert_eq!(back.skipped, None, "{back:?}");

    // Still connected afterwards: the test filled the link for a moment, nothing more.
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring after the test");

    let stranger = nectarlink_core::DeviceId([7; 32]);
    assert!(matches!(pc.node.link_test(stranger, false).await, Err(Error::Offline)));
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_pairing_secret_is_rejected() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;

    let mut uri = pc.node.pairing_start_qr().await.unwrap();
    uri.secret[0] ^= 0xFF; // as if an attacker guessed or altered the code
    let result = with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await;
    assert!(matches!(result, Err(Error::Denied)), "got {result:?}");
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
    assert!(pc.node.is_pairing(), "a single wrong attempt doesn't end pairing mode");
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_requires_pairing_mode() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;

    // A link for the right device, but the PC isn't showing a code.
    let uri = PairingUri {
        id: pc.node.device_id(),
        secret: [1; 16],
        name: "Desktop".into(),
        addrs: pc.node.direct_addrs().await,
    };
    let result = with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await;
    assert!(result.is_err(), "pairing without pairing mode must fail");
    assert!(pc.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_wrong_attempts_end_pairing_mode() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    let mut uri = pc.node.pairing_start_qr().await.unwrap();
    uri.secret[3] ^= 1;
    for _ in 0..5 {
        let _ = with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await;
    }
    wait_for(&mut pc, "pairing failure", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Rejected)) => Some(()),
        _ => None,
    })
    .await;
    assert!(!pc.node.is_pairing());
}

async fn sas_code(dev: &mut TestDevice) -> String {
    wait_for(dev, "6-digit code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { code, .. }) => Some(code.clone()),
        _ => None,
    })
    .await
}

async fn start_nearby_setup() -> (TestDevice, TestDevice, Vec<SocketAddr>) {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    // The PC shows its pairing screen; the phone picks it from the nearby list.
    pc.node.pairing_start_qr().await.unwrap();
    let addrs = pc.node.direct_addrs().await;
    phone.node.add_known_addrs(pc.node.device_id(), &addrs);
    (pc, phone, addrs)
}

#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_with_matching_codes() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });

    let (phone_code, pc_code) = (sas_code(&mut phone).await, sas_code(&mut pc).await);
    assert_eq!(phone_code, pc_code, "both screens show the same code");
    assert_eq!(phone_code.len(), 6);

    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing", task).await.unwrap().expect("pairing succeeds");

    wait_online(&mut phone, pc_id).await;
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1);
}

/// The PC's pairing screen lists the phone too, and its Pair button starts
/// the pairing from the PC's side. The phone takes it while its own pairing
/// screen is open (the app makes it accept pairing then, as a PC does).
#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_started_from_the_pc() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // Both pairing screens are open: each device accepts pairing.
    pc.node.pairing_start_qr().await.unwrap();
    phone.node.pairing_start_qr().await.unwrap();
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);

    let initiator = pc.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(phone_id).await });
    let (pc_code, phone_code) = (sas_code(&mut pc).await, sas_code(&mut phone).await);
    assert_eq!(pc_code, phone_code, "both screens show the same code");
    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing from the PC", task).await.unwrap().expect("pairing succeeds");

    wait_online(&mut pc, phone_id).await;
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1);
    assert_eq!(phone.node.paired_devices().unwrap()[0].id, pc_id);
}

/// A device that isn't accepting pairing refuses one started from the other
/// side: what the phone did before its pairing screen accepted pairing.
#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_is_refused_by_a_device_not_accepting_it() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    pc.node.pairing_start_qr().await.unwrap();
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    let result = with_timeout("refused pairing", pc.node.pairing_start_nearby(phone_id)).await;
    assert!(result.is_err(), "the phone isn't accepting pairing");
    assert!(phone.node.paired_devices().unwrap().is_empty());
    // Said as "open its pairing screen", not as a network problem (#514).
    wait_for(&mut pc, "not pairing", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::NotPairing)) => Some(()),
        NodeEvent::Pairing(PairingEvent::Failed(other)) => panic!("failed as {other:?}"),
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_fails_if_either_user_declines() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });

    sas_code(&mut phone).await;
    sas_code(&mut pc).await;
    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(false).unwrap(); // codes didn't match on the PC

    let result = with_timeout("nearby pairing", task).await.unwrap();
    assert!(matches!(result, Err(Error::Denied)), "the phone learns the PC rejected: {result:?}");
    wait_for(&mut pc, "declined", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Declined)) => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn second_nearby_pairing_is_refused_while_one_awaits_confirmation() {
    let (mut pc, mut phone_a, addrs) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let phone_b = device("Other", DeviceKind::Phone).await;
    phone_b.node.add_known_addrs(pc_id, &addrs);

    let initiator_a = phone_a.node.clone();
    let task_a = tokio::spawn(async move { initiator_a.pairing_start_nearby(pc_id).await });
    let (code_a, code_pc) = (sas_code(&mut phone_a).await, sas_code(&mut pc).await);
    assert_eq!(code_a, code_pc);

    // A second phone tries to pair while the PC is waiting for the user to
    // confirm the first phone's 6-digit code.
    let second = with_timeout("second nearby", phone_b.node.pairing_start_nearby(pc_id)).await;
    assert!(matches!(second, Err(Error::Denied)), "second ceremony is refused: {second:?}");

    // The first ceremony's decision channel is untouched and still completes.
    phone_a.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("first nearby", task_a).await.unwrap().expect("first pairing succeeds");
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert_eq!(pc.node.paired_devices().unwrap()[0].id, phone_a.node.device_id());
    assert!(phone_b.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_failed_nearby_attempts_end_pairing_mode() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    for _ in 0..5 {
        let initiator = phone.node.clone();
        let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
        sas_code(&mut phone).await;
        sas_code(&mut pc).await;
        phone.node.pairing_confirm(false).unwrap();
        let _ = with_timeout("nearby attempt", task).await.unwrap();
        wait_for(&mut pc, "attempt failed", |e| match e {
            NodeEvent::Pairing(PairingEvent::Failed(_)) => Some(()),
            _ => None,
        })
        .await;
    }
    assert!(!pc.node.is_pairing(), "pairing mode ends after 5 failed nearby attempts");
}

#[tokio::test(flavor = "multi_thread")]
async fn unpairing_is_mirrored_on_the_other_device() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    with_timeout("ring before unpair", phone.node.ring(pc_id, true)).await.unwrap();
    with_timeout("unpair", phone.node.unpair(pc_id)).await.unwrap();
    let phone_id = phone.node.device_id();
    wait_for(&mut pc, "device removed", |e| match e {
        NodeEvent::DeviceRemoved(id) if *id == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(*pc.platform.rings.lock().unwrap(), [true, false]);
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
    assert!(matches!(pc.node.ring(phone_id, true).await, Err(Error::NotPaired)));
}

#[tokio::test(flavor = "multi_thread")]
async fn qr_pairing_recovers_after_an_offline_unpair() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The phone is offline when the PC forgets it, so it cannot receive pair.revoke.
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    with_timeout("offline unpair", pc.node.unpair(phone_id)).await.unwrap();
    assert!(pc.node.paired_devices().unwrap().is_empty());

    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    assert_eq!(phone.node.device_id(), phone_id);
    let stale = phone.node.paired_devices().unwrap();
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0].id, pc_id);

    // Explicit pairing must work even with a stale pairing on the joining device.
    pair_qr(&mut pc, &mut phone).await;
    let pc_peers = pc.node.paired_devices().unwrap();
    let phone_peers = phone.node.paired_devices().unwrap();
    assert_eq!(pc_peers.len(), 1);
    assert_eq!(pc_peers[0].id, phone_id);
    assert_eq!(phone_peers.len(), 1);
    assert_eq!(phone_peers[0].id, pc_id);
    with_timeout("ring after pairing again", pc.node.ring(phone_id, true)).await.unwrap();

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Nearby pairing between two devices that were paired before (#404): once
/// after a normal unpair, and once after an unpair the PC never heard about,
/// so the PC still has the phone.
#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_works_again_after_unpairing() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Unpaired from the phone while both are online: both forget.
    with_timeout("unpair", phone.node.unpair(pc_id)).await.unwrap();
    wait_for(&mut pc, "device removed", |e| match e {
        NodeEvent::DeviceRemoved(id) if *id == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.node.paired_devices().unwrap().is_empty());

    nearby_pair(&mut pc, &mut phone).await;
    with_timeout("ring after pairing again", pc.node.ring(phone_id, true)).await.unwrap();

    // Unpaired on the phone while the PC is away: the PC keeps a stale pairing.
    pc.node.shutdown().await;
    let TestDevice { node: old_pc, dir, .. } = pc;
    drop(old_pc);
    with_timeout("offline unpair", phone.node.unpair(pc_id)).await.unwrap();
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1, "the PC still has the phone");

    nearby_pair(&mut pc, &mut phone).await;
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1);
    with_timeout("ring after the stale pairing", pc.node.ring(phone_id, true)).await.unwrap();

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The PC shows its pairing screen, the phone picks it, both confirm.
async fn nearby_pair(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.pairing_start_qr().await.unwrap();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
    let (phone_code, pc_code) = (sas_code(phone).await, sas_code(pc).await);
    assert_eq!(phone_code, pc_code);
    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing", task).await.unwrap().expect("pairing succeeds");
    wait_online(phone, pc_id).await;
    wait_online(pc, phone_id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnects_after_a_restart() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let old_ports: std::collections::BTreeSet<u16> =
        phone.node.direct_addrs().await.iter().map(SocketAddr::port).collect();
    let first_session = pc.node.session_epoch(&phone_id).expect("connected through a session");
    // The phone restarts (app update, reboot...).
    phone.node.shutdown().await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(pc.node.session_epoch(&phone_id), None, "no session while it's offline");

    let ports = |addrs: Vec<SocketAddr>| {
        addrs.iter().map(SocketAddr::port).collect::<std::collections::BTreeSet<_>>()
    };
    // A restart is a new process: the old node and its sockets are gone.
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    // The port is kept, unless something else took it in the meantime
    // (other tests run in parallel); then any free port is fine.
    let new_ports = ports(phone.node.direct_addrs().await);
    if new_ports != old_ports {
        let taken = old_ports.iter().any(|p| std::net::UdpSocket::bind(("0.0.0.0", *p)).is_err());
        assert!(taken, "the port is kept across restarts when it's free: {old_ports:?} -> {new_ports:?}");
    }
    assert_eq!(phone.node.device_id(), phone_id, "identity survives the restart");
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1, "pairing survives the restart");

    wait_online_after_start(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    with_timeout("ring after reconnect", pc.node.ring(phone_id, true)).await.expect("ring works again");
    let second_session = pc.node.session_epoch(&phone_id).expect("connected again");
    assert_ne!(second_session, first_session, "a new connection is a new session");
}

/// "Stop reconnecting" (GitHub #48): the device disconnects and stays
/// disconnected, though the other side keeps dialing, across a restart too,
/// until it's turned back on.
#[tokio::test(flavor = "multi_thread")]
async fn stop_reconnecting_keeps_a_device_disconnected_until_turned_back_on() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let offline = |dev: &TestDevice| {
        dev.node.paired_devices().unwrap().iter().all(|d| !matches!(d.link, LinkState::Online { .. }))
    };

    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut phone, "reconnect off", |e| match e {
        NodeEvent::ReconnectChanged { device, on: false } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(!phone.node.paired_devices().unwrap()[0].reconnect);
    assert!(pc.node.paired_devices().unwrap()[0].reconnect, "only the phone stopped");
    // The phone refuses before the handshake, so the PC never shows it online
    // for a moment on each try (and nothing waiting for "online" is fooled).
    let never_online = |dev: &mut TestDevice, peer: nectarlink_core::DeviceId| {
        while let Ok(event) = dev.events.try_recv() {
            if let NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } = event {
                assert_ne!(device, peer, "{} showed the refusing device online", dev.name);
            }
        }
    };
    // The PC dials again with its backoff (1 s, then 2 s), and the first dial
    // turned away tells it why. What it saw before that is the session closing
    // and any connection already under way when the switch went off (the two
    // devices dial each other just after pairing): one the phone had greeted
    // can still reach the PC.
    eventually("the PC never heard the phone turn it away", || {
        pc.node.peer_diagnostics(&phone_id).declined_by_peer
    })
    .await;
    while pc.events.try_recv().is_ok() {}
    // The phone refuses each dial from then on.
    // A window of refused dials: no event marks each one.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(offline(&pc) && offline(&phone), "still disconnected while the PC keeps dialing");
    never_online(&mut pc, phone_id);
    // The PC reached the phone each time: its Connection Doctor learns the
    // phone turned it away, and doesn't count the dials as unreachable
    // (which it would call AP isolation, #964).
    let diag = pc.node.peer_diagnostics(&phone_id);
    assert!(diag.declined_by_peer, "the PC knows the phone has reconnecting off: {diag:?}");
    assert_eq!(diag.dial_failures, 0, "answered dials aren't unreachable ones");
    assert!(!phone.node.peer_diagnostics(&pc_id).declined_by_peer, "the phone's own switch isn't a refusal");

    // Kept across a restart.
    phone.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    assert!(!phone.node.paired_devices().unwrap()[0].reconnect, "the setting survives a restart");
    // A window of dials after the restart: no event marks a refused one.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(offline(&pc) && offline(&phone), "still disconnected after the restart");
    never_online(&mut pc, phone_id);

    // Reconnect: it dials right away.
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    assert!(phone.node.paired_devices().unwrap()[0].reconnect);
    assert!(!pc.node.peer_diagnostics(&phone_id).declined_by_peer, "cleared once they connect");
    with_timeout("ring after reconnecting", pc.node.ring(phone_id, true)).await.expect("ring works again");
}

/// How many times `dev` started ringing.
fn rings_started(dev: &TestDevice) -> usize {
    dev.platform.rings.lock().unwrap().iter().filter(|on| **on).count()
}

/// The unsent half of `Node::request`'s promise: a request whose session is
/// replaced after it picked that session but before it went out is sent
/// once, on the new session, and its answer comes back from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_whose_session_is_replaced_before_it_goes_out_runs_once_on_the_new_one() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let first = pc.node.session_epoch(&phone_id).expect("connected");

    let mut hold = pc.node.hold_at("request.send");
    let ring = tokio::spawn({
        let node = pc.node.clone();
        async move { node.ring(phone_id, true).await }
    });
    with_timeout("the ring to pick its session", hold.reached()).await;

    // The phone drops the session and connects again.
    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    assert_ne!(pc.node.session_epoch(&phone_id), Some(first), "a new session");
    assert_eq!(rings_started(&phone), 0, "nothing went out on the old session");

    hold.release();
    with_timeout("the ring", ring).await.unwrap().expect("the ring went out on the new session");
    assert_eq!(rings_started(&phone), 1, "the phone rang once");
}

/// The sent half of `Node::request`'s promise: a request the peer already
/// ran, whose answer is lost with its session, fails instead of claiming
/// success, and isn't sent again on the session that comes next.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_the_peer_ran_fails_and_is_not_sent_again_when_its_answer_is_lost() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let mut hold = pc.node.hold_at("reply:ok");
    let ring = tokio::spawn({
        let node = pc.node.clone();
        async move { node.ring(phone_id, true).await }
    });
    with_timeout("the phone's answer", hold.reached()).await;
    assert_eq!(rings_started(&phone), 1, "the phone rang before it answered");

    // The session ends with the answer still on its way to the request.
    phone.node.set_reconnect(pc_id, false).unwrap();
    let result = with_timeout("the ring", ring).await.unwrap();
    assert!(matches!(result, Err(Error::Offline)), "no false success: {result:?}");
    drop(hold);
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    // A request answered on the new session: anything sent again would be ahead of it.
    with_timeout("a ring off on the new session", pc.node.ring(phone_id, false)).await.expect("answered");
    assert_eq!(rings_started(&phone), 1, "the ring wasn't sent again");
}

/// A device shutting down takes no new session. The other one dials again
/// the moment their session ends (at once when something woke it, such as a
/// sighting or a network change), and a device that let that session in
/// would show online for a moment after it went offline.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_shutting_down_takes_no_new_session() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let phone_addrs = phone.node.direct_addrs().await;

    let mut hold = phone.node.hold_at("shutdown.sessions_closed");
    let shutdown = tokio::spawn({
        let node = phone.node.clone();
        async move { node.shutdown().await }
    });
    with_timeout("the phone to close its sessions", hold.reached()).await;
    // What the phone said before: the PC dials again only after it hears the
    // session end, and not before its backoff.
    while phone.events.try_recv().is_ok() {}
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    pc.node.add_known_addrs(phone_id, &phone_addrs);
    // No event marks a refused dial. The PC dials within its 1 s backoff, or
    // at once for the wake above, so this window sees any session let in.
    // Each session a node registers says the peer's power level first; the
    // "online" after it is left out when the session already closed, and
    // the PC may find it closed before registering it at all, but the phone
    // registers every one it lets in. Ones that come and go at once can
    // overrun an event stream: a lag counts as having seen them.
    let pc_id = pc.node.device_id();
    let quiet_until = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let (seen, on) = tokio::select! {
            seen = pc.events.recv() => (seen, phone_id),
            seen = phone.events.recv() => (seen, pc_id),
            _ = tokio::time::sleep_until(quiet_until) => break,
        };
        match seen {
            Ok(
                NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }
                | NodeEvent::PeerPowerChanged { device, .. },
            ) if device == on => panic!("a new session after the phone began shutting down"),
            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                panic!("{n} events lagged: the devices kept connecting as the phone shut down")
            }
            Err(e) => panic!("event stream ended: {e}"),
            Ok(_) => {}
        }
    }

    hold.release();
    with_timeout("the phone's shutdown", shutdown).await.unwrap();
}

/// A dial whose connection comes up after the other device has already
/// connected the other way sends no hello. Greeting would make a second
/// session, and the tie-break would close one of the two with whatever was
/// on its way over it. The CLI dispatch tests hit this: a long-lived PC's
/// dial, still retrying from before, landed on each new short-lived CLI run.
#[tokio::test(flavor = "multi_thread")]
async fn a_dial_that_connects_after_the_peer_did_sends_no_hello() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    // The late dial comes from the lower ID: the tie-break keeps its
    // connection, so a hello from it replaces the session already there.
    let (mut low, high) =
        if pc.node.device_id() < phone.node.device_id() { (pc, phone) } else { (phone, pc) };
    let high_id = high.node.device_id();

    let mut hold = low.node.hold_at("dial.connected");
    low.node.set_reconnect(high_id, false).unwrap();
    wait_for(&mut low, "the other device offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == high_id => Some(()),
        _ => None,
    })
    .await;
    low.node.set_reconnect(high_id, true).unwrap();
    with_timeout("the late dial to connect", hold.reached()).await;
    // The other device dials back after its backoff, and gets in first.
    wait_online(&mut low, high_id).await;
    let epoch = low.node.session_epoch(&high_id).expect("connected");

    hold.release();
    // Nothing marks a dial dropped before its hello: a window for a second
    // session to replace the first, which takes milliseconds.
    let node = low.node.clone();
    let replaced = tokio::time::timeout(
        Duration::from_secs(2),
        wait_for(&mut low, "a second session", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }
                if *device == high_id && node.session_epoch(&high_id) != Some(epoch) =>
            {
                Some(())
            }
            _ => None,
        }),
    )
    .await;
    assert!(replaced.is_err(), "the late dial made a second session that replaced the first");
    assert_eq!(low.node.session_epoch(&high_id), Some(epoch), "the first session stays");
}

/// A cable dial from the lower ID still replaces a session the phone opened
/// another way, when the cable comes up while that session runs: the session
/// then reads as on the cable (its peer has a tunnel), but the dial goes on
/// to the same rule `register_session` applies, where the cable from the
/// lower ID wins. Dropped before its hello instead, the pair stayed on the
/// other way.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_cable_dial_from_the_lower_id_replaces_a_session_from_before_the_cable() {
    use nectarlink_core::ConnectionPath;
    // The PC opens the tunnel, and its dial wins the tie-break only as the lower ID.
    let (mut pc, mut phone) = loop {
        let phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
        let pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
        if pc.node.device_id() < phone.node.device_id() {
            break (pc, phone);
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    };
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC's dial connects and waits before its hello; the phone dials
    // back after its backoff and gets in first, over the direct path.
    let mut hold = pc.node.hold_at("dial.connected");
    pc.node.set_reconnect(phone_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    pc.node.set_reconnect(phone_id, true).unwrap();
    with_timeout("the PC's dial to connect", hold.reached()).await;
    wait_online(&mut pc, phone_id).await;
    let pc_epoch = pc.node.session_epoch(&phone_id).expect("connected");
    eventually("the phone connected", || phone.node.session_epoch(&pc_id).is_some()).await;
    let phone_epoch = phone.node.session_epoch(&pc_id).expect("connected");

    // The cable comes up under that session.
    usb_tunnel_from_adb(&pc, &phone).await;
    wait_for(&mut pc, "the session reads as on the cable", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch), "still the phone's session");

    // The PC's dial, now a cable dial, goes on.
    hold.release();
    eventually("the PC's dial replaced the phone's session on both sides", || {
        let (a, b) = (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id));
        a.is_some() && b.is_some() && a != Some(pc_epoch) && b != Some(phone_epoch)
    })
    .await;
    let replaced = (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id));
    // And it stays: nothing settles the pair back onto the other one.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!((pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id)), replaced);
    let link = pc.node.paired_devices().unwrap().into_iter().find(|d| d.id == phone_id).unwrap().link;
    assert!(matches!(link, LinkState::Online { path: ConnectionPath::Usb, .. }), "{link:?}");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Reconnect turned off and back on while the reconnect loop is just seeing
/// the session end still dials without `DEFER_DIAL`: it is a change on this
/// device whenever it lands. The loop forgets changes made while connected
/// once the session has ended, and forgot this one with them, so the higher
/// ID waited 750 ms first.
#[tokio::test(flavor = "multi_thread")]
async fn reconnect_turned_on_as_the_session_ends_dials_without_waiting() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    // Only the higher ID defers its dial.
    let (high, low) = if pc.node.device_id() > phone.node.device_id() { (pc, phone) } else { (phone, pc) };
    let (high_id, low_id) = (high.node.device_id(), low.node.device_id());
    // The higher ID's loop, started by the pairing, may still be waiting out
    // its first `DEFER_DIAL` (750 ms): it then finds the session and waits on it.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut ended = high.node.hold_at("supervisor.session_ended");
    let mut deferred = high.node.hold_at("dial.deferred");
    let mut dialed = high.node.hold_at("dial.connected");
    high.node.set_reconnect(low_id, false).unwrap();
    with_timeout("the reconnect loop to see the session end", ended.reached()).await;
    high.node.set_reconnect(low_id, true).unwrap();
    ended.release();
    let first = with_timeout("the next dial", async {
        tokio::select! {
            _ = deferred.reached() => "deferred",
            _ = dialed.reached() => "dialed",
        }
    })
    .await;
    assert_eq!(first, "dialed", "Reconnect turned on as the session ended waited DEFER_DIAL to dial");
    // Dropped, the holds let go.
    drop((deferred, dialed));
    eventually("connected again", || {
        high.node.session_epoch(&low_id).is_some() && low.node.session_epoch(&high_id).is_some()
    })
    .await;
}

/// Turning Reconnect back on dials at once, every time: `Node::set_reconnect`
/// promises "On: it dials the device right away". Only the first time in two
/// minutes does it. Turning it off ends the session, and `maintain` counts
/// that as a session that dropped too soon: it waits out the backoff and
/// doubles it (1, 2, 4, 8 s...). The wake Reconnect sends may cut that wait
/// short only once per `WAKE_BACKOFF_RESET_COOLDOWN` (120 s), a limit meant
/// for network and LAN wakes. So each Reconnect after the first waits for a
/// backoff to run out, on this device or the other one, whose backoff grows
/// the same way.
#[tokio::test(flavor = "multi_thread")]
async fn reconnect_turned_back_on_dials_at_once_every_time() {
    const ROUNDS: u32 = 8;
    // A dial and handshake between two in-process devices take tens of ms,
    // and a change on this device skips `DEFER_DIAL`. Today the eight rounds
    // take tens of seconds.
    const AT_ONCE: Duration = Duration::from_secs(1);
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let sessions = |pc: &TestDevice, phone: &TestDevice| {
        (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id))
    };

    let mut took = Vec::new();
    for round in 1..=ROUNDS {
        let before = sessions(&pc, &phone);
        assert!(before.0.is_some() && before.1.is_some(), "round {round}: connected to start with");
        pc.node.set_reconnect(phone_id, false).unwrap();
        eventually("the session ended on both", || sessions(&pc, &phone) == (None, None)).await;
        pc.node.set_reconnect(phone_id, true).unwrap();
        let started = tokio::time::Instant::now();
        // Longer than `WAIT`: a wait for the 120 s backoff fails below, not here.
        loop {
            let (a, b) = sessions(&pc, &phone);
            if a.is_some() && b.is_some() && a != before.0 && b != before.1 {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "round {round}: no new session in 60 s");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        took.push(started.elapsed());
    }
    println!("Reconnect to a new session, by round: {took:?}");
    let total: Duration = took.iter().sum();
    assert!(
        total < AT_ONCE * ROUNDS,
        "{ROUNDS} Reconnects took {total:?} in all, not at once each: {took:?}"
    );
}

/// Asks `to` to stop ringing until it answers: the first request that gets
/// through. Returns how long that took.
async fn first_answer(from: &TestDevice, to: nectarlink_core::DeviceId) -> Duration {
    let started = tokio::time::Instant::now();
    loop {
        if from.node.ring(to, false).await.is_ok() {
            return started.elapsed();
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{} never reached the other device", from.name);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Median, lowest and highest, in milliseconds.
fn spread(times: &[Duration]) -> String {
    let mut ms: Vec<u128> = times.iter().map(Duration::as_millis).collect();
    ms.sort_unstable();
    let median =
        if ms.len() % 2 == 1 { ms[ms.len() / 2] } else { (ms[ms.len() / 2 - 1] + ms[ms.len() / 2]) / 2 };
    format!("median {median} ms, range {}..{} ms, runs {ms:?}", ms[0], ms[ms.len() - 1])
}

/// H13 (P-RECON): how long after an event the first request gets through,
/// over loopback. Not a check: run it by name with `--ignored --nocapture`
/// and read what it prints. `NECTARLINK_RECONNECT_CYCLES` sets the cycles
/// per case (5 by default).
///
/// One device stays up and asks; the other has the event:
/// - path change: the network changed under a live session
///   ([`Node::network_changed`]);
/// - drop and return: the session goes, the device is unreachable for 2 s,
///   then wakes its reconnect loop (as a network coming back does, here
///   through "Reconnect" after "Stop reconnecting");
/// - restart: the app stops, stays down 2 s, and starts again.
///
/// Each case runs with the device that has the event holding the higher ID
/// and then the lower, as the reconnect loop treats the two differently.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measurement: prints reconnect times"]
async fn reconnect_times() {
    const DOWN: Duration = Duration::from_secs(2);
    let cycles: usize =
        std::env::var("NECTARLINK_RECONNECT_CYCLES").ok().and_then(|n| n.parse().ok()).unwrap_or(5);
    for back_higher in [true, false] {
        let mut pc = device("Desktop", DeviceKind::Desktop).await;
        let mut phone = device("Pixel", DeviceKind::Phone).await;
        pair_qr(&mut pc, &mut phone).await;
        let (mut stay, (mut back, back_kind)) =
            if (phone.node.device_id() > pc.node.device_id()) == back_higher {
                (pc, (phone, DeviceKind::Phone))
            } else {
                (phone, (pc, DeviceKind::Desktop))
            };
        let (stay_id, back_id) = (stay.node.device_id(), back.node.device_id());
        let (mut path, mut dropped, mut restart) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..cycles {
            back.node.network_changed().await;
            path.push(first_answer(&stay, back_id).await);

            back.node.set_reconnect(stay_id, false).unwrap();
            wait_for(&mut stay, "the other device offline", |e| match e {
                NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == back_id => {
                    Some(())
                }
                _ => None,
            })
            .await;
            tokio::time::sleep(DOWN).await;
            back.node.set_reconnect(stay_id, true).unwrap();
            dropped.push(first_answer(&stay, back_id).await);

            back.node.shutdown().await;
            let TestDevice { node, dir, name, .. } = back;
            drop(node);
            tokio::time::sleep(DOWN).await;
            let started = tokio::time::Instant::now();
            back = start_in(dir, name, back_kind).await;
            first_answer(&stay, back_id).await;
            // From the start of the app, which includes opening its node.
            restart.push(started.elapsed());
        }
        let who = if back_higher { "higher" } else { "lower" };
        println!("[H13] event on the {who} ID, path change: {}", spread(&path));
        println!("[H13] event on the {who} ID, drop and return: {}", spread(&dropped));
        println!("[H13] event on the {who} ID, restart: {}", spread(&restart));
    }
}

/// USB only is a switch on the phone: its open LAN session closes, the PC's
/// dials are refused and never show it online, and turning it off lets the
/// PC reconnect.
#[tokio::test(flavor = "multi_thread")]
async fn usb_only_closes_a_lan_session_refuses_new_ones_and_lets_the_pc_back_when_turned_off() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let offline = |dev: &TestDevice| {
        dev.node.paired_devices().unwrap().iter().all(|d| !matches!(d.link, LinkState::Online { .. }))
    };
    let never_online = |dev: &mut TestDevice, peer: nectarlink_core::DeviceId| {
        while let Ok(event) = dev.events.try_recv() {
            if let NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } = event {
                assert_ne!(device, peer, "{} showed the USB only phone online over the LAN", dev.name);
            }
        }
    };

    // The open session closes.
    phone.node.set_usb_only(true);
    assert!(phone.node.usb_only());
    for (dev, peer) in [(&mut phone, pc_id), (&mut pc, phone_id)] {
        wait_for(dev, "the LAN session closing", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
            _ => None,
        })
        .await;
    }

    // The PC dials again with its backoff (1 s, then 2 s); the phone refuses.
    // A window of refused dials: no event marks each one.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(offline(&pc) && offline(&phone), "still disconnected while USB only is on");
    never_online(&mut pc, phone_id);
    never_online(&mut phone, pc_id);

    // Off again: the PC gets back in.
    phone.node.set_usb_only(false);
    assert!(!phone.node.usb_only());
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    // Both sides dial once USB only is off, so the first session can be the
    // duplicate that closes right after it comes up. The one that stays takes
    // over without the link going offline, so no new "online" comes: try the
    // ring again for a moment instead of waiting for one.
    with_timeout("ring after USB only is off", async {
        loop {
            match pc.node.ring(phone_id, true).await {
                Err(Error::Offline) => tokio::time::sleep(Duration::from_millis(200)).await,
                result => break result,
            }
        }
    })
    .await
    .expect("ring works again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_stopped_and_started_again_in_the_same_process_reconnects() {
    // With its background connection off, the phone app stops the node when it goes to the
    // background and starts a new one when it's opened, in the same process, while the old
    // handle may still be around. Stopping has to let go of everything a new node binds.
    let usb_base = loop {
        let base = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let Some(last) = base.checked_add(nectarlink_core::USB_PORT_COUNT) else { continue };
        if (base..=last).all(|p| std::net::TcpListener::bind(("127.0.0.1", p)).is_ok()) {
            break base;
        }
    };
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(usb_base), &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let usb_port = phone.node.usb_port().expect("the USB listener is up");

    for round in 0..3 {
        phone.node.shutdown().await;
        wait_for(&mut pc, "the phone goes offline", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => {
                Some(())
            }
            _ => None,
        })
        .await;
        assert!(phone.node.paired_devices().is_ok(), "a stopped node still answers what it stores");
        assert!(matches!(phone.node.ring(pc_id, true).await, Err(Error::Offline)), "and has no connections");

        let TestDevice { node: stopped, dir, .. } = phone;
        phone = start_usb_device_in(dir, "Pixel", DeviceKind::Phone, Some(usb_base), &[]).await;
        drop(stopped);
        assert_eq!(phone.node.device_id(), phone_id, "round {round}: same identity");
        assert_eq!(phone.node.usb_port(), Some(usb_port), "round {round}: the USB port was let go");

        wait_online_after_start(&mut phone, pc_id).await;
        wait_online(&mut pc, phone_id).await;
        with_timeout("ring after starting again", pc.node.ring(phone_id, round % 2 == 0))
            .await
            .expect("connected again");
    }
}

/// Input and capture failures reach the viewer with their session and code.
#[tokio::test(flavor = "multi_thread")]
async fn mirror_notices_reach_the_viewer_on_both_platforms() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::MIRROR_CAPTURE, nectarlink_core::MIRROR_VIEW],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("notice", phone.node.mirror_notice(pc_id, 2, nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED))
        .await
        .unwrap();
    let (device, session, code) = wait_for(&mut pc, "the notice", |e| match e {
        NodeEvent::MirrorNotice { device, session, code } => Some((*device, *session, code.clone())),
        _ => None,
    })
    .await;
    assert_eq!((device, session, code.as_str()), (phone_id, 2, nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED));

    with_timeout(
        "PC capture failure",
        pc.node.mirror_notice(
            phone_id,
            nectarlink_core::MIRROR_SCREEN,
            nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED,
        ),
    )
    .await
    .unwrap();
    let (device, session, code) = wait_for(&mut phone, "the notice", |e| match e {
        NodeEvent::MirrorNotice { device, session, code } => Some((*device, *session, code.clone())),
        _ => None,
    })
    .await;
    assert_eq!(
        (device, session, code.as_str()),
        (pc_id, nectarlink_core::MIRROR_SCREEN, nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED)
    );
}

/// Each packet is reported back to the sender, and well past what a device
/// from before reports reads (64 bytes): the stream carries on.
#[tokio::test(flavor = "multi_thread")]
async fn a_video_stream_outlasts_its_reports() {
    use nectarlink_core::{MirrorSend, PacketKind};

    let pc_offers = [nectarlink_core::MIRROR_VIEW];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &pc_offers).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let options = nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    with_timeout("start", pc.node.mirror_start(phone_id, options)).await.unwrap();
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1280,
        height: 720,
        session: 0,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || {
        assert_eq!(sender.send(PacketKind::Config, 0, config.to_cbor()), MirrorSend::Queued);
        assert_eq!(sender.send(PacketKind::Keyframe, 0, vec![0; 2_000]), MirrorSend::Queued);
    })
    .await
    .unwrap();
    wait_for(&mut pc, "showing", |e| matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())).await;

    let screen = pc.platform.screen.clone();
    let packets = 300u64;
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || {
        for time in 1..=packets {
            while sender.send(PacketKind::Frame, time, vec![0; 500]) != MirrorSend::Queued {
                assert!(!sender.is_closed(), "the stream ended at {time}");
                sender.send(PacketKind::Keyframe, time, vec![0; 500]);
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    })
    .await
    .unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    let last = format!("frame {packets} 500");
    while !screen.got.lock().unwrap().contains(&last) && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(screen.got.lock().unwrap().contains(&last), "the last frame arrives");
    assert!(!stream.is_closed());
    assert_eq!(stream.link_rate(), None, "a clear link never makes it wait");
}

#[tokio::test(flavor = "multi_thread")]
async fn mirror_open_waits_for_a_connection_that_is_coming_back() {
    let pc_offers = [nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_LISTEN];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &pc_offers).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    // The PC drops off right after asking for the screen.
    pc.node.shutdown().await;
    wait_for(&mut phone, "pc offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    // If it stays away, opening gives up after a while instead of hanging.
    let started = std::time::Instant::now();
    let gone = with_timeout("open while away", phone.node.mirror_open(pc_id)).await;
    assert!(matches!(gone, Err(Error::Offline)), "{:?}", gone.err());
    assert!(started.elapsed() >= Duration::from_secs(5), "waits for the PC first");

    // If it comes back meanwhile, the stream opens on the new connection.
    let TestDevice { node: old_pc, dir, .. } = pc;
    drop(old_pc);
    let (opened, _pc) =
        tokio::join!(with_timeout("open while reconnecting", phone.node.mirror_open(pc_id)), async {
            // The PC comes back while the phone is already waiting for it.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
            let mut caps = vec!["media.control".to_owned()];
            caps.extend(pc_offers.iter().map(|c| (*c).to_owned()));
            pc.node.update_power(PowerLevel::NotApplicable, caps).await;
            pc
        });
    assert!(opened.is_ok(), "opens once the PC is back: {:?}", opened.err());
}

/// Waits for a capability matrix of `peer` whose `feature` is in a state
/// matching `want`.
async fn wait_feature(
    dev: &mut TestDevice,
    peer: nectarlink_core::DeviceId,
    feature: &str,
    want: impl Fn(&FeatureState) -> bool,
) -> FeatureState {
    wait_for(dev, feature, |e| match e {
        NodeEvent::Capabilities(m) if m.device == peer => m.state(feature).filter(|s| want(s)),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn capabilities_follow_power_and_toggles() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Right after connecting, the PC knows what the phone offers.
    let matrix = pc.node.capabilities(phone_id).unwrap();
    assert_eq!(matrix.state("device.find_phone"), Some(FeatureState::Available));
    let elevated =
        Upgrade { action: UpgradeAction::RaisePower(PowerLevel::Elevated), effort: Effort::Minutes(2) };
    assert_eq!(matrix.state("clipboard.auto_phone_to_pc"), Some(FeatureState::Locked { upgrade: elevated }));
    // Both devices compute the same matrix for the pair, except that what the
    // phone has to allow for this PC is the phone's own switch on the phone.
    // Whether the PC has heard what the phone allows yet is a race here.
    let as_on_phone = |state: FeatureState| match state {
        FeatureState::Locked { upgrade: Upgrade { action: UpgradeAction::AllowOnPhone(toggle), effort } } => {
            FeatureState::Locked {
                upgrade: Upgrade { action: UpgradeAction::EnableDeviceToggle(toggle), effort },
            }
        }
        other => other,
    };
    let from_pc: std::collections::BTreeMap<_, _> =
        matrix.features.iter().map(|(feature, state)| (*feature, as_on_phone(*state))).collect();
    assert_eq!(phone.node.capabilities(pc_id).unwrap().features, from_pc);

    // The phone is raised to Elevated and now offers automatic clipboard.
    phone.node.update_power(PowerLevel::Elevated, vec!["clip.read.auto".into(), "clip.write".into()]).await;
    wait_feature(&mut pc, phone_id, "clipboard.auto_phone_to_pc", |s| *s == FeatureState::Available).await;

    // The PC user turns clipboard off for this phone.
    pc.node.set_device_toggle(phone_id, "clipboard", false).unwrap();
    let state =
        wait_feature(&mut pc, phone_id, "clipboard.pc_to_phone", |s| *s != FeatureState::Available).await;
    assert_eq!(
        state,
        FeatureState::Locked {
            upgrade: Upgrade {
                action: UpgradeAction::EnableDeviceToggle("clipboard"),
                effort: Effort::Instant
            }
        }
    );
    let toggles = pc.node.device_toggles(phone_id).unwrap();
    assert!(toggles.contains(&("clipboard", false)) && toggles.contains(&("photos", true)));
    assert!(matches!(pc.node.set_device_toggle(phone_id, "no-such-toggle", true), Err(Error::Unsupported)));

    // What the phone offered is remembered while it's offline.
    phone.node.shutdown().await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();
    let matrix = pc.node.capabilities(phone_id).unwrap();
    assert_eq!(matrix.state("clipboard.auto_phone_to_pc"), Some(FeatureState::Available));
}

fn note(key: &str, app: &str, title: &str, icon: bool) -> Notification {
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
        icon: icon.then(|| vec![0x89, b'P', b'N', b'G', 1, 2, 3]),
        image: None,
        live: None,
        conversation: None,
    }
}

/// A phone that mirrors notifications (notification access granted).
async fn grant_notification_access(phone: &TestDevice) {
    phone.node.update_power(PowerLevel::Basic, vec!["notify.mirror".into(), "notify.reply".into()]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_mirror_to_the_pc_and_actions_reach_the_phone() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    // The listener connects: everything showing goes over as a snapshot,
    // with each app's icon once.
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", true), note("b", "com.chat", "Alex", true)])
        .await;
    let items = wait_for(&mut pc, "snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => Some(items.clone()),
        _ => None,
    })
    .await;
    assert_eq!(items.len(), 2);
    assert_eq!(items.iter().filter(|n| n.icon.is_some()).count(), 1, "one icon per app and session");

    // A new one: the PC already has this app's icon.
    phone.node.notification_posted(note("c", "com.chat", "Kim", true)).await;
    let posted = wait_for(&mut pc, "posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            Some(notification.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(posted.key, "c");
    assert_eq!(posted.title.as_deref(), Some("Kim"));
    assert_eq!(posted.icon, None);

    phone.node.notification_removed("a".into()).await;
    let removed = wait_for(&mut pc, "removed", |e| match e {
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id => Some(key.clone()),
        _ => None,
    })
    .await;
    assert_eq!(removed, "a");

    // The PC dismisses one and replies to another.
    with_timeout("dismiss", pc.node.dismiss_notification(phone_id, "b".into())).await.expect("dismissed");
    with_timeout(
        "reply",
        pc.node.run_notification_action(phone_id, "c".into(), "0".into(), Some("Yes!".into())),
    )
    .await
    .expect("replied");
    assert_eq!(*phone.platform.dismissed.lock().unwrap(), vec!["b".to_owned()]);
    assert_eq!(*phone.platform.actions.lock().unwrap(), vec![("c".into(), "0".into(), Some("Yes!".into()))]);

    let gone =
        with_timeout("gone", pc.node.run_notification_action(phone_id, "gone".into(), "1".into(), None))
            .await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
}

/// A progress notification posted again and again with the same picture: the
/// phone sends the picture once, and the PC still shows it with every update.
#[tokio::test(flavor = "multi_thread")]
async fn updates_with_the_same_picture_keep_it_on_the_pc() {
    // A 256 x 256 JPEG as far as the size check reads it.
    fn jpeg(fill: u8) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x01, 0x00, 0x01, 0x00, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(20_000, fill);
        bytes
    }
    async fn next_post(pc: &mut TestDevice, phone: nectarlink_core::DeviceId, text: &str) -> Notification {
        wait_for(pc, text, |e| match e {
            NodeEvent::NotificationPosted { device, notification }
                if *device == phone && notification.text.as_deref() == Some(text) =>
            {
                Some(notification.clone())
            }
            _ => None,
        })
        .await
    }

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;
    eventually("the phone knows the PC keeps pictures", || {
        phone.node.peer_offers(pc_id, nectarlink_core::NOTIFY_SAME_PICTURES)
    })
    .await;

    let mut upload = note("up", "com.cloud", "Uploading", false);
    upload.silent = true;
    upload.image = Some(jpeg(1));
    for text in ["10%", "50%", "90%"] {
        upload.text = Some(text.into());
        phone.node.notification_posted(upload.clone()).await;
        let posted = next_post(&mut pc, phone_id, text).await;
        assert!(posted.image == upload.image, "{text}: the PC still has the picture");
    }

    // A new picture comes in full.
    upload.image = Some(jpeg(2));
    upload.text = Some("Done".into());
    phone.node.notification_posted(upload.clone()).await;
    assert!(next_post(&mut pc, phone_id, "Done").await.image == upload.image);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clearing_a_long_list_at_once_dismisses_every_notification_on_the_phone() {
    // #1209: Clear all sent one request per notification, all at once, and
    // the phone turned most of them away as too many at once.
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    // Slow enough that requests sent together would all be running together.
    phone.platform.dismiss_ms.store(20, std::sync::atomic::Ordering::SeqCst);

    let mut all = tokio::task::JoinSet::new();
    for i in 0..100 {
        let node = pc.node.clone();
        all.spawn(async move { node.dismiss_notification(phone_id, format!("n{i}")).await });
    }
    with_timeout("clear all", async {
        while let Some(done) = all.join_next().await {
            done.expect("task").expect("every dismissal is taken");
        }
    })
    .await;
    let mut dismissed = phone.platform.dismissed.lock().unwrap().clone();
    dismissed.sort();
    let mut wanted: Vec<String> = (0..100).map(|i| format!("n{i}")).collect();
    wanted.sort();
    assert_eq!(dismissed, wanted);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_pc_gets_no_notifications_and_catches_up_afterwards() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", false)]).await;
    wait_for(&mut pc, "first snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            Some(())
        }
        _ => None,
    })
    .await;

    pc.node.hold_notifications(true).await;
    // A round trip after the hold, so the phone has it before posting.
    with_timeout("ping", pc.node.run_notification_action(phone_id, "a".into(), "1".into(), None)).await.ok();
    phone.node.notification_posted(note("b", "com.chat", "Alex", false)).await;
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", false), note("b", "com.chat", "Alex", false)])
        .await;

    pc.node.hold_notifications(false).await;
    // Lists from before the hold may still be waiting here (they repeat), so wait for
    // the one with both. Nothing posted while held got through ahead of it.
    wait_for(&mut pc, "catch-up", |e| match e {
        NodeEvent::NotificationPosted { device, .. } if *device == phone_id => {
            panic!("a notification came through while held")
        }
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_clears_a_notification_the_pc_forwarded() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // The phone shows the PC's notifications.
    phone.node.update_power(PowerLevel::Basic, vec!["notify.show".into()]).await;
    eventually("phone shows notifications", || pc.node.peer_offers(phone_id, "notify.show")).await;
    // The PC forwards its own notification; it offers no notification actions.
    pc.node.notification_posted(note("pc:win:1:1", "pc.windows", "Rule ran", false)).await;
    wait_for(&mut phone, "the PC's notification", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == pc_id => {
            (notification.key == "pc:win:1:1").then_some(())
        }
        NodeEvent::NotificationsReset { device, items } if *device == pc_id => {
            items.iter().any(|n| n.key == "pc:win:1:1").then_some(())
        }
        _ => None,
    })
    .await;
    // Cleared on the phone: the PC hears of it, so it can take it out of its list.
    with_timeout("dismiss", phone.node.dismiss_notification(pc_id, "pc:win:1:1".into()))
        .await
        .expect("a dismiss needs no notify.reply");
    assert_eq!(*pc.platform.dismissed.lock().unwrap(), vec!["pc:win:1:1".to_owned()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_hidden_on_the_pc_keep_their_notifications_on_the_phone() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    phone
        .node
        .notifications_reset(vec![note("a", "com.chat", "Sam", false), note("b", "com.secret", "Pin", false)])
        .await;
    wait_for(&mut pc, "both", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(())
        }
        _ => None,
    })
    .await;

    // Hidden on the PC: the phone sends that app's notifications no more, and
    // the PC's list loses the one it had.
    pc.node.set_hidden_notification_apps(vec!["com.secret".into()]).await;
    wait_for(&mut pc, "without the hidden app", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            assert_eq!(items[0].app, "com.chat");
            Some(())
        }
        _ => None,
    })
    .await;
    phone.node.notification_posted(note("c", "com.secret", "Code", false)).await;
    phone.node.notification_removed("b".into()).await;
    phone.node.notification_posted(note("d", "com.chat", "Alex", false)).await;
    wait_for(&mut pc, "the shown app's post", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            assert_ne!(notification.app, "com.secret", "a hidden app's notification left the phone");
            (notification.key == "d").then_some(())
        }
        // A key names its app: a hidden app's removal stays on the phone too.
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id => {
            assert_ne!(key, "b", "a hidden app's removal left the phone");
            None
        }
        _ => None,
    })
    .await;

    // Kept by the phone across a restart: nothing of the hidden app goes over
    // when it reconnects and sends what it shows.
    phone.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    grant_notification_access(&phone).await;
    wait_online_after_start(&mut phone, pc.node.device_id()).await;
    phone
        .node
        .notifications_reset(vec![
            note("e", "com.secret", "Code", false),
            note("f", "com.chat", "Kim", false),
        ])
        .await;
    wait_for(&mut pc, "after the restart", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => {
            assert!(
                items.iter().all(|n| n.app != "com.secret"),
                "a hidden app's notification left the phone"
            );
            items.iter().any(|n| n.key == "f").then_some(())
        }
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            assert_ne!(notification.app, "com.secret", "a hidden app's notification left the phone");
            None
        }
        _ => None,
    })
    .await;

    // Shown again: its notifications come back.
    pc.node.set_hidden_notification_apps(Vec::new()).await;
    wait_for(&mut pc, "the app shown again", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => {
            items.iter().any(|n| n.key == "e").then_some(())
        }
        _ => None,
    })
    .await;
}

fn chat_notes(dev: &TestDevice, peer: nectarlink_core::DeviceId) -> Vec<(bool, String)> {
    let page = dev
        .node
        .timeline_page(&nectarlink_core::TimelineQuery {
            kind: Some(nectarlink_core::TimelineKind::Message),
            device: Some(peer),
            ..nectarlink_core::TimelineQuery::default()
        })
        .unwrap();
    page.entries.into_iter().map(|e| (e.incoming, e.detail)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_between_two_devices_sends_edits_and_deletes_notes() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let id = with_timeout("send", phone.node.send_chat(pc_id, "on my way".into())).await.expect("sent");
    let received = wait_for(&mut pc, "the note", |e| match e {
        NodeEvent::ChatReceived { device, id, text } if *device == phone_id => {
            Some((id.clone(), text.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(received, (id.clone(), "on my way".to_owned()));
    assert_eq!(chat_notes(&pc, phone_id), vec![(true, "on my way".to_owned())]);
    assert_eq!(chat_notes(&phone, pc_id), vec![(false, "on my way".to_owned())]);

    // Its writer changes it; the other device can't.
    let not_mine =
        with_timeout("edit someone else's", pc.node.edit_chat(phone_id, id.clone(), "hacked".into())).await;
    assert!(matches!(not_mine, Err(Error::NotFound)), "{not_mine:?}");
    with_timeout("edit", phone.node.edit_chat(pc_id, id.clone(), "on my way, 5 min".into()))
        .await
        .expect("edited");
    eventually("edit arrives", || chat_notes(&pc, phone_id) == vec![(true, "on my way, 5 min".to_owned())])
        .await;

    // Either deletes it, on both.
    with_timeout("delete", pc.node.delete_chat(phone_id, id.clone())).await.expect("deleted");
    assert!(chat_notes(&pc, phone_id).is_empty());
    eventually("delete arrives", || chat_notes(&phone, pc_id).is_empty()).await;
    let gone = with_timeout("gone", phone.node.delete_chat(pc_id, id)).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");

    let empty = with_timeout("empty", phone.node.send_chat(pc_id, "  ".into())).await;
    assert!(matches!(empty, Err(Error::Protocol(_))), "{empty:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn notification_toggles_are_honored_on_both_devices() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;
    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", false)]).await;
    // Snapshots are idempotent and may repeat (one on connect, one when
    // the phone's list is reset), so wait for the one with the expected size.
    let snapshot = |expected: usize| {
        move |e: &NodeEvent| match e {
            NodeEvent::NotificationsReset { device, items }
                if *device == phone_id && items.len() == expected =>
            {
                Some(())
            }
            _ => None,
        }
    };
    wait_for(&mut pc, "first snapshot", snapshot(1)).await;

    // The phone stops sharing with this PC: the PC is cleared, and actions
    // from it are refused.
    phone.node.set_device_toggle(pc_id, "notifications", false).unwrap();
    wait_for(&mut pc, "cleared by the phone", snapshot(0)).await;
    let denied = with_timeout("denied", pc.node.dismiss_notification(phone_id, "a".into())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    phone.node.set_device_toggle(pc_id, "notifications", true).unwrap();
    wait_for(&mut pc, "shared again", snapshot(1)).await;

    // The PC hides this phone's notifications, then shows them again: it
    // asks the phone for what's showing.
    pc.node.set_device_toggle(phone_id, "notifications", false).unwrap();
    wait_for(&mut pc, "hidden on the PC", snapshot(0)).await;
    pc.node.set_device_toggle(phone_id, "notifications", true).unwrap();
    wait_for(&mut pc, "synced again", snapshot(1)).await;
}

/// A server without a screen (#731) gets no phone's notifications: a phone
/// sends them only to its PC, and what a phone too old to know a server (it
/// takes one for a PC) sends anyway is dropped there, chats never stored.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_gets_and_keeps_no_phone_notifications() {
    use nectarlink_core::{NotificationChatMessage, NotificationConversation};
    use nectarlink_protocol::{
        Envelope,
        messages::{NotifyKey, NotifySnapshot, types},
    };

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut server = device("Server", DeviceKind::Server).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    pair_qr(&mut server, &mut phone).await;
    let (server_id, phone_id) = (server.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;

    let mut chat = note("sig|sam", "org.thoughtcrime.securesms", "Sam Rivera", false);
    chat.conversation = Some(NotificationConversation {
        v: 1,
        title: "Sam Rivera".into(),
        group: false,
        avatar: None,
        messages: vec![NotificationChatMessage {
            sender: Some("Sam Rivera".into()),
            text: "Dinner at 7?".into(),
            time: 1_760_000_000_000,
            self_sent: false,
            avatar: None,
        }],
    });

    // The PC gets the chat; the server, nothing.
    phone.node.notifications_reset(vec![note("a", "com.chat", "Alex", false)]).await;
    phone.node.notification_posted(chat.clone()).await;
    wait_for(&mut pc, "posted on the PC", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            (notification.key == "sig|sam").then_some(())
        }
        _ => None,
    })
    .await;

    // What an older phone sends a server it takes for a PC.
    let sent = [
        Envelope::new(types::NOTIFY_SNAPSHOT, &NotifySnapshot { items: vec![chat.clone()] }).unwrap(),
        Envelope::new(types::NOTIFY_POSTED, &chat).unwrap(),
        Envelope::new(types::NOTIFY_POSTED_SAME_PICTURES, &chat).unwrap(),
        Envelope::new(types::NOTIFY_REMOVED, &NotifyKey { key: "sig|sam".into() }).unwrap(),
    ];
    for env in sent {
        with_timeout("raw send", phone.node.send_raw(&server_id, env)).await.expect("sent");
    }
    // A round trip after them on the same session: the server has read them.
    with_timeout("ring", phone.node.ring(server_id, true)).await.expect("ring succeeds");

    while let Ok(event) = server.events.try_recv() {
        assert!(
            !matches!(
                event,
                NodeEvent::NotificationsReset { .. }
                    | NodeEvent::NotificationPosted { .. }
                    | NodeEvent::NotificationRemoved { .. }
                    | NodeEvent::SmsChanged { .. }
            ),
            "the server took a notification: {event:?}"
        );
    }
    assert!(server.node.chat_threads(phone_id).is_empty(), "no chat kept on the server");
    assert_eq!(server.node.data_retention_counts().chat_messages, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_text_goes_both_ways_with_consent() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("pc to phone", pc.node.send_clipboard(phone_id, "from the PC".into())).await.expect("sent");
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["from the PC"]);
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    with_timeout("phone to pc", phone.node.send_clipboard(pc_id, "from the phone ✓".into()))
        .await
        .expect("sent");
    assert_eq!(*pc.platform.clipboard.lock().unwrap(), ["from the phone ✓"]);

    // Rich text (HTML + RTF) accompanies plain text both ways.
    with_timeout(
        "rich pc to phone",
        pc.node.send_clipboard_rich(
            phone_id,
            "Hello world".into(),
            Some("<b>Hello</b> world".into()),
            Some("{\\rtf1\\ansi\\b Hello\\b0  world}".into()),
        ),
    )
    .await
    .expect("rich sent");
    assert_eq!(
        phone.platform.clipboard_rich.lock().unwrap().last(),
        Some(&(
            "Hello world".to_owned(),
            Some("<b>Hello</b> world".to_owned()),
            Some("{\\rtf1\\ansi\\b Hello\\b0  world}".to_owned()),
        )),
    );

    // Oversized rich text markup is dropped so the plain text still arrives.
    let big_rtf = "r".repeat(nectarlink_core::CLIP_MAX_BYTES);
    with_timeout(
        "oversized rtf dropped",
        pc.node.send_clipboard_rich(
            phone_id,
            "Plain survives".into(),
            Some("<i>Plain</i> survives".into()),
            Some(big_rtf),
        ),
    )
    .await
    .expect("plain + html sent");
    assert_eq!(
        phone.platform.clipboard_rich.lock().unwrap().last(),
        Some(&("Plain survives".to_owned(), Some("<i>Plain</i> survives".to_owned()), None)),
    );

    // The phone stops taking the PC's clipboard but still shares its own (#453).
    phone.node.set_device_toggle(pc_id, "clipboard_receive", false).unwrap();
    let refused = with_timeout("not accepted", pc.node.send_clipboard(phone_id, "not taken".into())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert_eq!(phone.platform.clipboard.lock().unwrap().len(), 3, "nothing new on the phone");
    with_timeout("still shares", phone.node.send_clipboard(pc_id, "still goes".into())).await.expect("sent");
    assert_eq!(pc.platform.clipboard.lock().unwrap().last().map(String::as_str), Some("still goes"));
    phone.node.set_device_toggle(pc_id, "clipboard_receive", true).unwrap();

    // The receiver turned the clipboard off for the sender.
    phone.node.set_device_toggle(pc_id, "clipboard", false).unwrap();
    let denied = with_timeout("denied", pc.node.send_clipboard(phone_id, "nope".into())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    // The sender turned it off: nothing leaves.
    let not_sent = with_timeout("not sent", phone.node.send_clipboard(pc_id, "nope".into())).await;
    assert!(matches!(not_sent, Err(Error::Denied)), "{not_sent:?}");
    assert_eq!(phone.platform.clipboard.lock().unwrap().len(), 3);

    let huge = "x".repeat(nectarlink_core::CLIP_MAX_BYTES + 1);
    assert!(matches!(pc.node.send_clipboard(phone_id, huge).await, Err(Error::TooLarge)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_password_arrives_marked_private_and_leaves_no_record() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    phone.node.set_device_toggle(pc_id, "clipboard", true).unwrap();
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();
    with_timeout("send", phone.node.send_clipboard_private(pc_id, "hunter2".into())).await.expect("sent");

    assert_eq!(pc.platform.clipboard_private.lock().unwrap().as_slice(), ["hunter2"]);
    assert!(pc.platform.clipboard.lock().unwrap().is_empty(), "not the normal clipboard call");
    assert!(pc.node.clipboard_history(None).is_empty(), "nothing in the PC's history");
    assert!(phone.node.clipboard_history(None).is_empty(), "nothing in the phone's history");

    // It doesn't stay: the receiver is told to take it off the clipboard.
    let cleared = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if !pc.platform.clipboard_cleared.lock().unwrap().is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(cleared.is_ok(), "the password was left on the clipboard");
    assert_eq!(pc.platform.clipboard_cleared.lock().unwrap().as_slice(), ["hunter2"]);
    assert!(phone.platform.clipboard_cleared.lock().unwrap().is_empty(), "only the receiver clears");

    // Never queued for later.
    let stranger = pc.node.device_id();
    pc.node.shutdown().await;
    let later = with_timeout("offline", phone.node.send_clipboard_private(stranger, "hunter2".into())).await;
    assert!(later.is_err(), "{later:?}");
    assert!(phone.node.send_queue(None).unwrap().is_empty(), "nothing left in the queue");
}

#[tokio::test(flavor = "multi_thread")]
async fn history_excluded_text_requires_receiver_support() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut receiver = device_with("Receiver", DeviceKind::Server, &["clip.write"]).await;
    pair_qr(&mut pc, &mut receiver).await;
    let peer = receiver.node.device_id();
    assert!(!pc.node.peer_offers(peer, "clip.no_history"));
    let result = pc.node.send_clipboard_rich_with_options(peer, "live".into(), None, None, false, true).await;
    assert!(matches!(result, Err(nectarlink_core::Error::Unsupported)));
    assert!(pc.node.send_queue(Some(peer)).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn history_excluded_clip_syncs_latest_without_recording_history() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Text clip sent with no_history lands on the receiver's normal clipboard,
    // is not marked private or auto-cleared, and stays out of both histories.
    with_timeout(
        "send no_history text",
        pc.node.send_clipboard_rich_with_options(
            phone_id,
            "latest clip from notes".into(),
            Some("<b>latest clip</b>".into()),
            None,
            false,
            true,
        ),
    )
    .await
    .expect("sent");
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    assert_eq!(phone.platform.clipboard.lock().unwrap().as_slice(), ["latest clip from notes"]);
    assert!(phone.platform.clipboard_private.lock().unwrap().is_empty());
    assert!(phone.platform.clipboard_cleared.lock().unwrap().is_empty());
    assert!(pc.node.clipboard_history(None).is_empty(), "sender kept no history");
    assert!(phone.node.clipboard_history(None).is_empty(), "receiver kept no history");

    // Image clip sent with no_history also syncs without recording history on either side.
    let img = vec![0x89, b'P', b'N', b'G', 9, 8, 7, 6];
    with_timeout(
        "send no_history image",
        pc.node.send_clipboard_image_with_options(phone_id, "image/png".into(), img.clone(), false, true),
    )
    .await
    .expect("sent");
    wait_for(&mut phone, "image received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    assert_eq!(*phone.platform.images.lock().unwrap(), [("image/png".to_owned(), img)]);
    assert!(pc.node.clipboard_history(None).is_empty(), "sender kept no image history");
    assert!(phone.node.clipboard_history(None).is_empty(), "receiver kept no image history");
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_images_go_both_ways_with_consent() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // A large screenshot, and a small photo the other way.
    let screenshot = data(9 * 1024 * 1024 + 17, 3);
    with_timeout(
        "pc to phone",
        pc.node.send_clipboard_image(phone_id, "image/png".into(), screenshot.clone()),
    )
    .await
    .expect("sent");
    assert_eq!(*phone.platform.images.lock().unwrap(), [("image/png".to_owned(), screenshot)]);
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    let photo = data(40_000, 4);
    with_timeout(
        "phone to pc",
        phone.node.send_clipboard_image_live(pc_id, "image/jpeg".into(), photo.clone()),
    )
    .await
    .expect("sent");
    assert_eq!(*pc.platform.images.lock().unwrap(), [("image/jpeg".to_owned(), photo)]);

    // Only PNG and JPEG, and not too large.
    let gif = pc.node.send_clipboard_image(phone_id, "image/gif".into(), vec![1; 10]).await;
    assert!(matches!(gif, Err(Error::Internal(_))), "{gif:?}");
    let max = usize::try_from(nectarlink_core::CLIP_MAX_IMAGE_BYTES).unwrap();
    let huge = pc.node.send_clipboard_image(phone_id, "image/png".into(), vec![0; max + 1]).await;
    assert!(matches!(huge, Err(Error::TooLarge)), "{huge:?}");

    // The receiver turned the clipboard off for the sender; the sender's
    // stream is refused and nothing lands.
    phone.node.set_device_toggle(pc_id, "clipboard", false).unwrap();
    let denied = with_timeout(
        "denied",
        pc.node.send_clipboard_image(phone_id, "image/png".into(), data(2_000_000, 5)),
    )
    .await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    assert_eq!(phone.platform.images.lock().unwrap().len(), 1);
    // And the connection still works.
    with_timeout("still connected", pc.node.send_clipboard(phone_id, "x".into()))
        .await
        .expect_err("still off");

    pc.node.shutdown().await;
    wait_for(&mut phone, "PC offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.node.send_clipboard_image_live(pc_id, "image/png".into(), data(100, 3)).await.is_err());
    assert!(phone.node.send_queue(Some(pc_id)).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_history_tracks_text_and_images_and_excludes_otps() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Text clip sent PC -> phone is recorded on both sides (outgoing on PC, incoming on phone).
    with_timeout("pc to phone text", pc.node.send_clipboard(phone_id, "https://nectarlink.dev/docs".into()))
        .await
        .expect("sent");
    wait_for(&mut phone, "clipboard received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    // OTP clip is never recorded in clipboard history on either side.
    with_timeout("otp clip", phone.node.send_clipboard(pc_id, "482913".into())).await.expect("sent");
    wait_for(&mut pc, "otp received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Image clip sent phone -> PC is recorded on both sides.
    let img = vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4];
    with_timeout(
        "phone to pc image",
        phone.node.send_clipboard_image(pc_id, "image/png".into(), img.clone()),
    )
    .await
    .expect("sent");
    wait_for(&mut pc, "image received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let pc_hist = pc.node.clipboard_history(None);
    assert_eq!(pc_hist.len(), 2, "OTP clip was excluded from PC history");
    assert_eq!(pc_hist[0].kind, nectarlink_core::ClipboardItemKind::Image);
    assert!(pc_hist[0].incoming);
    assert_eq!(pc_hist[0].device_name, "Pixel");
    assert_eq!(pc.node.clipboard_history_image(&pc_hist[0].id), Some(("image/png".to_owned(), img.clone())));
    assert_eq!(pc_hist[1].kind, nectarlink_core::ClipboardItemKind::Text);
    assert_eq!(pc_hist[1].text, "https://nectarlink.dev/docs");
    assert!(!pc_hist[1].incoming);

    let phone_hist = phone.node.clipboard_history(None);
    assert_eq!(phone_hist.len(), 2, "OTP clip was excluded from phone history");
    assert!(!phone_hist[0].incoming);
    assert!(phone_hist[1].incoming);

    // Search, pin, copy again, delete, and clear all.
    assert_eq!(pc.node.clipboard_history(Some("nectarlink")).len(), 1);
    let text_id = pc_hist[1].id.clone();
    let img_id = pc_hist[0].id.clone();
    assert!(pc.node.pin_clipboard_history(&text_id, true));
    assert_eq!(pc.node.clipboard_history(None)[0].id, text_id);

    pc.node.copy_clipboard_history(&text_id).unwrap();
    assert_eq!(
        pc.platform.clipboard.lock().unwrap().last().map(String::as_str),
        Some("https://nectarlink.dev/docs")
    );

    assert!(pc.node.delete_clipboard_history(&img_id));
    assert_eq!(pc.node.clipboard_history_image(&img_id), None);
    pc.node.clear_clipboard_history().unwrap();
    assert!(pc.node.clipboard_history(None).is_empty());
}

fn player(id: &str, title: &str, art: Option<(&str, Vec<u8>)>) -> MediaPlayer {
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

fn media_of(device: nectarlink_core::DeviceId) -> impl FnMut(&NodeEvent) -> Option<Vec<MediaPlayer>> {
    move |e| match e {
        NodeEvent::MediaChanged { device: d, players } if *d == device => Some(players.clone()),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn media_is_shared_and_controlled_with_consent() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The phone plays something; the PC gets it with its artwork.
    let art = data(30_000, 7);
    phone.node.media_changed(vec![player("com.music", "Song", Some(("a1", art.clone())))]).await;
    let players = wait_for(&mut pc, "media", media_of(phone_id)).await;
    assert_eq!(players.len(), 1);
    assert_eq!(players[0].title.as_deref(), Some("Song"));
    assert_eq!(players[0].art.as_deref(), Some(&art[..]));
    assert_eq!(players[0].actions, ["play", "pause", "next", "seek"], "unknown actions are dropped");

    // Artwork goes once per session; a new picture goes again.
    phone.node.media_changed(vec![player("com.music", "Song", Some(("a1", art.clone())))]).await;
    let players = wait_for(&mut pc, "same art", media_of(phone_id)).await;
    assert_eq!((players[0].art_key.as_deref(), players[0].art.as_ref()), (Some("a1"), None));
    phone.node.media_changed(vec![player("com.music", "Next song", Some(("a2", vec![9; 10])))]).await;
    // (A state sent as the session started may arrive in between.)
    let players = wait_for(&mut pc, "new art", |e| {
        media_of(phone_id)(e).filter(|p| p.first().is_some_and(|p| p.title.as_deref() == Some("Next song")))
    })
    .await;
    assert_eq!(players[0].art.as_deref(), Some(&[9; 10][..]));

    // The PC controls it.
    with_timeout("pause", pc.node.media_command(phone_id, "com.music".into(), MediaAction::Pause, None))
        .await
        .expect("paused");
    with_timeout(
        "seek",
        pc.node.media_command(phone_id, "com.music".into(), MediaAction::Seek, Some(60_000)),
    )
    .await
    .expect("sought");
    assert_eq!(
        *phone.platform.media.lock().unwrap(),
        [
            ("com.music".to_owned(), MediaAction::Pause, None),
            ("com.music".to_owned(), MediaAction::Seek, Some(60_000))
        ]
    );
    let gone = pc.node.media_command(phone_id, "gone".into(), MediaAction::Play, None).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    let no_position = pc.node.media_command(phone_id, "com.music".into(), MediaAction::Seek, None).await;
    assert!(no_position.is_err(), "{no_position:?}");

    // The PC turns media off for the phone: it's cleared there at once,
    // and the phone stops taking its commands only if the phone turns it off.
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    // (A state the phone sent just before may still arrive first.)
    wait_for(&mut pc, "cleared", |e| media_of(phone_id)(e).filter(Vec::is_empty)).await;
    let off = pc.node.media_command(phone_id, "com.music".into(), MediaAction::Play, None).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    // On again: the PC asks for what plays now.
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let players = wait_for(&mut pc, "synced", media_of(phone_id)).await;
    assert_eq!(players[0].title.as_deref(), Some("Next song"));

    // The phone turns it off for the PC: the PC is told nothing plays, and
    // commands are refused.
    phone.node.set_device_toggle(pc_id, "media", false).unwrap();
    assert!(wait_for(&mut pc, "cleared by the phone", media_of(phone_id)).await.is_empty());
    let denied = pc.node.media_command(phone_id, "com.music".into(), MediaAction::Play, None).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    // And the other way: the PC's own players reach the phone once the
    // phone allows media again.
    phone.node.set_device_toggle(pc_id, "media", true).unwrap();
    pc.node.media_changed(vec![player("Spotify.exe", "On the PC", None)]).await;
    let players = wait_for(&mut phone, "pc media", |e| match e {
        NodeEvent::MediaChanged { device, players } if *device == pc_id && !players.is_empty() => {
            Some(players.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(players[0].title.as_deref(), Some("On the PC"));
    with_timeout(
        "phone controls the pc",
        phone.node.media_command(pc_id, "Spotify.exe".into(), MediaAction::Next, None),
    )
    .await
    .expect("next");
    assert_eq!(pc.platform.media.lock().unwrap()[0], ("Spotify.exe".to_owned(), MediaAction::Next, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_playback_reaches_both_phones_with_large_artwork() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut first = device("Pixel", DeviceKind::Phone).await;
    let mut second = device("Tablet", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut first).await;
    let pc_id = pc.node.device_id();

    let players = (0..4)
        .map(|i| {
            let mut p = player(
                &format!("player-{i}"),
                &format!("Video {i}"),
                Some((&format!("art-{i}"), vec![i; 256 * 1024])),
            );
            p.playing = i == 3;
            p
        })
        .collect::<Vec<_>>();
    pc.node.media_changed(players.clone()).await;
    let state = wait_for(&mut first, "first phone sees video", media_of(pc_id)).await;
    assert_eq!(state.len(), 4);
    assert!(state[3].playing && state[3].art.is_some());

    // The second phone joins after playback started. Use a separate event
    // subscription so waiting for pairing can't consume its first snapshot.
    let mut events = second.node.events();
    pair_qr(&mut pc, &mut second).await;
    let state = with_timeout("second phone sees the already playing video", async {
        loop {
            if let Some(players) = media_of(pc_id)(&events.recv().await.unwrap()) {
                break players;
            }
        }
    })
    .await;
    assert_eq!(state.len(), 4);
    assert!(state[3].playing && state[3].art.is_some());

    let mut paused = players;
    paused[3].playing = false;
    pc.node.media_changed(paused).await;
    for phone in [&mut first, &mut second] {
        let state = wait_for(phone, "phone sees the pause", |event| {
            media_of(pc_id)(event).filter(|players| players.len() == 4 && !players[3].playing)
        })
        .await;
        assert_eq!(state[3].title.as_deref(), Some("Video 3"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn phones_lock_pcs_and_links_open_on_either_side() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &["pc.power"]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("lock", phone.node.pc_power(pc_id, PowerAction::Lock)).await.expect("locked");
    with_timeout("sleep", phone.node.pc_power(pc_id, PowerAction::Sleep)).await.expect("asleep");
    // A PC that can't hibernate (turned off there), or doesn't offer shutting
    // down (a Mac), isn't asked to.
    let refused = phone.node.pc_power(pc_id, PowerAction::Hibernate).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let refused = phone.node.pc_power(pc_id, PowerAction::Shutdown).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let refused = phone.node.pc_power(pc_id, PowerAction::Restart).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let refused = phone.node.pc_power(pc_id, PowerAction::ScreenOff).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    pc.node
        .update_power(
            PowerLevel::Basic,
            vec![
                "pc.power".into(),
                nectarlink_core::PC_HIBERNATE.into(),
                nectarlink_core::PC_SHUTDOWN.into(),
                nectarlink_core::PC_RESTART.into(),
                nectarlink_core::PC_SCREEN_OFF.into(),
            ],
        )
        .await;
    for action in
        [PowerAction::Hibernate, PowerAction::Shutdown, PowerAction::Restart, PowerAction::ScreenOff]
    {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            match phone.node.pc_power(pc_id, action).await {
                Ok(()) => break,
                Err(Error::Unsupported) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(50)).await
                }
                Err(e) => panic!("didn't {}: {e}", action.as_str()),
            }
        }
    }
    // The PC answers first and acts a moment later, so wait for all six and
    // test the actions in any order.
    eventually("the PC's power actions", || pc.platform.power.lock().unwrap().len() >= 6).await;
    let mut done: Vec<_> = pc.platform.power.lock().unwrap().iter().map(|a| a.as_str()).collect();
    done.sort_unstable();
    assert_eq!(done, ["hibernate", "lock", "restart", "screen_off", "shutdown", "sleep"]);

    // A phone doesn't lock or sleep on request.
    let phone_power = pc.node.pc_power(phone_id, PowerAction::Lock).await;
    assert!(matches!(phone_power, Err(Error::Unsupported)), "{phone_power:?}");

    // A lock the PC couldn't do is an error on the phone, not "locked" (#1160).
    pc.platform.lock_fails.store(true, std::sync::atomic::Ordering::SeqCst);
    let failed = with_timeout("failed lock", phone.node.pc_power(pc_id, PowerAction::Lock)).await;
    assert!(matches!(failed, Err(Error::Protocol(_))), "{failed:?}");
    pc.platform.lock_fails.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(pc.platform.power.lock().unwrap().iter().filter(|a| **a == PowerAction::Lock).count(), 1);

    // The PC's user turned PC actions off for the phone.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    let denied = phone.node.pc_power(pc_id, PowerAction::Lock).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    // Links both ways; only web links.
    with_timeout("to pc", phone.node.open_link(pc_id, "https://example.com/a".into())).await.expect("opened");
    with_timeout("to phone", pc.node.open_link(phone_id, "http://example.org".into())).await.expect("opened");
    assert_eq!(*pc.platform.links.lock().unwrap(), ["https://example.com/a"]);
    assert_eq!(*phone.platform.links.lock().unwrap(), ["http://example.org"]);
    let script = pc.node.open_link(phone_id, "javascript:alert(1)".into()).await;
    assert!(script.is_err());
    assert_eq!(phone.platform.links.lock().unwrap().len(), 1);

    // The PC's user turned links off for the phone: nothing opens, and the phone hears why.
    pc.node.set_device_toggle(phone_id, "links", false).unwrap();
    let refused = with_timeout("refused", phone.node.open_link(pc_id, "https://example.com/b".into())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert_eq!(*pc.platform.links.lock().unwrap(), ["https://example.com/a"]);
    // Each side decides for itself: the phone still opens what the PC sends.
    with_timeout("to phone", pc.node.open_link(phone_id, "https://example.org/c".into()))
        .await
        .expect("opened");
    assert_eq!(phone.platform.links.lock().unwrap().len(), 2);
    pc.node.set_device_toggle(phone_id, "links", true).unwrap();
    with_timeout("on again", phone.node.open_link(pc_id, "https://example.com/d".into()))
        .await
        .expect("opened");
    assert_eq!(pc.platform.links.lock().unwrap().len(), 2);
}

/// Two PCs open links on each other (#731): `pc.links` follows what the
/// other PC offers, and each PC's own `links` switch for the other decides
/// what opens there.
#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_open_links_on_each_other() {
    let mut desktop = device("Desktop", DeviceKind::Desktop).await;
    let mut laptop = device("Laptop", DeviceKind::Laptop).await;
    pair_qr(&mut desktop, &mut laptop).await;
    let (desktop_id, laptop_id) = (desktop.node.device_id(), laptop.node.device_id());

    for (node, peer) in [(&desktop.node, laptop_id), (&laptop.node, desktop_id)] {
        let matrix = node.capabilities(peer).unwrap();
        assert_eq!(matrix.state("pc.links"), Some(FeatureState::Available));
        // The phone's own links feature doesn't apply between PCs.
        assert!(matches!(matrix.state("device.links_to_phone"), Some(FeatureState::Unsupported { .. })));
    }

    with_timeout("to laptop", desktop.node.open_link(laptop_id, "https://example.com/a".into()))
        .await
        .expect("opened");
    with_timeout("to desktop", laptop.node.open_link(desktop_id, "geo:51.5072,-0.1276".into()))
        .await
        .expect("opened");
    assert_eq!(*laptop.platform.links.lock().unwrap(), ["https://example.com/a"]);
    assert_eq!(*desktop.platform.links.lock().unwrap(), ["geo:51.5072,-0.1276"]);
    let script = desktop.node.open_link(laptop_id, "javascript:alert(1)".into()).await;
    assert!(script.is_err());
    assert_eq!(laptop.platform.links.lock().unwrap().len(), 1);

    // The laptop's user turned links off for the desktop: nothing opens
    // there, and the desktop hears why. The laptop still sends its own.
    laptop.node.set_device_toggle(desktop_id, "links", false).unwrap();
    let refused =
        with_timeout("refused", desktop.node.open_link(laptop_id, "https://example.com/b".into())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert_eq!(laptop.platform.links.lock().unwrap().len(), 1);
    with_timeout("to desktop", laptop.node.open_link(desktop_id, "https://example.org/c".into()))
        .await
        .expect("opened");
    assert_eq!(desktop.platform.links.lock().unwrap().len(), 2);

    laptop.node.set_device_toggle(desktop_id, "links", true).unwrap();
    with_timeout("on again", desktop.node.open_link(laptop_id, "https://example.com/d".into()))
        .await
        .expect("opened");
    assert_eq!(*laptop.platform.links.lock().unwrap(), ["https://example.com/a", "https://example.com/d"]);
}

/// Deterministic, incompressible-looking test data.
fn data(len: usize, seed: u64) -> Vec<u8> {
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

fn outgoing(dir: &std::path::Path, name: &str, contents: &[u8]) -> OutgoingFile {
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    OutgoingFile { name: name.into(), folder: None, source: FileSource::Path(path) }
}

/// Waits for a transfer to reach a state matching `pick`.
async fn wait_transfer<T>(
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

fn saved(t: &Transfer) -> Option<Vec<std::path::PathBuf>> {
    match &t.state {
        TransferState::Done { saved } => Some(saved.clone()),
        TransferState::Failed(f) => panic!("transfer failed: {f:?}"),
        TransferState::Cancelled => panic!("transfer cancelled"),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_arrive_intact_under_free_names() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();
    let big = data(3 * 1024 * 1024 + 17, 1);
    let small = b"hello".to_vec();

    // The phone already has a "notes.txt".
    let downloads = phone.dir.path().join("received");
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join("notes.txt"), "old").unwrap();

    let files = vec![outgoing(src.path(), "video.bin", &big), outgoing(src.path(), "notes.txt", &small)];
    let id = with_timeout("send", pc.node.send_files(phone_id, files)).await.expect("send starts");

    let received = wait_transfer(&mut phone, &id, "received", |t| {
        assert_eq!(t.direction, Direction::Incoming);
        assert_eq!(t.names, ["video.bin", "notes.txt"]);
        saved(t)
    })
    .await;
    assert_eq!(received, [downloads.join("video.bin"), downloads.join("notes (2).txt")]);
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    assert_eq!(std::fs::read(&received[1]).unwrap(), small);
    assert_eq!(std::fs::read(downloads.join("notes.txt")).unwrap(), b"old", "existing files are kept");

    let sent = wait_transfer(&mut pc, &id, "sent", |t| {
        assert_eq!(t.direction, Direction::Outgoing);
        saved(t).map(|_| t.done)
    })
    .await;
    assert_eq!(sent, big.len() as u64 + 5);
    assert!(no_incoming_partials_left(phone.dir.path()), "no partial files are left");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_for_sharing_preserve_the_request_from_queue_to_receiver() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();
    let files =
        vec![outgoing(src.path(), "photo.jpg", b"photo"), outgoing(src.path(), "notes.txt", b"notes")];
    let id = with_timeout("share files", pc.node.send_share_files(phone_id, files)).await.unwrap();

    let received = wait_transfer(&mut phone, &id, "received for sharing", |t| {
        assert_eq!(t.direction, Direction::Incoming);
        assert!(t.share_on_arrival);
        assert!(!t.open_on_arrival);
        saved(t)
    })
    .await;
    assert_eq!(received.len(), 2);
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"photo");
    assert_eq!(std::fs::read(&received[1]).unwrap(), b"notes");
}

#[tokio::test(flavor = "multi_thread")]
async fn folders_arrive_with_their_layout() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();
    let trip = src.path().join("Trip");
    std::fs::create_dir_all(trip.join("Day 1")).unwrap();
    std::fs::write(trip.join("Day 1").join("beach.jpg"), b"sand").unwrap();
    std::fs::write(trip.join("notes.txt"), b"fun").unwrap();
    std::fs::write(src.path().join("ticket.pdf"), b"pdf").unwrap();

    // The phone already has a "Trip" folder: this one becomes "Trip (2)".
    let downloads = phone.dir.path().join("received");
    std::fs::create_dir_all(downloads.join("Trip")).unwrap();

    let files = nectarlink_core::outgoing_paths(&[trip, src.path().join("ticket.pdf")]).unwrap();
    let id = with_timeout("send", pc.node.send_files(phone_id, files)).await.expect("send starts");
    let received = wait_transfer(&mut phone, &id, "received", |t| {
        assert_eq!(t.names, ["Trip", "ticket.pdf"]);
        assert_eq!(t.files, 3);
        saved(t)
    })
    .await;
    let folder = downloads.join("Trip (2)");
    assert_eq!(received, [folder.clone(), downloads.join("ticket.pdf")]);
    assert_eq!(std::fs::read(folder.join("Day 1").join("beach.jpg")).unwrap(), b"sand");
    assert_eq!(std::fs::read(folder.join("notes.txt")).unwrap(), b"fun");
    assert!(
        std::fs::read_dir(downloads.join("Trip")).unwrap().next().is_none(),
        "the old folder is untouched"
    );
}

/// The phone's sound volume on the PC (#577) goes both ways: the PC's slider
/// to the phone, the phone's volume keys to the PC. Only between devices that
/// both offer it.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sound_volume_is_shared_both_ways() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VOLUME]).await;
    let mut old_phone = device_with("Old phone", DeviceKind::Phone, &[nectarlink_core::MIRROR_SOUND]).await;
    pair_qr(&mut pc, &mut old_phone).await;
    let old_id = old_phone.node.device_id();
    let refused = pc.node.mirror_volume(old_id, 50).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");

    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::MIRROR_SOUND, nectarlink_core::MIRROR_VOLUME],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // Until each side has the other's capabilities.
    let deadline = tokio::time::Instant::now() + WAIT;
    while pc.node.mirror_volume(phone_id, 70).await.is_err()
        || phone.node.mirror_volume(pc_id, 40).await.is_err()
    {
        assert!(tokio::time::Instant::now() < deadline, "capabilities never arrived");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(phone.node.mirror_volume(pc_id, 101).await.is_err(), "over 100 is never sent");
    let deadline = tokio::time::Instant::now() + WAIT;
    while !(pc.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "volume 40")
        && phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "volume 70"))
    {
        assert!(tokio::time::Instant::now() < deadline, "the volume never arrived");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!pc.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "volume 101"));

    // Mirroring off for the PC: the phone keeps its keys to itself.
    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    assert!(matches!(phone.node.mirror_volume(pc_id, 30).await, Err(Error::Denied)));
}

/// The phone's sound on its own (#94): the PC asks for the sound alone, the
/// phone gets that request, and its sound stream plays without any video. A
/// phone that doesn't offer it is never asked to share its screen instead.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sound_plays_on_the_pc_without_its_screen() {
    use nectarlink_core::{MirrorSend, PacketKind};
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: true,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    // An older phone: no mirror.sound, so the request is refused, not
    // turned into screen sharing.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_LISTEN]).await;
    let mut old_phone = device_with(
        "Old phone",
        DeviceKind::Phone,
        &[nectarlink_core::MIRROR_CAPTURE, nectarlink_core::MIRROR_AUDIO_PLAYBACK],
    )
    .await;
    pair_qr(&mut pc, &mut old_phone).await;
    let refused = with_timeout(
        "start on an old phone",
        pc.node.mirror_start(old_phone.node.device_id(), sound_only.clone()),
    )
    .await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert!(old_phone.platform.mirror_asks.lock().unwrap().is_empty(), "the old phone was never asked");

    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();
    assert_eq!(*phone.platform.mirror_asks.lock().unwrap(), ["start 0 with sound, sound only"]);

    // The phone sends only its sound.
    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_PCM.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, format.to_cbor()),
            sender.send(PacketKind::Frame, 10_000, vec![0; 1_920]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 2).await;
    assert_eq!(
        *screen.got.lock().unwrap(),
        ["sound 48000 Hz x2", "sound 10000 1920"],
        "sound, and no picture"
    );

    // Turning it off: the phone hears it, and the sound stream ends.
    pc.node.mirror_stop(phone_id, 0).await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"));
    let deadline = tokio::time::Instant::now() + WAIT;
    while !screen.got.lock().unwrap().iter().any(|g| g == "sound ended")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(screen.got.lock().unwrap().iter().any(|g| g == "sound ended"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_screen_streams_to_the_pc() {
    use nectarlink_core::{MirrorSend, PacketKind};
    let mut pc = device_with(
        "Desktop",
        DeviceKind::Desktop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_LISTEN],
    )
    .await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_INPUT,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let options = nectarlink_core::MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: true,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    with_timeout("start", pc.node.mirror_start(phone_id, options)).await.unwrap();
    assert_eq!(*phone.platform.mirror_asks.lock().unwrap(), ["start 1920 with sound"]);

    // The user agreed: the phone streams.
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1080,
        height: 2400,
        session: 0,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 90_000]),
            sender.send(PacketKind::Frame, 16_667, vec![0; 4_000]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut pc, "showing", |e| matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())).await;
    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 3).await;
    assert_eq!(*screen.got.lock().unwrap(), ["config 1080x2400", "key 1 90000", "frame 16667 4000"]);

    // And its sound, on a stream of its own.
    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_PCM.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, format.to_cbor()),
            sender.send(PacketKind::Frame, 10_000, vec![0; 1_920]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 5).await;
    assert_eq!(screen.got.lock().unwrap()[3..], ["sound 48000 Hz x2", "sound 10000 1920"]);

    pc.node.mirror_keyframe(phone_id, 0).await;
    pc.node.mirror_power(phone_id, true, true).await.unwrap();
    // Muted on the PC, the sound goes back to the phone.
    pc.node.mirror_sound(phone_id, false).await.unwrap();
    // The PC's mouse on the phone's screen; nonsense never leaves the PC.
    use nectarlink_core::{MirrorInput, TouchAction};
    pc.node
        .mirror_input(
            phone_id,
            0,
            MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.25, pointer: 0 },
        )
        .await
        .unwrap();
    pc.node.mirror_input(phone_id, 0, MirrorInput::Key { key: "back".into() }).await.unwrap();
    pc.node.mirror_input(phone_id, 0, MirrorInput::Key { key: "lock".into() }).await.unwrap();
    assert!(pc.node.mirror_input(phone_id, 0, MirrorInput::Key { key: "power".into() }).await.is_err());
    // A second finger goes only to a phone that holds several at once (#739);
    // this one doesn't say it does, so it never hears of one.
    let second = MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 1 };
    assert!(matches!(
        pc.node.mirror_input(phone_id, 0, second).await,
        Err(nectarlink_core::Error::Unsupported)
    ));
    // The PC stops watching: the phone hears it, and its stream closes.
    pc.node.mirror_stop(phone_id, 0).await;
    wait_for(&mut pc, "stopped", |e| matches!(e, NodeEvent::Mirroring { on: false, .. }).then_some(())).await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !screen.got.lock().unwrap().iter().any(|g| g == "sound ended")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let got = screen.got.lock().unwrap().clone();
    assert!(got.iter().any(|g| g == "ended") && got.iter().any(|g| g == "sound ended"), "{got:?}");
    let deadline = tokio::time::Instant::now() + WAIT;
    while !stream.is_closed() && tokio::time::Instant::now() < deadline {
        let s = stream.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(stream.is_closed(), "the phone's stream closes");
    let deadline = tokio::time::Instant::now() + WAIT;
    while !sound.is_closed() && tokio::time::Instant::now() < deadline {
        let s = sound.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(sound.is_closed(), "and its sound stream");
    // The phone records the stop after the streams close; under load that can lag a little.
    let wanted = [
        "keyframe 0",
        "power awake=true off=true",
        "sound on=false",
        "Touch(Down) on 0",
        "Key(back) on 0",
        "Key(lock) on 0",
        "stop 0",
    ];
    let deadline = tokio::time::Instant::now() + WAIT;
    let asks = loop {
        let asks = phone.platform.mirror_asks.lock().unwrap().clone();
        let complete = wanted.iter().all(|w| asks.iter().any(|a| a == w));
        if complete || tokio::time::Instant::now() >= deadline {
            break asks;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    for wanted in wanted {
        assert!(asks.iter().any(|a| a == wanted), "{wanted}: {asks:?}");
    }
    let shown = pc.platform.mirror_asks.lock().unwrap().clone();
    assert_eq!(shown, ["sink 0", "sink 0"], "the screen and its sound");
}

/// One PC's mouse and keyboard on another (D432): the other PC takes them
/// only with remote input on for it, asking once while it's off.
#[tokio::test(flavor = "multi_thread")]
async fn a_pcs_mouse_goes_over_to_another_pc_with_remote_input_on() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut left = device_with("Laptop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut right = device_with(
        "Desktop",
        DeviceKind::Desktop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER, nectarlink_core::INPUT_INJECT],
    )
    .await;
    pair_qr(&mut left, &mut right).await;
    let (left_id, right_id) = (left.node.device_id(), right.node.device_id());

    // Remote input is off for the laptop: refused, and the desktop asks once.
    assert!(matches!(left.node.pointer_enter(right_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    wait_for(&mut right, "the remote input prompt", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == left_id => Some(()),
        _ => None,
    })
    .await;
    // A move sent anyway lands while it's still off, and goes nowhere.
    let _ = left.node.pointer_move(right_id, PointerMove { dx: 5, dy: 0, buttons: 0, wheel: 0 }).await;
    // Nothing to wait on for a move that goes nowhere: give it time to land.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(right.platform.mirror_asks.lock().unwrap().is_empty());

    right.node.set_device_toggle(left_id, "remote_input", true).unwrap();
    let screen = left.node.pointer_enter(right_id, PointerEdge::Left, 0.25).await.unwrap();
    assert_eq!((screen.width, screen.height), (1080, 2400));
    left.node.pointer_move(right_id, PointerMove { dx: 7, dy: 3, buttons: 1, wheel: 0 }).await.unwrap();
    let at = left.node.pointer_where(right_id).await.unwrap();
    assert_eq!((at.x, at.y), (0.0, 600.0));
    left.node.pointer_leave(right_id).await.unwrap();

    let deadline = tokio::time::Instant::now() + WAIT;
    let asks = loop {
        let asks = right.platform.mirror_asks.lock().unwrap().clone();
        if asks.iter().any(|a| a == "pointer out") || tokio::time::Instant::now() >= deadline {
            break asks;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!(asks, ["pointer in Left 0.25", "pointer 7,3 b1 w0", "pointer out"]);
}

/// A Mac (or PC before `remote_input` is enabled for any device) advertises
/// `mirror.pointer` without `input.inject`: it still refuses `pointer.enter`
/// with `Denied` and prompts once, and once allowed, refuses with a clear
/// Accessibility reason until Accessibility trust is granted.
#[tokio::test(flavor = "multi_thread")]
async fn pointer_enter_prompts_without_input_inject_and_reports_accessibility_refusal() {
    use nectarlink_core::{ACCESSIBILITY_REQUIRED, ERR_ACCESSIBILITY_REQUIRED, PointerEdge};
    let mut sender = device_with("Windows", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut mac = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
    )
    .await;
    pair_qr(&mut sender, &mut mac).await;
    let (sender_id, mac_id) = (sender.node.device_id(), mac.node.device_id());

    // Even before `input.inject` is advertised, `remote_input` off denies and prompts once.
    assert!(matches!(sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    wait_for(&mut mac, "the remote input prompt", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == sender_id => Some(()),
        _ => None,
    })
    .await;

    // User turns on remote_input, but macOS Accessibility is not granted yet.
    mac.node.set_device_toggle(sender_id, "remote_input", true).unwrap();
    *mac.platform.pointer_enter_error.lock().unwrap() = Some(ACCESSIBILITY_REQUIRED.into());
    match sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await {
        Err(Error::Protocol(msg)) => {
            assert!(msg.contains(ERR_ACCESSIBILITY_REQUIRED), "missing error code in {msg:?}");
            assert!(msg.contains(ACCESSIBILITY_REQUIRED), "missing reason in {msg:?}");
        }
        other => panic!("expected accessibility refusal, got {other:?}"),
    }

    // Once Accessibility is granted, pointer.enter succeeds.
    *mac.platform.pointer_enter_error.lock().unwrap() = None;
    let screen = sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await.unwrap();
    assert_eq!((screen.width, screen.height), (1080, 2400));
}

/// A desktop advertising `mirror.pointer` only takes another PC's mouse, never
/// a phone's via the default-on `mirroring` toggle.
#[tokio::test(flavor = "multi_thread")]
async fn phone_cannot_use_pointer_control_on_desktop() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    let mut mac = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
    )
    .await;
    pair_qr(&mut phone, &mut mac).await;
    let (phone_id, mac_id) = (phone.node.device_id(), mac.node.device_id());

    assert!(matches!(phone.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    assert!(matches!(phone.node.pointer_where(mac_id).await, Err(Error::Denied)));
    phone.node.pointer_move(mac_id, PointerMove { dx: 10, dy: 5, buttons: 1, wheel: 0 }).await.unwrap();
    // Synchronize on a request/response round trip so any accepted move would have landed.
    assert!(matches!(phone.node.pointer_where(mac_id).await, Err(Error::Denied)));
    assert!(mac.platform.mirror_asks.lock().unwrap().is_empty());

    // Even when remote_input is enabled for the phone's touchpad, desktop pointer.* stays desktop-only.
    mac.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    assert!(matches!(phone.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await, Err(Error::Denied)));
    assert!(mac.platform.mirror_asks.lock().unwrap().is_empty());
}

/// `pointer.leave` is awaited on the receiver so a slow leave cannot clear a
/// subsequent `pointer.enter` session.
#[tokio::test(flavor = "multi_thread")]
async fn pointer_leave_completes_before_following_pointer_enter() {
    use nectarlink_core::PointerEdge;
    let mut sender = device_with("Windows", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut mac = device_with(
        "Mac",
        DeviceKind::Laptop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_POINTER],
    )
    .await;
    pair_qr(&mut sender, &mut mac).await;
    let (sender_id, mac_id) = (sender.node.device_id(), mac.node.device_id());
    mac.node.set_device_toggle(sender_id, "remote_input", true).unwrap();

    mac.platform.pointer_leave_delay_ms.store(60, std::sync::atomic::Ordering::Relaxed);
    sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.5).await.unwrap();
    sender.node.pointer_leave(mac_id).await.unwrap();
    sender.node.pointer_enter(mac_id, PointerEdge::Left, 0.25).await.unwrap();

    assert_eq!(
        *mac.platform.mirror_asks.lock().unwrap(),
        vec!["pointer in Left 0.5", "pointer out", "pointer in Left 0.25"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_pointer_where_does_not_block_pointer_moves() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_POINTER.into(),
                nectarlink_core::INPUT_INJECT.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.25).await {
            Ok(_) => break,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await
            }
            Err(e) => panic!("the mouse didn't go over: {e}"),
        }
    }

    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.pointer_where_barrier.lock().unwrap() = Some(barrier.clone());

    let pc_node = pc.node.clone();
    let where_task = tokio::spawn(async move { pc_node.pointer_where(phone_id).await });

    // Wait until the phone is blocked inside `pointer_where`.
    tokio::task::spawn_blocking({
        let barrier = barrier.clone();
        move || barrier.wait()
    })
    .await
    .unwrap();

    // A `pointer.move` sent while `pointer.where` is blocked still arrives.
    pc.node.pointer_move(phone_id, PointerMove { dx: 12, dy: -5, buttons: 0, wheel: 0 }).await.unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    let moved_arrived = loop {
        if phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "pointer 12,-5 b0 w0") {
            break true;
        }
        if tokio::time::Instant::now() >= deadline {
            break false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };

    // Release `pointer_where` before asserting so its worker thread never hangs.
    tokio::task::spawn_blocking(move || barrier.wait()).await.unwrap();
    assert!(moved_arrived, "pointer.move must not stall behind pointer.where");
    let at = with_timeout("pointer.where finishes", where_task).await.unwrap().expect("pointer position");
    assert_eq!((at.x, at.y), (0.0, 600.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pcs_mouse_goes_over_to_a_phone_that_takes_it() {
    use nectarlink_core::{PointerEdge, PointerMove};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    // A phone that doesn't offer it (no Elevated) is never asked.
    assert!(matches!(pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.5).await, Err(Error::Unsupported)));
    // With Elevated a phone also takes another phone's touchpad (#651): that
    // must not make it treat the PC's mouse as one PC driving another (#895).
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_POINTER.into(),
                nectarlink_core::INPUT_INJECT.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    let screen = loop {
        match pc.node.pointer_enter(phone_id, PointerEdge::Left, 0.25).await {
            Ok(screen) => break screen,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await
            }
            Err(e) => panic!("the mouse didn't go over: {e}"),
        }
    };
    assert_eq!((screen.width, screen.height, screen.scale), (1080, 2400, 2.0));
    assert!(matches!(pc.node.pointer_enter(phone_id, PointerEdge::Left, 2.0).await, Err(Error::Protocol(_))));

    pc.node.pointer_move(phone_id, PointerMove { dx: 10, dy: -4, buttons: 0, wheel: 0 }).await.unwrap();
    pc.node.pointer_move(phone_id, PointerMove { dx: 0, dy: 0, buttons: 1, wheel: 0 }).await.unwrap();
    pc.node.pointer_move(phone_id, PointerMove { dx: 0, dy: 0, buttons: 0, wheel: -1 }).await.unwrap();
    assert!(matches!(
        pc.node.pointer_move(phone_id, PointerMove { dx: 0, dy: 0, buttons: 9, wheel: 0 }).await,
        Err(Error::Protocol(_))
    ));
    let at = pc.node.pointer_where(phone_id).await.unwrap();
    assert_eq!((at.x, at.y), (0.0, 600.0));
    pc.node.pointer_leave(phone_id).await.unwrap();

    let wanted = [
        "pointer in Left 0.25",
        "pointer 10,-4 b0 w0",
        "pointer 0,0 b1 w0",
        "pointer 0,0 b0 w-1",
        "pointer out",
    ];
    let deadline = tokio::time::Instant::now() + WAIT;
    let asks = loop {
        let asks: Vec<String> = phone
            .platform
            .mirror_asks
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.starts_with("pointer"))
            .cloned()
            .collect();
        if asks.len() >= wanted.len() || tokio::time::Instant::now() >= deadline {
            break asks;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!(asks, wanted, "in order, and nothing invalid got through");

    // Mirroring turned off for this PC on the phone: the mouse can't come over.
    phone.node.set_device_toggle(pc.node.device_id(), "mirroring", false).unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match pc.node.pointer_enter(phone_id, PointerEdge::Right, 0.5).await {
            Err(Error::Denied) => break,
            other if tokio::time::Instant::now() >= deadline => panic!("still let in: {other:?}"),
            _ => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_looks_after_the_phones_apps() {
    use nectarlink_core::{AppManageError, app_manage};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let manage =
        |pkg: &'static str, action: &'static str| pc.node.manage_phone_app(phone_id, pkg.into(), action);

    // A phone that doesn't offer it (before 0.1.7): nothing reaches it.
    assert!(matches!(
        manage("com.example.chat", app_manage::FORCE_STOP).await,
        Err(AppManageError::Other(Error::Unsupported))
    ));

    // Elevated, without app windows (an Android Go phone): its apps still list.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![nectarlink_core::MIRROR_CAPTURE.into(), nectarlink_core::MIRROR_APP_MANAGE.into()],
        )
        .await;
    eventually("phone never offered mirror.apps.manage", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_MANAGE)
    })
    .await;

    // Turned-off apps only for a PC that asks for them.
    let apps = with_timeout("apps", pc.node.mirror_apps(phone_id)).await.unwrap();
    assert!(apps.iter().all(|a| !a.off), "{apps:?}");
    assert!(!apps.iter().any(|a| a.pkg == "com.example.radio"));
    let apps = with_timeout("apps with off", pc.node.mirror_apps_with_off(phone_id)).await.unwrap();
    let off: Vec<_> = apps.iter().filter(|a| a.off).map(|a| (a.pkg.as_str(), a.user_id)).collect();
    assert_eq!(off, [("com.example.radio", None)], "main user only");

    // Each action reaches the phone and comes back done; removing and
    // restoring wait for a phone that lists all its apps.
    let first_part: Vec<_> = app_manage::ACTIONS.into_iter().filter(|a| !app_manage::needs_all(a)).collect();
    for &action in &first_part {
        with_timeout(action, manage("com.example.chat", action)).await.unwrap();
    }
    let asks = phone.platform.mirror_asks.lock().unwrap().clone();
    for action in &first_part {
        let wanted = format!("manage {action} com.example.chat");
        assert!(asks.contains(&wanted), "{wanted}: {asks:?}");
    }
    for action in app_manage::NEEDS_ALL {
        assert!(matches!(
            manage("com.example.chat", action).await,
            Err(AppManageError::Other(Error::Unsupported))
        ));
    }
    assert!(matches!(pc.node.mirror_all_apps(phone_id).await, Err(Error::Unsupported)));

    // The phone's own refusals reach the PC as themselves.
    assert!(matches!(manage("com.example.locked", app_manage::OFF).await, Err(AppManageError::SwitchOff)));
    with_timeout("stop without the switch", manage("com.example.locked", app_manage::FORCE_STOP))
        .await
        .unwrap();
    assert!(matches!(
        manage("com.android.systemui", app_manage::FORCE_STOP).await,
        Err(AppManageError::Protected)
    ));
    assert!(matches!(
        manage("com.example.broken", app_manage::CLEAR_DATA).await,
        Err(AppManageError::Other(Error::Protocol(_)))
    ));

    // Bad packages and unknown actions never leave the PC.
    assert!(matches!(
        manage("not a package", app_manage::OFF).await,
        Err(AppManageError::Other(Error::Protocol(_)))
    ));
    assert!(matches!(
        manage("com.example.chat", "clear_cache").await,
        Err(AppManageError::Other(Error::Protocol(_)))
    ));
    assert!(!phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a.contains("not a package")
        || a.contains("clear_cache")
        || a.contains("remove")
        || a.contains("restore")));

    // A phone that lists every app (#762's second part): all of them,
    // marked, the main user's only, without icons...
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_APP_MANAGE.into(),
                nectarlink_core::MIRROR_APP_LIST_ALL.into(),
                "mirror.apps.uninstall".into(),
            ],
        )
        .await;
    eventually("phone never offered mirror.apps.all", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_LIST_ALL)
    })
    .await;
    let all = with_timeout("all apps", pc.node.mirror_all_apps(phone_id)).await.unwrap();
    let listed: Vec<_> =
        all.iter().map(|a| (a.label.as_str(), a.off, a.system, a.removed, a.no_launcher)).collect();
    assert_eq!(
        listed,
        [
            ("Bloat", false, true, true, false),
            ("Carrier", false, true, false, true),
            ("Chat", false, false, false, false),
            ("Radio", true, false, false, false),
        ]
    );
    assert!(all.iter().all(|a| a.icon.is_none() && a.user_id.is_none()));
    // ...while the usual list still holds only apps that open.
    let apps = with_timeout("apps again", pc.node.mirror_apps_with_off(phone_id)).await.unwrap();
    assert!(apps.iter().all(|a| !a.removed && !a.no_launcher && !a.system), "{apps:?}");
    // Removing and restoring reach it now, behind the same switch.
    for action in app_manage::NEEDS_ALL {
        with_timeout(action, manage("com.example.bloat", action)).await.unwrap();
        assert!(matches!(manage("com.example.locked", action).await, Err(AppManageError::SwitchOff)));
    }
    let asks = phone.platform.mirror_asks.lock().unwrap().clone();
    for action in app_manage::NEEDS_ALL {
        let wanted = format!("manage {action} com.example.bloat");
        assert!(asks.contains(&wanted), "{wanted}: {asks:?}");
    }

    // Mirroring off for that PC on the phone: refused before the phone's platform hears of it.
    // Turning mirroring off also stops any mirror session, so count only app requests.
    let manage_asks =
        || phone.platform.mirror_asks.lock().unwrap().iter().filter(|a| a.starts_with("manage ")).count();
    let before = manage_asks();
    phone.node.set_proximity_radio(nectarlink_core::ProximityRadio::Off);
    phone
        .node
        .set_proximity_settings(
            pc_id,
            nectarlink_core::ProximitySettings { control: true, ..Default::default() },
        )
        .unwrap();
    assert!(matches!(
        manage("com.example.chat", app_manage::CLEAR_DATA).await,
        Err(AppManageError::Other(Error::PhoneAway))
    ));
    assert!(matches!(
        pc.node.uninstall_phone_app(phone_id, "com.example.chat".into()).await,
        Err(Error::PhoneAway)
    ));
    assert_eq!(manage_asks(), before);
    phone.node.set_proximity_settings(pc_id, Default::default()).unwrap();
    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    assert!(matches!(
        manage("com.example.chat", app_manage::INFO).await,
        Err(AppManageError::Other(Error::Denied))
    ));
    assert!(matches!(pc.node.mirror_apps_with_off(phone_id).await, Err(Error::Denied)));
    assert!(matches!(pc.node.mirror_all_apps(phone_id).await, Err(Error::Denied)));
    assert_eq!(manage_asks(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_apps_open_in_windows_of_their_own() {
    use nectarlink_core::{MirrorInput, MirrorSend, PacketKind};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let app = |session: u32, app_user: Option<u32>| nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session,
        app: Some("com.example.chat".into()),
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    // Not Elevated yet: no apps, no app windows.
    assert!(pc.node.mirror_apps(phone_id).await.is_err());
    assert!(pc.node.mirror_start(phone_id, app(7, None)).await.is_err());

    // Bilateral capability gate (`mirror.app_profiles`):
    // 1. Old PC (no `mirror.app_profiles`) talking to new phone -> phone strips secondary profiles.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
                nectarlink_core::MIRROR_APP_PROFILES.into(),
            ],
        )
        .await;
    eventually("phone never advertised app_profiles", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_PROFILES)
    })
    .await;
    let old_pc_apps =
        with_timeout("apps without pc profile cap", pc.node.mirror_apps(phone_id)).await.unwrap();
    assert!(
        old_pc_apps.iter().all(|a| a.user_id.is_none()),
        "older PC must not receive secondary-profile duplicates: {old_pc_apps:?}"
    );

    // 2. New PC (`mirror.app_profiles`) talking to old phone (only `mirror.virtual_display`)
    // -> PC refuses `app_user` launch and filters secondary apps.
    pc.node
        .update_power(
            PowerLevel::NotApplicable,
            vec![nectarlink_core::MIRROR_VIEW.into(), nectarlink_core::MIRROR_APP_PROFILES.into()],
        )
        .await;
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![nectarlink_core::MIRROR_CAPTURE.into(), nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into()],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_APP_PROFILES)
        || pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_PROFILES)
    {
        assert!(tokio::time::Instant::now() < deadline, "caps did not settle");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let old_phone_apps =
        with_timeout("apps without phone profile cap", pc.node.mirror_apps(phone_id)).await.unwrap();
    assert!(old_phone_apps.iter().all(|a| a.user_id.is_none()));
    assert!(matches!(pc.node.mirror_start(phone_id, app(9, Some(999))).await, Err(Error::Unsupported)));
    // Nor does it open a notification's screen (`mirror.notification_link`, #879): a window
    // opened from one opens the app as from its icon, and an open one isn't sent any.
    let from_notification = nectarlink_core::MirrorStart {
        notification_key: Some("0|com.example.chat|4|null|10123".into()),
        ..app(5, None)
    };
    with_timeout("start from a notification", pc.node.mirror_start(phone_id, from_notification))
        .await
        .unwrap();
    assert!(matches!(
        pc.node.mirror_open_notification(phone_id, 5, "0|com.example.chat|4|null|10123".into()).await,
        Err(Error::Unsupported)
    ));

    // 3. Both offer `mirror.app_profiles`: main, work, and clone profiles appear cleanly.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
                nectarlink_core::MIRROR_APP_PROFILES.into(),
                nectarlink_core::MIRROR_NOTIFICATION_LINK.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_PROFILES)
        || !pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_NOTIFICATION_LINK)
    {
        assert!(tokio::time::Instant::now() < deadline, "phone app_profiles missing");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let apps = with_timeout("apps with both profile caps", pc.node.mirror_apps(phone_id)).await.unwrap();
    let listed: Vec<_> = apps
        .iter()
        .map(|a| (a.label.as_str(), a.user_id, a.profile_kind.as_deref(), a.icon.is_some()))
        .collect();
    assert_eq!(
        listed,
        [
            ("Chat", None, None, true),
            ("Chat", Some(10), Some("work"), true),
            ("Chat", Some(999), Some("clone"), true),
            ("Maps", None, None, false),
            ("notes", None, None, true),
        ],
        "by name and profile; duplicates, out-of-range users, and big icons handled"
    );

    // An app window is a session of its own; the screen's (0) can't have an app.
    assert!(pc.node.mirror_start(phone_id, app(0, None)).await.is_err());
    with_timeout("start cloned", pc.node.mirror_start(phone_id, app(9, Some(999)))).await.unwrap();
    let from_notification = nectarlink_core::MirrorStart {
        notification_key: Some("0|com.example.chat|4|null|10123".into()),
        ..app(7, None)
    };
    with_timeout("start", pc.node.mirror_start(phone_id, from_notification)).await.unwrap();
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 720,
        height: 1280,
        session: 7,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 10]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let session = wait_for(&mut pc, "showing", |e| match e {
        NodeEvent::Mirroring { session, on: true, .. } => Some(*session),
        _ => None,
    })
    .await;
    assert_eq!(session, 7);
    assert!(matches!(pc.node.mirror_resize(phone_id, 0, 800, 600, 100).await, Err(Error::Protocol(_))));
    assert!(matches!(pc.node.mirror_resize(phone_id, 7, 10, 600, 100).await, Err(Error::Protocol(_))));
    assert!(matches!(pc.node.mirror_resize(phone_id, 7, 1024, 768, 400).await, Err(Error::Protocol(_))));
    pc.node.mirror_resize(phone_id, 7, 1024, 768, 100).await.unwrap();
    assert!(matches!(
        pc.node.mirror_open_notification(phone_id, 0, "synthetic-key".into()).await,
        Err(Error::Protocol(_))
    ));
    pc.node.mirror_open_notification(phone_id, 7, "synthetic-key".into()).await.unwrap();
    pc.node.mirror_input(phone_id, 7, MirrorInput::Key { key: "back".into() }).await.unwrap();
    pc.node.mirror_keyframe(phone_id, 7).await;
    pc.node.mirror_stop(phone_id, 7).await;
    let ended = wait_for(&mut pc, "stopped", |e| match e {
        NodeEvent::Mirroring { session, on: false, .. } => Some(*session),
        _ => None,
    })
    .await;
    assert_eq!(ended, 7);
    // The phone handles some of these off the control stream, so give it a
    // moment to get to all of them.
    for wanted in [
        "start 1280 com.example.chat as 5",
        "start 1280 com.example.chat@999 as 9",
        "start 1280 com.example.chat as 7 from 0|com.example.chat|4|null|10123",
        "resize 7 1024x768",
        "open notification 7 synthetic-key",
        "Key(back) on 7",
        "keyframe 7",
        "stop 7",
    ] {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == wanted) {
            let asks = phone.platform.mirror_asks.lock().unwrap().clone();
            assert!(std::time::Instant::now() < deadline, "{wanted}: {asks:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["sink 7"]);

    // The app closes on the phone: its window's stream ends at once, even
    // with no more pictures to send.
    with_timeout("start again", pc.node.mirror_start(phone_id, app(8, None))).await.unwrap();
    let stream = Arc::new(with_timeout("open again", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 720,
        height: 1280,
        session: 8,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor())).await.unwrap();
    wait_for(&mut pc, "showing 8", |e| {
        matches!(e, NodeEvent::Mirroring { session: 8, on: true, .. }).then_some(())
    })
    .await;
    stream.close();
    wait_for(&mut pc, "ended 8", |e| {
        matches!(e, NodeEvent::Mirroring { session: 8, on: false, .. }).then_some(())
    })
    .await;

    // The app couldn't start: the phone says why, and the PC hears it before
    // the window ends (#760).
    with_timeout("start a third", pc.node.mirror_start(phone_id, app(9, None))).await.unwrap();
    let stream = Arc::new(with_timeout("open a third", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 720,
        height: 1280,
        session: 9,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor())).await.unwrap();
    wait_for(&mut pc, "showing 9", |e| {
        matches!(e, NodeEvent::Mirroring { session: 9, on: true, .. }).then_some(())
    })
    .await;
    let why = format!("  Error: Activity class does not exist. {}", "x".repeat(400));
    with_timeout("end with a reason", phone.node.mirror_end(pc_id, 9, Some(why))).await;
    stream.close();
    let mut reason = None;
    wait_for(&mut pc, "ended 9", |e| match e {
        NodeEvent::MirrorEnded { session: 9, reason: r, .. } => {
            reason = Some(r.clone());
            None
        }
        NodeEvent::Mirroring { session: 9, on: false, .. } => Some(()),
        _ => None,
    })
    .await;
    let reason = reason.expect("the reason comes first");
    assert!(reason.starts_with("Error: Activity class does not exist."), "{reason}");
    assert_eq!(reason.len(), 300, "cut to what mirror.stop carries");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_backs_up_texts_once_both_allow_it_and_keeps_each_once() {
    use nectarlink_core::backup::{self, BackupSet, Counts, Vault};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[backup::SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[backup::READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Off by default on the PC: nothing is asked.
    assert!(matches!(pc.node.backup_list(phone_id, BackupSet::Sms, 0, 10).await, Err(Error::Denied)));
    pc.node.set_device_toggle(phone_id, backup::TOGGLE, true).unwrap();
    // And on the phone: it refuses.
    assert!(matches!(
        with_timeout("refused", pc.node.backup_list(phone_id, BackupSet::Sms, 0, 10)).await,
        Err(Error::Denied)
    ));
    phone.node.set_device_toggle(pc_id, backup::TOGGLE, true).unwrap();

    let mut vault = Vault::in_memory(&PlainKeyProtector).unwrap();
    let mut pages = 0;
    let report =
        with_timeout("backup", backup::run(&pc.node, phone_id, &mut vault, |_| pages += 1)).await.unwrap();
    assert_eq!(report.added, Counts { sms: 250, mms: 1, calls: 0 });
    assert_eq!(report.skipped, vec![BackupSet::Calls], "the phone may not read its call log");
    assert_eq!(report.unread, 0, "a part the phone can't read doesn't hold the message back");
    assert!(report.failed.is_empty());
    assert!(pages >= 3, "{pages}");
    assert!(vault.last_backup().unwrap().is_some());

    // The picture came in pieces and is whole; the unreadable part is kept without its bytes.
    let mut picture = None;
    vault
        .for_each(BackupSet::Mms, |id, item| {
            assert_eq!(item.parts.len(), 3);
            assert!(item.parts[1].data && !item.parts[2].data);
            picture = Some(*id);
            Ok(())
        })
        .unwrap();
    let picture = picture.unwrap();
    let bytes = vault.part(&picture, 1).unwrap().unwrap();
    assert_eq!(bytes.len(), 700 * 1024);
    assert!(bytes.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
    assert_eq!(vault.part(&picture, 2).unwrap(), None);

    // A second backup keeps nothing twice.
    let again = with_timeout("again", backup::run(&pc.node, phone_id, &mut vault, |_| {})).await.unwrap();
    assert_eq!(again.added, Counts::default());
    assert_eq!(vault.counts().unwrap(), Counts { sms: 250, mms: 1, calls: 0 });

    // Texts failing don't stop picture messages, and the last backup's time stays.
    phone.platform.backup_texts_fail.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut fresh = Vault::in_memory(&PlainKeyProtector).unwrap();
    let partly =
        with_timeout("texts failing", backup::run(&pc.node, phone_id, &mut fresh, |_| {})).await.unwrap();
    assert_eq!(partly.failed, vec![BackupSet::Sms]);
    assert_eq!(partly.added, Counts { sms: 0, mms: 1, calls: 0 });
    assert!(!partly.complete());
    assert_eq!(fresh.last_backup().unwrap(), None, "not a whole backup");
    phone.platform.backup_texts_fail.store(false, std::sync::atomic::Ordering::Relaxed);

    // Texts also need Messages on at the phone.
    phone.node.set_device_toggle(pc_id, "messages", false).unwrap();
    let without =
        with_timeout("without texts", backup::run(&pc.node, phone_id, &mut vault, |_| {})).await.unwrap();
    assert_eq!(without.skipped, vec![BackupSet::Sms, BackupSet::Mms, BackupSet::Calls]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_reads_and_sends_texts_through_the_phone() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::SMS_SHOW]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::SMS_READ, nectarlink_core::SMS_SEND])
            .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let threads = with_timeout("threads", pc.node.sms_threads(phone_id, 3)).await.unwrap();
    assert_eq!(threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["0", "1", "2"]);

    // Paging back through a conversation.
    let latest = pc.node.sms_messages(phone_id, "1".into(), None, 10).await.unwrap();
    assert_eq!((latest[0].date, latest.len()), (99, 10));
    let older = pc.node.sms_messages(phone_id, "1".into(), Some(latest[9].date), 10).await.unwrap();
    assert_eq!(older[0].date, 89);

    let (mime, data) = pc.node.sms_part(phone_id, "p1".into()).await.unwrap();
    assert_eq!((mime.as_str(), data.as_slice()), ("image/jpeg", [1u8, 2, 3].as_slice()));

    pc.node.sms_send(phone_id, vec!["+15550100".into()], "On my way".into()).await.unwrap();
    assert_eq!(
        *phone.platform.texts.lock().unwrap(),
        [(vec!["+15550100".to_owned()], "On my way".to_owned())]
    );
    assert!(matches!(pc.node.sms_send(phone_id, vec![], "x".into()).await, Err(Error::Protocol(_))));

    // A phone that doesn't list its SIMs has none to pick, and a SIM named
    // anyway isn't sent: it texts on its default (#474).
    assert_eq!(with_timeout("no sims", pc.node.sms_sims(phone_id)).await.unwrap(), Default::default());
    let on_sim = |sim: &str| {
        pc.node.send_sms_on(phone_id, vec!["+15550100".into()], "Hi".into(), Vec::new(), Some(sim.into()))
    };
    with_timeout("text on a sim", on_sim("2")).await.unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last().map(|t| t.1.as_str()), Some("Hi"));

    // With `sms.sims`, the PC sees them and the phone texts on the one picked.
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
            ],
        )
        .await;
    let sims = loop {
        let sims = with_timeout("sims", pc.node.sms_sims(phone_id)).await.unwrap();
        if !sims.sims.is_empty() {
            break sims;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!((sims.sims.len(), sims.default.as_deref()), (2, Some("1")));
    with_timeout("text on sim 2", on_sim("2")).await.unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last().map(|t| t.1.as_str()), Some("Hi on 2"));

    // A group text (#720): never through a phone without `sms.group`, which
    // would text each number, and several numbers without `group` are still
    // a text to each, as before.
    let two = || vec!["+15550100".to_owned(), "+15550199".to_owned()];
    let texts_before = phone.platform.texts.lock().unwrap().len();
    assert!(!pc.node.peer_sends_group_sms(phone_id));
    let refused = pc.node.send_group_sms(phone_id, two(), "Dinner?".into(), Vec::new(), None).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert_eq!(phone.platform.texts.lock().unwrap().len(), texts_before, "nothing reached the phone");
    with_timeout("each", pc.node.send_sms_on(phone_id, two(), "Each".into(), Vec::new(), None))
        .await
        .unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last(), Some(&(two(), "Each".to_owned())));

    // Marking a conversation read is only for a phone that offers it.
    assert!(matches!(pc.node.sms_mark_read(phone_id, "3".into()).await, Err(Error::Unsupported)));
    assert!(phone.platform.marked_read.lock().unwrap().is_empty());
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
                nectarlink_core::SMS_MARK_READ.into(),
            ],
        )
        .await;
    loop {
        match with_timeout("mark read", pc.node.sms_mark_read(phone_id, "3".into())).await {
            Ok(()) => break,
            Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(e) => panic!("can't mark read: {e:?}"),
        }
    }
    assert_eq!(*phone.platform.marked_read.lock().unwrap(), ["3"]);

    // With `sms.group`, one group text on the SIM picked; one number alone is
    // a plain text.
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
                nectarlink_core::SMS_MARK_READ.into(),
                nectarlink_core::SMS_GROUP.into(),
            ],
        )
        .await;
    loop {
        match with_timeout(
            "group",
            pc.node.send_group_sms(phone_id, two(), "Dinner?".into(), Vec::new(), Some("2".into())),
        )
        .await
        {
            Ok(()) => break,
            Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(e) => panic!("no group text: {e:?}"),
        }
    }
    assert!(pc.node.peer_sends_group_sms(phone_id));
    assert_eq!(phone.platform.texts.lock().unwrap().last(), Some(&(two(), "group: Dinner? on 2".to_owned())));
    let alone = vec!["+15550100".to_owned()];
    with_timeout(
        "alone",
        pc.node.send_group_sms(phone_id, alone.clone(), "Just you".into(), Vec::new(), None),
    )
    .await
    .unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last(), Some(&(alone, "Just you".to_owned())));

    // A conversation is a number: nothing else goes to the phone.
    assert!(matches!(pc.node.sms_mark_read(phone_id, "3 OR 1=1".into()).await, Err(Error::Protocol(_))));
    assert_eq!(phone.platform.marked_read.lock().unwrap().len(), 1);

    // Marking unread and deleting are offered on their own: a phone that offers neither
    // (the helper isn't running) is asked for nothing.
    assert!(matches!(pc.node.sms_mark_unread(phone_id, "3".into(), None).await, Err(Error::Unsupported)));
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec![], Some(1_700_000_000_000)).await,
        Err(Error::Unsupported)
    ));
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
                nectarlink_core::SMS_MARK_READ.into(),
                nectarlink_core::SMS_MARK_UNREAD.into(),
                nectarlink_core::SMS_DELETE.into(),
            ],
        )
        .await;
    loop {
        match with_timeout("mark unread", pc.node.sms_mark_unread(phone_id, "3".into(), Some("mms:9".into())))
            .await
        {
            Ok(()) => break,
            Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(e) => panic!("can't mark unread: {e:?}"),
        }
    }
    pc.node.sms_mark_unread(phone_id, "3".into(), None).await.unwrap();
    assert_eq!(
        *phone.platform.marked_unread.lock().unwrap(),
        [("3".to_owned(), Some("mms:9".to_owned())), ("3".to_owned(), None)]
    );
    pc.node.sms_delete(phone_id, "4".into(), vec!["sms:7".into(), "mms:8".into()], None).await.unwrap();
    // A whole conversation, as far as the PC showed it.
    pc.node.sms_delete(phone_id, "5".into(), vec![], Some(1_700_000_000_000)).await.unwrap();
    // A whole conversation without that bound is never sent.
    assert!(matches!(pc.node.sms_delete(phone_id, "3".into(), vec![], None).await, Err(Error::Protocol(_))));
    // Nor named messages with one.
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec!["sms:7".into()], Some(1_700_000_000_000)).await,
        Err(Error::Protocol(_))
    ));
    assert_eq!(
        *phone.platform.deleted.lock().unwrap(),
        [
            ("4".to_owned(), vec!["sms:7".to_owned(), "mms:8".to_owned()], None),
            ("5".to_owned(), vec![], Some(1_700_000_000_000)),
        ]
    );
    // Only numbers reach the phone, and the PC never sends anything else.
    for bad in ["3 OR 1=1", "", "3;reboot"] {
        assert!(matches!(pc.node.sms_mark_unread(phone_id, bad.into(), None).await, Err(Error::Protocol(_))));
        assert!(matches!(
            pc.node.sms_delete(phone_id, bad.into(), vec![], Some(1_700_000_000_000)).await,
            Err(Error::Protocol(_))
        ));
    }
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec!["sms:1) OR (1=1".into()], None).await,
        Err(Error::Protocol(_))
    ));
    assert_eq!(phone.platform.deleted.lock().unwrap().len(), 2);
    // A phone whose messages refuse the delete says so, and the PC hears it as a failure.
    phone.platform.delete_refused.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec![], Some(1_700_000_000_000)).await,
        Err(Error::Protocol(_))
    ));
    phone.platform.delete_refused.store(false, std::sync::atomic::Ordering::Relaxed);

    // The phone says what changed.
    phone.node.sms_changed(Some("1".into())).await;
    let changed = wait_for(&mut pc, "a change", |e| match e {
        NodeEvent::SmsChanged { device, thread } if *device == phone_id => Some(thread.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed.as_deref(), Some("1"));

    // The phone's user turned messages off for this PC.
    phone.node.set_device_toggle(pc_id, "messages", false).unwrap();
    assert!(matches!(pc.node.sms_threads(phone_id, 3).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_show_on_the_pc_which_can_answer_them() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let ringing = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: Some("+15550100".into()),
        name: Some("Sam".into()),
        photo: Some(vec![0xff, 0xd8]),
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    // The call in `state` (a PC that just connected may hear the earlier
    // one again).
    async fn next_call(pc: &mut TestDevice, phone_id: nectarlink_core::DeviceId, state: &str) -> CallState {
        wait_for(pc, state, |e| match e {
            NodeEvent::Call { device, call } if *device == phone_id && call.state == state => {
                Some(call.clone())
            }
            _ => None,
        })
        .await
    }

    phone.node.call_changed(ringing.clone()).await.unwrap();
    assert_eq!(next_call(&mut pc, phone_id, "ringing").await, ringing);
    with_timeout("answer", pc.node.call_command(phone_id, "c1".into(), CallCommand::Answer)).await.unwrap();
    assert_eq!(*phone.platform.calls.lock().unwrap(), [("c1".to_owned(), CallCommand::Answer)]);
    // Only the call in progress.
    assert!(matches!(
        pc.node.call_command(phone_id, "c0".into(), CallCommand::Decline).await,
        Err(Error::NotFound)
    ));

    let active = CallState { state: "active".into(), photo: None, ..ringing.clone() };
    phone.node.call_changed(active.clone()).await.unwrap();
    next_call(&mut pc, phone_id, "active").await;
    // An answered call doesn't ring anymore, but can be hung up.
    assert!(matches!(
        pc.node.call_command(phone_id, "c1".into(), CallCommand::Silence).await,
        Err(Error::NotFound)
    ));
    // The volume works on any phone; mute needs one that controls the call.
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Volume(true)).await.unwrap();
    assert!(matches!(
        pc.node.call_command(phone_id, "c1".into(), CallCommand::Mute(true)).await,
        Err(Error::Unsupported)
    ));
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                "media.control".into(),
                nectarlink_core::CALLS_STATE.into(),
                nectarlink_core::CALLS_CONTROL.into(),
                nectarlink_core::CALLS_IN_CALL.into(),
            ],
        )
        .await;
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Mute(true)).await.unwrap();
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Dtmf('5')).await.unwrap();
    let seen: Vec<CallCommand> = phone.platform.calls.lock().unwrap().iter().map(|(_, c)| *c).collect();
    assert_eq!(seen[1..], [CallCommand::Volume(true), CallCommand::Mute(true), CallCommand::Dtmf('5')]);
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Decline).await.unwrap();

    let ended = CallState { state: "ended".into(), ..active };
    phone.node.call_changed(ended).await.unwrap();
    next_call(&mut pc, phone_id, "ended").await;
    assert!(matches!(
        pc.node.call_command(phone_id, "c1".into(), CallCommand::Decline).await,
        Err(Error::NotFound)
    ));

    // The phone's user turned calls off for this PC.
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    phone.node.call_changed(CallState { id: "c2".into(), ..ringing }).await.unwrap();
    assert!(matches!(
        pc.node.call_command(phone_id, "c2".into(), CallCommand::Answer).await,
        Err(Error::Denied)
    ));
}

/// #1348: a call whose end never reached the PC (the link dropped while it
/// ended) doesn't stay on the PC: hanging it up ends it there, and so does
/// the phone saying it has no call when it connects again.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_whose_end_was_lost_ends_on_the_pc() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let active = |id: &str| CallState {
        id: id.into(),
        state: "active".into(),
        incoming: true,
        number: Some("+15550100".into()),
        name: Some("Sam".into()),
        photo: None,
        missed: false,
        since: Some(1),
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    async fn next_call(pc: &mut TestDevice, phone_id: nectarlink_core::DeviceId, state: &str) -> CallState {
        wait_for(pc, state, |e| match e {
            NodeEvent::Call { device, call } if *device == phone_id && call.state == state => {
                Some(call.clone())
            }
            _ => None,
        })
        .await
    }

    // The call ends on the phone while its end can't reach the PC.
    phone.node.call_changed(active("c1")).await.unwrap();
    next_call(&mut pc, phone_id, "active").await;
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    phone.node.call_changed(CallState { state: "ended".into(), ..active("c1") }).await.unwrap();
    phone.node.set_device_toggle(pc_id, "calls", true).unwrap();
    // The phone has no such call: hanging up ends it on the PC.
    assert!(matches!(
        with_timeout("hang up", pc.node.call_command(phone_id, "c1".into(), CallCommand::Decline)).await,
        Err(Error::NotFound)
    ));
    let ended = next_call(&mut pc, phone_id, "ended").await;
    assert_eq!((ended.id.as_str(), ended.missed), ("c1", false));

    // Another call, and the phone goes away while it ends: it restarts with no call.
    phone.node.call_changed(active("c2")).await.unwrap();
    next_call(&mut pc, phone_id, "active").await;
    phone.node.shutdown().await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    wait_online_after_start(&mut phone, pc_id).await;
    // Connected again, it says it has no call: the one the PC knew of is over.
    let ended = next_call(&mut pc, phone_id, "ended").await;
    assert_eq!(ended.id, "c2");
}

/// A call in an app (#434): the phone reports it with the app's name, and a
/// PC answers and ends it without the phone offering control of its own
/// calls; a phone call's mute, keypad and silence don't apply.
#[tokio::test(flavor = "multi_thread")]
async fn app_calls_are_answered_without_phone_call_control() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    // Only calls.state: no permission to control phone calls.
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_STATE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let ringing = CallState {
        id: "app:1".into(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: Some("Sam".into()),
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: Some("WhatsApp".into()),
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(ringing.clone()).await.unwrap();
    let seen = wait_for(&mut pc, "the app call", |e| match e {
        NodeEvent::Call { device, call } if *device == phone_id => Some(call.clone()),
        _ => None,
    })
    .await;
    assert_eq!(seen.app.as_deref(), Some("WhatsApp"));

    for refused in [CallCommand::Silence, CallCommand::Mute(true), CallCommand::Dtmf('1')] {
        assert!(
            matches!(pc.node.call_command(phone_id, "app:1".into(), refused).await, Err(Error::Unsupported)),
            "{refused:?}"
        );
    }
    with_timeout("answer", pc.node.call_command(phone_id, "app:1".into(), CallCommand::Answer))
        .await
        .unwrap();
    phone
        .node
        .call_changed(CallState { state: "active".into(), since: Some(1), ..ringing.clone() })
        .await
        .unwrap();
    pc.node.call_command(phone_id, "app:1".into(), CallCommand::Volume(false)).await.unwrap();
    pc.node.call_command(phone_id, "app:1".into(), CallCommand::Decline).await.unwrap();
    let seen: Vec<CallCommand> = phone.platform.calls.lock().unwrap().iter().map(|(_, c)| *c).collect();
    assert_eq!(seen, [CallCommand::Answer, CallCommand::Volume(false), CallCommand::Decline]);

    // A phone call on the same phone still needs call control.
    phone
        .node
        .call_changed(CallState { id: "c9".into(), number: Some("+15550100".into()), app: None, ..ringing })
        .await
        .unwrap();
    assert!(matches!(
        pc.node.call_command(phone_id, "c9".into(), CallCommand::Answer).await,
        Err(Error::Unsupported)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn new_photos_reach_the_pc_and_come_when_asked() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let shot = phone.dir.path().join("Screenshot_1.png");
    let pixels = data(300_000, 7);
    std::fs::write(&shot, &pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:1".into(), shot);
    let photo = nectarlink_core::Photo {
        id: "media:1".into(),
        name: "Screenshot_1.png".into(),
        size: pixels.len() as u64,
        taken: 1_790_000_000,
        screenshot: true,
        thumb: tiny_jpeg(b'1'),
    };

    phone.node.photo_taken(photo.clone()).await.unwrap();
    let got = wait_for(&mut pc, "the photo", |e| match e {
        NodeEvent::PhotoAdded { device, photo } if *device == phone_id => Some(photo.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got, photo);

    // The PC asks for it: it comes as a transfer.
    let id = with_timeout("fetch", pc.node.fetch_photo(phone_id, "media:1".into())).await.unwrap();
    let saved = wait_transfer(&mut pc, &id, "the photo", saved).await;
    assert_eq!(std::fs::read(&saved[0]).unwrap(), pixels);

    // Asked only to show it, the PC says what it can show, and a format it
    // can't comes as a JPEG. Asked to keep it, the phone hears nothing of it.
    let heic = phone.dir.path().join("IMG_2.HEIC");
    std::fs::write(&heic, &pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:2".into(), heic);
    let shows = vec!["JPG".to_owned(), "png".to_owned(), "../bad".to_owned()];
    let id = with_timeout("to show", pc.node.fetch_photo_to_show(phone_id, "media:2".into(), shows))
        .await
        .unwrap();
    let shown = wait_transfer(&mut pc, &id, "the photo to show", crate::saved).await;
    assert_eq!(shown[0].file_name().unwrap(), "IMG_2.jpg");
    let id =
        with_timeout("to show", pc.node.fetch_photo_to_show(phone_id, "media:1".into(), vec!["png".into()]))
            .await
            .unwrap();
    let shown = wait_transfer(&mut pc, &id, "a photo it shows", crate::saved).await;
    assert_eq!(shown[0].extension().unwrap(), "png", "shown as it is");
    assert_eq!(
        *phone.platform.photo_shows.lock().unwrap(),
        [vec![], vec!["jpg".to_owned(), "png".to_owned()], vec!["png".to_owned()]]
    );
    phone.platform.photos.lock().unwrap().remove("media:2");

    // Only announced photos can be asked for.
    assert!(matches!(pc.node.fetch_photo(phone_id, "media:2".into()).await, Err(Error::NotFound)));
    // The phone's user turned photos off for this PC: nothing more comes.
    phone.node.set_device_toggle(pc_id, "photos", false).unwrap();
    assert!(matches!(pc.node.fetch_photo(phone_id, "media:1".into()).await, Err(Error::Denied)));
    // An oversized preview costs the preview, not the photo: it goes without one.
    let big = nectarlink_core::Photo {
        thumb: vec![0; nectarlink_core::PHOTO_MAX_THUMB_BYTES + 1],
        ..photo.clone()
    };
    assert!(phone.node.photo_taken(big).await.is_ok());
    // A photo whose name can't be valid still isn't.
    let bad = nectarlink_core::Photo { name: "../x.jpg".into(), ..photo };
    assert!(phone.node.photo_taken(bad).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn files_need_the_toggle_and_can_be_cancelled() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();

    // The phone doesn't take files from this PC.
    phone.node.set_device_toggle(pc_id, "files", false).unwrap();
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "a.txt", b"a")]).await.unwrap();
    let state =
        wait_transfer(&mut pc, &id, "refused", |t| t.state.is_finished().then(|| t.state.clone())).await;
    assert_eq!(state, TransferState::Failed(TransferFailure::Denied));
    phone.node.set_device_toggle(pc_id, "files", true).unwrap();
    // This PC doesn't send files to the phone.
    pc.node.set_device_toggle(phone_id, "files", false).unwrap();
    assert!(matches!(
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "b.txt", b"b")]).await,
        Err(Error::Denied)
    ));
    pc.node.set_device_toggle(phone_id, "files", true).unwrap();

    // Cancelled by the receiver as soon as bytes flow.
    let big = data(64 * 1024 * 1024, 2);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "big.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &id, "receiving", |t| {
        (t.state == TransferState::Running && t.done > 0).then_some(())
    })
    .await;
    phone.node.cancel_transfer(&id);
    let on_phone =
        wait_transfer(&mut phone, &id, "cancelled here", |t| t.state.is_finished().then(|| t.state.clone()))
            .await;
    let on_pc =
        wait_transfer(&mut pc, &id, "cancelled there", |t| t.state.is_finished().then(|| t.state.clone()))
            .await;
    assert_eq!((on_phone, on_pc), (TransferState::Cancelled, TransferState::Cancelled));
    assert!(!phone.dir.path().join("received").join("big.bin").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn transfers_resume_after_the_receiver_restarts() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let big = data(96 * 1024 * 1024, 3);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "big.bin", &big)]).await.unwrap();

    // The phone goes away part way through.
    let before = wait_transfer(&mut phone, &id, "receiving", |t| (t.done > 0).then_some(t.done)).await;
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let part_path = incoming_part_dir(dir.path(), pc_id, &id).join("0.part");
    let interrupted = std::fs::metadata(&part_path).unwrap().len();
    assert!(interrupted >= before && interrupted < big.len() as u64, "{interrupted} of {}", big.len());
    wait_transfer(&mut pc, &id, "waiting for the phone", |t| {
        (t.state == TransferState::Waiting).then_some(())
    })
    .await;

    // Back again: the transfer continues where it stopped.
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    let resumed_at =
        wait_transfer(&mut phone, &id, "resumed", |t| (t.state == TransferState::Running).then_some(t.done))
            .await;
    assert!(resumed_at >= interrupted, "resumed at {resumed_at}, had {interrupted}");
    let received = wait_transfer(&mut phone, &id, "received", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    wait_transfer(&mut pc, &id, "sent", saved).await;
    let _ = pc_id;
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_rpc_does_not_block_control_stream() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let file = phone.dir.path().join("IMG_1.jpg");
    let pixels = b"jpeg-bytes";
    std::fs::write(&file, pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:1".into(), file);
    let photo = nectarlink_core::Photo {
        id: "media:1".into(),
        name: "IMG_1.jpg".into(),
        size: pixels.len() as u64,
        taken: 1_790_000_000,
        screenshot: true,
        thumb: tiny_jpeg(b'1'),
    };
    phone.node.photo_taken(photo).await.unwrap();
    wait_for(&mut pc, "the photo", |e| match e {
        NodeEvent::PhotoAdded { device, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.photo_barrier.lock().unwrap() = Some(barrier.clone());

    let pc_node = pc.node.clone();
    let get_task = tokio::spawn(async move { pc_node.fetch_photo(phone_id, "media:1".into()).await });

    // Wait until the phone's `open_photo` is blocked inside `photos.get`.
    tokio::task::spawn_blocking({
        let barrier = barrier.clone();
        move || barrier.wait()
    })
    .await
    .unwrap();

    // While `photos.get` is stuck, another control-stream RPC still completes.
    with_timeout("ring while photos.get is blocked", pc.node.ring(phone_id, true))
        .await
        .expect("ring succeeds without waiting for photos.get");

    // Release `open_photo` so `photos.get` finishes cleanly.
    tokio::task::spawn_blocking(move || barrier.wait()).await.unwrap();
    let transfer_id = with_timeout("photos.get finishes", get_task).await.unwrap().expect("photo sent");
    wait_transfer(&mut pc, &transfer_id, "photo received", saved).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn call_log_and_dial_work_and_respect_permissions_and_toggles() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_LOG]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let page1 = with_timeout("call log page 1", pc.node.call_log(phone_id, None, 3)).await.unwrap();
    assert_eq!(page1.len(), 3);
    assert_eq!((&*page1[0].id, &*page1[0].direction, page1[0].date), ("log:4", "incoming", 4));
    assert_eq!(page1[0].photo.as_deref(), Some(&[0xff, 0xd8][..]));
    // Entry 3 had an oversized photo: kept without its photo.
    assert_eq!((&*page1[1].id, &*page1[1].direction, page1[1].photo.as_ref()), ("log:3", "rejected", None));
    assert_eq!((&*page1[2].id, &*page1[2].direction), ("log:2", "missed"));

    let page2 = with_timeout("call log page 2", pc.node.call_log(phone_id, Some(2), 3)).await.unwrap();
    assert_eq!(page2.iter().map(|e| e.date).collect::<Vec<_>>(), [1, 0]);

    phone.node.call_log_changed().await;
    wait_for(&mut pc, "call log changed", |e| match e {
        NodeEvent::CallLogChanged { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Without `call.dial` on the phone, dialing from the PC is refused as unsupported.
    assert!(matches!(pc.node.call_dial(phone_id, "+15550100".into(), None).await, Err(Error::Unsupported)));

    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                "media.control".into(),
                nectarlink_core::CALLS_LOG.into(),
                nectarlink_core::CALLS_DIAL.into(),
            ],
        )
        .await;
    wait_for(&mut pc, "call.dial unlocked", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("calls.dial") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    with_timeout("dial", pc.node.call_dial(phone_id, "+15550100".into(), None)).await.unwrap();
    assert_eq!(*phone.platform.dialed.lock().unwrap(), ["+15550100"]);

    // A phone that doesn't list its SIMs has none to pick, and a SIM the PC
    // names anyway isn't sent: it dials on its own default.
    assert_eq!(with_timeout("no sims", pc.node.call_sims(phone_id)).await.unwrap(), Default::default());
    with_timeout("dial on a sim", pc.node.call_dial(phone_id, "+15550101".into(), Some("2".into())))
        .await
        .unwrap();
    assert_eq!(phone.platform.dialed.lock().unwrap().last().map(String::as_str), Some("+15550101"));

    // With `call.sims`, the PC sees the SIMs and the phone dials on the one picked.
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                "media.control".into(),
                nectarlink_core::CALLS_LOG.into(),
                nectarlink_core::CALLS_DIAL.into(),
                nectarlink_core::CALLS_SIMS.into(),
            ],
        )
        .await;
    let sims = loop {
        let sims = with_timeout("sims", pc.node.call_sims(phone_id)).await.unwrap();
        if !sims.sims.is_empty() {
            break sims;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!(
        sims.sims.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(),
        ["SIM 1 · Airtel", "SIM 2 · Jio"]
    );
    with_timeout("dial on sim 2", pc.node.call_dial(phone_id, "+15550102".into(), Some("2".into())))
        .await
        .unwrap();
    assert_eq!(phone.platform.dialed.lock().unwrap().last().map(String::as_str), Some("+15550102 on 2"));

    // Turning `calls` off for this PC blocks both call log and dialing.
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    assert!(matches!(pc.node.call_log(phone_id, None, 3).await, Err(Error::Denied)));
    assert!(matches!(pc.node.call_dial(phone_id, "+15550100".into(), None).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn contacts_list_search_page_and_respect_permissions_and_toggles() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CONTACTS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Without `contacts.read` on the phone, listing contacts is unsupported.
    assert!(matches!(pc.node.contacts(phone_id, None, 0, 10).await, Err(Error::Unsupported)));

    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), nectarlink_core::CONTACTS_READ.into()],
        )
        .await;
    wait_for(&mut pc, "contacts.read unlocked", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("contacts.read") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    let first_two = with_timeout("contacts page 1", pc.node.contacts(phone_id, None, 0, 2)).await.unwrap();
    assert_eq!(first_two.len(), 2);
    assert_eq!((&*first_two[0].name, first_two[0].starred), ("Sam Rivera", true));
    assert_eq!(first_two[0].photo.as_deref(), Some(&[0xff, 0xd8][..]));
    // Oversized photo on c2 was stripped rather than dropping the contact.
    assert_eq!((&*first_two[1].name, first_two[1].photo.as_ref()), ("Alex Chen", None));

    let rest = with_timeout("contacts page 2", pc.node.contacts(phone_id, None, 2, 10)).await.unwrap();
    assert_eq!(rest.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Jordan Patel", "Priya Nair"]);

    let searched = with_timeout("contacts search", pc.node.contacts(phone_id, Some("patel".into()), 0, 10))
        .await
        .unwrap();
    assert_eq!(searched.len(), 1);
    assert_eq!(searched[0].name, "Jordan Patel");

    phone.node.contacts_changed().await;
    wait_for(&mut pc, "contacts changed", |e| match e {
        NodeEvent::ContactsChanged { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Turning `contacts` off for this PC refuses contact queries.
    phone.node.set_device_toggle(pc_id, "contacts", false).unwrap();
    assert!(matches!(pc.node.contacts(phone_id, None, 0, 10).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn gallery_albums_paging_thumbs_download_and_toggles() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Without `photos.read` on the phone, gallery queries are unsupported.
    assert!(matches!(pc.node.photo_albums(phone_id).await, Err(Error::Unsupported)));
    assert!(matches!(pc.node.photo_list(phone_id, None, None, 10).await, Err(Error::Unsupported)));
    assert!(matches!(pc.node.photo_thumbs(phone_id, vec!["media:4".into()]).await, Err(Error::Unsupported)));

    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), nectarlink_core::PHOTOS_READ.into()],
        )
        .await;
    wait_for(&mut pc, "photos.read unlocked", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("files.recent_photos") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Albums list.
    let albums = with_timeout("albums", pc.node.photo_albums(phone_id)).await.unwrap();
    assert_eq!(albums.len(), 2);
    assert_eq!((&*albums[0].id, &*albums[0].name, albums[0].count), ("cam", "Camera", 3));
    assert_eq!(albums[0].cover.as_deref(), Some("media:4"));
    assert_eq!((&*albums[1].id, &*albums[1].name, albums[1].count), ("shots", "Screenshots", 2));

    // Paging all items newest-first; an item sharing the last one's date
    // still comes on the next page.
    let page1 = with_timeout("list page 1", pc.node.photo_list(phone_id, None, None, 2)).await.unwrap();
    assert_eq!(page1.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["media:4", "media:3"]);
    let last = Some((page1[1].date, page1[1].id.clone()));
    let page2 = with_timeout("list page 2", pc.node.photo_list(phone_id, None, last, 2)).await.unwrap();
    assert_eq!(page2.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["media:2", "media:1"]);
    assert_eq!(page2[0].duration, Some(14));

    // Filtering by album.
    let shots = with_timeout("list album", pc.node.photo_list(phone_id, Some("shots".into()), None, 10))
        .await
        .unwrap();
    assert_eq!(shots.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["media:3", "media:0"]);

    // Deleting asks the phone and reports how many went; nonsense IDs never leave the PC.
    let ids = vec!["media:4".to_owned(), "gone".to_owned(), "../bad id".to_owned()];
    assert_eq!(pc.node.photos_delete(phone_id, ids).await.unwrap(), 1);
    // A larger selection is split into batches and their counts are added.
    let ids = (0..50).map(|i| format!("media:{i}")).collect();
    assert_eq!(pc.node.photos_delete(phone_id, ids).await.unwrap(), 50);
    // A peer cannot report more deleted items than were requested.
    let result = pc.node.photos_delete(phone_id, vec!["overcount".into()]).await;
    assert!(matches!(result, Err(Error::Protocol(msg)) if msg == "invalid photo delete count"));
    // Batch thumbnails (oversized or missing ones are skipped without failing the batch).
    let thumbs = with_timeout(
        "thumbs",
        pc.node.photo_thumbs(
            phone_id,
            vec!["media:4".into(), "oversized".into(), "gone".into(), "media:2".into()],
        ),
    )
    .await
    .unwrap();
    assert_eq!(thumbs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["media:4", "media:2"]);
    assert_eq!(thumbs[0].data, tiny_jpeg(b'4'));
    assert_eq!(thumbs[1].data, tiny_jpeg(b'2'));

    // Multi-file download via `fetch_photos`.
    let img4 = phone.dir.path().join("IMG_4.jpg");
    let vid2 = phone.dir.path().join("VID_2.mp4");
    let bytes4 = data(50_000, 11);
    let bytes2 = data(120_000, 12);
    std::fs::write(&img4, &bytes4).unwrap();
    std::fs::write(&vid2, &bytes2).unwrap();
    {
        let mut map = phone.platform.photos.lock().unwrap();
        map.insert("media:4".into(), img4);
        map.insert("media:2".into(), vid2);
    }
    let tid = with_timeout(
        "fetch_photos",
        pc.node.fetch_photos(phone_id, vec!["media:4".into(), "media:2".into()]),
    )
    .await
    .unwrap();
    let files = wait_transfer(&mut pc, &tid, "gallery files", saved).await;
    assert_eq!(files.len(), 2);
    assert_eq!(std::fs::read(&files[0]).unwrap(), bytes4);
    assert_eq!(std::fs::read(&files[1]).unwrap(), bytes2);

    // A backup's download is saved the same way but leaves nothing in the Timeline.
    let quiet =
        with_timeout("fetch_photos_quietly", pc.node.fetch_photos_quietly(phone_id, vec!["media:4".into()]))
            .await
            .unwrap();
    let quiet_files = wait_transfer(&mut pc, &quiet, "backup file", saved).await;
    assert_eq!(std::fs::read(&quiet_files[0]).unwrap(), bytes4);
    let timeline =
        pc.node.timeline_page(&nectarlink_core::TimelineQuery { limit: 50, ..Default::default() }).unwrap();
    let refs: Vec<_> = timeline.entries.iter().filter_map(|e| e.ref_id.as_deref()).collect();
    assert!(refs.contains(&tid.as_str()), "the gallery download is in the Timeline");
    assert!(!refs.contains(&quiet.as_str()), "the backup download isn't");

    // `photos.changed` notification.
    phone.node.photos_changed().await;
    wait_for(&mut pc, "photos changed", |e| match e {
        NodeEvent::PhotosChanged { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Turning `photos` toggle off on the phone blocks albums, list, thumbs, and download.
    phone.node.set_device_toggle(pc_id, "photos", false).unwrap();
    assert!(matches!(pc.node.photo_albums(phone_id).await, Err(Error::Denied)));
    assert!(matches!(pc.node.photo_list(phone_id, None, None, 10).await, Err(Error::Denied)));
    assert!(matches!(pc.node.photo_thumbs(phone_id, vec!["media:4".into()]).await, Err(Error::Denied)));
    assert!(matches!(pc.node.fetch_photos(phone_id, vec!["media:4".into()]).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_input_needs_toggle_and_delivers_motion_keys_and_slides() {
    use nectarlink_core::{
        ButtonAction, INPUT_INJECT, KeyMod, MouseButton, RemoteInput, SlideAction, remote_keys,
    };

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Without `input.inject` on the PC, remote input is unsupported.
    assert!(matches!(phone.node.remote_check(pc_id).await, Err(Error::Unsupported)));
    assert!(matches!(
        phone
            .node
            .remote_input(
                pc_id,
                RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click }
            )
            .await,
        Err(Error::Unsupported)
    ));

    // The PC announces `input.inject`.
    pc.node.update_power(PowerLevel::NotApplicable, vec!["media.control".into(), INPUT_INJECT.into()]).await;
    wait_for(&mut phone, "input.remote available on phone", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.remote") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // On the PC, `remote_input` is off by default: the first ask is refused and
    // triggers the one-time prompt event on the PC.
    let toggles = pc.node.device_toggles(phone_id).unwrap();
    assert!(toggles.contains(&("remote_input", false)));
    assert!(matches!(phone.node.remote_check(pc_id).await, Err(Error::Denied)));
    wait_for(&mut pc, "remote input prompt", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // While the toggle is off, discrete and datagram inputs are both refused.
    assert!(matches!(
        phone
            .node
            .remote_input(
                pc_id,
                RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click }
            )
            .await,
        Err(Error::Denied)
    ));
    assert!(matches!(
        phone.node.remote_input(pc_id, RemoteInput::Move { dx: 10.0, dy: 20.0 }).await,
        Err(Error::Denied)
    ));
    phone.node.remote_move(pc_id, 10.0, 20.0).await.unwrap();
    // Nothing to wait on for input that is dropped: give it time to land.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(pc.platform.remote_inputs.lock().unwrap().is_empty(), "nothing injected while toggle is off");

    // The PC user enables `remote_input` for this phone.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    with_timeout("remote_check allowed", phone.node.remote_check(pc_id)).await.unwrap();

    // Pointer motion (datagram), buttons, drag, scroll, text, keys, slides, and laser.
    phone.node.remote_move(pc_id, 18.5, -12.0).await.unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        if pc.platform.remote_inputs.lock().unwrap().contains(&RemoteInput::Move { dx: 18.5, dy: -12.0 }) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for move datagram");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let events = vec![
        RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click },
        RemoteInput::Button { button: MouseButton::Right, action: ButtonAction::Click },
        RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Down },
        RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Up },
        RemoteInput::Scroll { dx: 0.0, dy: -3.0 },
        RemoteInput::Text { text: "Hello NectarLink 🐝".into() },
        RemoteInput::Key { key: remote_keys::ENTER.into(), mods: vec![] },
        RemoteInput::Key { key: "c".into(), mods: vec![KeyMod::Ctrl] },
        RemoteInput::Key { key: remote_keys::COPY.into(), mods: vec![] },
        RemoteInput::Slide { action: SlideAction::Next },
        RemoteInput::Slide { action: SlideAction::Previous },
        RemoteInput::Slide { action: SlideAction::Black },
    ];
    for ev in &events {
        with_timeout("remote_input", phone.node.remote_input(pc_id, ev.clone())).await.unwrap();
    }
    with_timeout("laser off", phone.node.remote_laser(pc_id, false, 0.0, 0.0)).await.unwrap();

    let recorded = pc.platform.remote_inputs.lock().unwrap().clone();
    for ev in &events {
        assert!(recorded.contains(ev), "missing {ev:?} in {recorded:?}");
    }
    assert!(recorded.contains(&RemoteInput::Laser { on: false, x: 0.0, y: 0.0 }));

    // Voice typing rewrites what it typed: the phone sends a backspace for each
    // character it replaces, then the new text, each as soon as the last is
    // answered. None of it may be refused (GitHub #52).
    pc.platform.remote_inputs.lock().unwrap().clear();
    let backspace = RemoteInput::Key { key: remote_keys::BACKSPACE.into(), mods: vec![] };
    let rewrite = RemoteInput::Text { text: "नमस्ते, how are you doing today".into() };
    for _ in 0..80 {
        with_timeout("backspace", phone.node.remote_input(pc_id, backspace.clone())).await.unwrap();
    }
    with_timeout("rewritten text", phone.node.remote_input(pc_id, rewrite.clone())).await.unwrap();
    let recorded = pc.platform.remote_inputs.lock().unwrap().clone();
    let mut expected = vec![backspace; 80];
    expected.push(rewrite);
    assert_eq!(recorded, expected, "every backspace and the text arrive, in order");

    // Invalid inputs are rejected.
    assert!(
        phone
            .node
            .remote_input(pc_id, RemoteInput::Key { key: "unknown_key".into(), mods: vec![] })
            .await
            .is_err()
    );
    assert!(phone.node.remote_move(pc_id, 99999.0, 0.0).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn gamepad_goes_to_pcs_that_offer_it_reliably_or_by_datagram() {
    use std::sync::atomic::Ordering;

    use nectarlink_core::{INPUT_GAMEPAD, INPUT_INJECT, PadState, RemoteInput};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    let pad = PadState {
        buttons: PadState::A | PadState::RB,
        lt: 200,
        lx: -20000,
        ry: 12000,
        ..PadState::default()
    };

    // A PC with the mouse and keyboard but no controller (an older one, or a Mac).
    pc.node.update_power(PowerLevel::NotApplicable, vec![INPUT_INJECT.into()]).await;
    wait_for(&mut phone, "input.remote available on phone", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.remote") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert!(matches!(phone.node.remote_pad(pc_id, pad).await, Err(Error::Unsupported)));
    assert!(matches!(
        phone.node.remote_input(pc_id, RemoteInput::Pad { pad }).await,
        Err(Error::Unsupported)
    ));

    pc.node.update_power(PowerLevel::NotApplicable, vec![INPUT_INJECT.into(), INPUT_GAMEPAD.into()]).await;
    wait_for(&mut phone, "input.gamepad available on phone", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.gamepad") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Reliable: the PC waits for the controller and says how it went.
    with_timeout("reliable pad", phone.node.remote_input(pc_id, RemoteInput::Pad { pad })).await.unwrap();
    assert_eq!(pc.platform.remote_pads.lock().unwrap().as_slice(), &[(Some(pad), true)]);

    // By datagram: never waits.
    let moved = PadState { lx: 32767, ..pad };
    phone.node.remote_pad(pc_id, moved).await.unwrap();
    eventually("the pad datagram", || {
        pc.platform.remote_pads.lock().unwrap().contains(&(Some(moved), false))
    })
    .await;
    // None of it went in as mouse or keyboard input.
    assert!(pc.platform.remote_inputs.lock().unwrap().is_empty());

    // Unplugging is reliable.
    with_timeout("pad off", phone.node.remote_input(pc_id, RemoteInput::PadOff)).await.unwrap();
    assert_eq!(pc.platform.remote_pads.lock().unwrap().last(), Some(&(None, true)));

    // No driver on the PC: the phone hears it's unsupported, to say what to install.
    pc.platform.pad_driver_missing.store(true, Ordering::SeqCst);
    assert!(matches!(
        with_timeout("pad without driver", phone.node.remote_input(pc_id, RemoteInput::Pad { pad })).await,
        Err(Error::Unsupported)
    ));
    pc.platform.pad_driver_missing.store(false, Ordering::SeqCst);

    // Remote input turned off for this phone: refused like the rest.
    pc.node.set_device_toggle(phone_id, "remote_input", false).unwrap();
    assert!(matches!(
        with_timeout("pad while off", phone.node.remote_input(pc_id, RemoteInput::Pad { pad })).await,
        Err(Error::Denied)
    ));
    // A button the Xbox layout doesn't have never leaves the phone.
    let bad = PadState { buttons: 0x0800, ..PadState::default() };
    assert!(phone.node.remote_pad(pc_id, bad).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn linux_unlock_round_trip_binds_the_paired_devices_and_account() {
    use nectarlink_core::DeviceId;
    use nectarlink_protocol::{
        LinuxUnlockChallenge,
        messages::linux_unlock::{CAP_KEY, CAP_PC},
    };
    use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["unlock.key"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let challenge = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [0x45; 32] };

    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Unsupported)));
    phone.node.update_power(PowerLevel::Basic, vec![CAP_KEY.into()]).await;
    eventually("Linux phone capability", || pc.node.peer_offers(phone_id, CAP_KEY)).await;

    let enroll = || pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee");
    assert!(matches!(enroll().await, Err(Error::Denied)));
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    // The PC's own switch refused, and it can say so (#808).
    assert_eq!(
        pc.node.linux_unlock_refusal(phone_id).unwrap(),
        Some(nectarlink_core::linux_unlock::Refusal::Off)
    );
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    assert!(matches!(enroll().await, Err(Error::Denied)));
    // Now the PC's checks pass: the phone refused (its switch is still off).
    assert_eq!(pc.node.linux_unlock_refusal(phone_id).unwrap(), None);
    assert_eq!(
        phone.node.linux_unlock_refusal(pc_id).unwrap(),
        Some(nectarlink_core::linux_unlock::Refusal::Off)
    );
    assert!(phone.platform.linux_unlock_asks.lock().unwrap().is_empty());
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    assert!(pc.node.linux_unlock_enroll(phone_id, 0, "root").await.is_err());
    assert!(matches!(
        pc.node.linux_unlock_sign(LinuxUnlockChallenge { uid: 0, ..challenge }).await,
        Err(Error::Denied)
    ));
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::NotFound)));
    assert!(matches!(
        pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bad\nlabel").await,
        Err(Error::Protocol(_))
    ));

    let key = with_timeout("Linux unlock enrollment", enroll()).await.unwrap();
    let asks = phone.platform.linux_unlock_asks.lock().unwrap().clone();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].pc_name, "Desktop");
    assert_eq!(asks[0].user_name, "bee");
    assert_eq!(asks[0].uid, challenge.uid);
    assert!(!asks[0].timeout.is_zero());
    assert!(asks[0].timeout < Duration::from_secs(90));
    let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key);
    let signature = with_timeout("Linux unlock signing", pc.node.linux_unlock_sign(challenge)).await.unwrap();
    key.verify(&challenge.signing_bytes(), &signature).unwrap();

    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let mut cancelled = Box::pin(pc.node.linux_unlock_sign(challenge));
    tokio::select! {
        result = &mut cancelled => panic!("first unlock finished before cancellation: {result:?}"),
        started = wait_started => started.unwrap(),
    };
    drop(cancelled);
    let retry_challenge = LinuxUnlockChallenge { nonce: [0x58; 32], ..challenge };
    let retry = with_timeout("cancelled phone prompt releases the slot", async {
        loop {
            match pc.node.linux_unlock_sign(retry_challenge).await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result,
            }
        }
    })
    .await;
    let _ = resume.send(());
    let retry = retry.unwrap();
    key.verify(&retry_challenge.signing_bytes(), &retry).unwrap();

    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_enrollment_pause.lock().unwrap() = Some((started, wait_resume));
    let mut cancelled = Box::pin(enroll());
    tokio::select! {
        result = &mut cancelled => panic!("enrollment finished before cancellation: {result:?}"),
        started = wait_started => started.unwrap(),
    };
    drop(cancelled);
    let retry_signature = with_timeout("signing after cancelled enrollment", async {
        loop {
            match pc.node.linux_unlock_sign(retry_challenge).await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result.unwrap(),
            }
        }
    })
    .await;
    drop(resume);
    key.verify(&retry_challenge.signing_bytes(), &retry_signature).unwrap();

    for other in [
        LinuxUnlockChallenge { pc: DeviceId([0xab; 32]), ..challenge },
        LinuxUnlockChallenge { phone: DeviceId([0xcd; 32]), ..challenge },
        LinuxUnlockChallenge { uid: 1001, ..challenge },
        LinuxUnlockChallenge { nonce: [0x46; 32], ..challenge },
    ] {
        assert!(key.verify(&other.signing_bytes(), &signature).is_err());
    }
    let mut other_domain = challenge.signing_bytes();
    other_domain[0] ^= 1;
    assert!(key.verify(&other_domain, &signature).is_err());
    let mut bad_signature = signature;
    *bad_signature.last_mut().unwrap() ^= 1;
    assert!(key.verify(&challenge.signing_bytes(), &bad_signature).is_err());
    assert!(matches!(
        pc.node.linux_unlock_sign(LinuxUnlockChallenge { pc: phone_id, ..challenge }).await,
        Err(Error::Denied)
    ));
    assert!(matches!(
        pc.node.linux_unlock_sign(LinuxUnlockChallenge { uid: 1001, ..challenge }).await,
        Err(Error::NotFound)
    ));

    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    pc.node.linux_unlock_forget(phone_id, challenge.uid).await.unwrap();
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::NotFound)));

    enroll().await.unwrap();
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let (pending, ()) = tokio::join!(pc.node.linux_unlock_sign(challenge), async {
        with_timeout("phone started signing", wait_started).await.unwrap();
        let another = LinuxUnlockChallenge { nonce: [0x47; 32], ..challenge };
        assert!(matches!(pc.node.linux_unlock_sign(another).await, Err(Error::Denied)));
        phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
        eventually("phone removes key when disabled", || {
            phone.platform.linux_unlock_keys.lock().unwrap().is_empty()
        })
        .await;
        phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
        let _ = resume.send(());
    });
    assert!(matches!(pending, Err(Error::Denied)));
    let after_cleanup = with_timeout("phone finishes deleting the old key", async {
        loop {
            match pc.node.linux_unlock_sign(challenge).await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result,
            }
        }
    })
    .await;
    assert!(matches!(after_cleanup, Err(Error::NotFound)));

    enroll().await.unwrap();
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_forget_pause.lock().unwrap() = Some((started, wait_resume));
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    with_timeout("old phone key cleanup started", wait_started).await.unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let while_revoking = enroll().await;
    resume.send(()).unwrap();
    assert!(matches!(while_revoking, Err(Error::Denied)));
    let new_key = with_timeout("enrollment after old key cleanup", async {
        loop {
            match enroll().await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result.unwrap(),
            }
        }
    })
    .await;
    let signature = pc.node.linux_unlock_sign(challenge).await.unwrap();
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, new_key)
        .verify(&challenge.signing_bytes(), &signature)
        .unwrap();

    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let (pending, ()) = tokio::join!(
        tokio::time::timeout(Duration::from_secs(3), pc.node.linux_unlock_sign(challenge)),
        async {
            with_timeout("phone started signing before disconnect", wait_started).await.unwrap();
            phone.node.set_reconnect(pc_id, false).unwrap();
        }
    );
    let _ = resume.send(());
    assert!(matches!(pending, Ok(Err(Error::Denied | Error::Offline))));

    wait_for(&mut pc, "offline phone", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Offline)));
    pc.node.unpair(phone_id).await.unwrap();
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::NotPaired)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn linux_unlock_over_a_usb_only_session() {
    use nectarlink_core::ConnectionPath;
    use nectarlink_protocol::{
        LinuxUnlockChallenge,
        messages::linux_unlock::{CAP_KEY, CAP_PC},
    };
    use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};

    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[CAP_KEY]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[CAP_PC]).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    usb_tunnel_from_adb(&pc, &phone).await;

    for dev in [&mut pc, &mut phone] {
        wait_for(dev, "USB pairing prompt", |e| match e {
            NodeEvent::Pairing(PairingEvent::SasCode { .. }) => Some(()),
            _ => None,
        })
        .await;
        dev.node.pairing_confirm(true).unwrap();
    }
    wait_online(&mut pc, phone_id).await;
    wait_online(&mut phone, pc_id).await;
    assert!(matches!(
        pc.node.paired_devices().unwrap()[0].link,
        LinkState::Online { path: ConnectionPath::Usb, .. }
    ));

    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let challenge = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [0x45; 32] };
    let key = pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee").await.unwrap();
    let signature = pc.node.linux_unlock_sign(challenge).await.unwrap();
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key)
        .verify(&challenge.signing_bytes(), &signature)
        .unwrap();

    pc.node.unpair(phone_id).await.unwrap();
    wait_for(&mut phone, "PC unpaired", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.platform.linux_unlock_keys.lock().unwrap().is_empty());
}

/// The phone asks `pc` to unlock, past the moment a fresh connection has no
/// local path yet: until it has one, either side refuses as away.
async fn unlock_from_phone_when_local(
    phone: &TestDevice,
    pc: nectarlink_core::DeviceId,
) -> Result<(), Error> {
    use nectarlink_core::unlock::PcUnlockRefusal;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match phone.node.unlock_from_phone(pc).await {
            Err(Error::PcUnlockRefused(PcUnlockRefusal::Away)) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => return other,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_initiated_unlock_requires_both_toggles_and_pc_acceptance() {
    use nectarlink_core::unlock::{FROM_PHONE, KEY, PC, PcUnlockRefusal, TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC, FROM_PHONE]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let request = || unlock_from_phone_when_local(&phone, pc_id);
    let refused = |r: Result<(), Error>| match r {
        Err(Error::PcUnlockRefused(reason)) => reason,
        other => panic!("expected a refusal with a reason, got {other:?}"),
    };

    // Off on the phone: it doesn't ask.
    assert_eq!(refused(request().await), PcUnlockRefusal::Off);
    phone.node.set_device_toggle(pc_id, TOGGLE, true).unwrap();
    // Off on the PC: it says so.
    assert_eq!(refused(request().await), PcUnlockRefusal::Off);

    pc.node.set_device_toggle(phone_id, TOGGLE, true).unwrap();
    assert_eq!(refused(request().await), PcUnlockRefusal::NotEnrolled, "the PC platform refused the request");

    *pc.platform.unlock_initiator.lock().unwrap() = Some(phone_id);
    request().await.unwrap();
    assert!(phone.platform.unlock_asks.lock().unwrap().is_empty(), "the request itself starts no biometric");

    pc.node.set_device_toggle(phone_id, TOGGLE, false).unwrap();
    assert_eq!(refused(request().await), PcUnlockRefusal::Off);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_hears_why_its_pc_wont_unlock() {
    use nectarlink_core::unlock::{FROM_PHONE, FromPhoneRefusal, KEY, PC, PcUnlockRefusal, TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC, FROM_PHONE]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, TOGGLE, true).unwrap();
    phone.node.set_device_toggle(pc_id, TOGGLE, true).unwrap();
    *pc.platform.unlock_initiator.lock().unwrap() = Some(phone_id);

    for (platform, phone_sees) in [
        (FromPhoneRefusal::NotReady, PcUnlockRefusal::NotReady),
        (FromPhoneRefusal::NotLocked, PcUnlockRefusal::NotLocked),
        (FromPhoneRefusal::PasswordFirst, PcUnlockRefusal::PasswordFirst),
        (FromPhoneRefusal::NotEnrolled, PcUnlockRefusal::NotEnrolled),
        (FromPhoneRefusal::Busy, PcUnlockRefusal::Busy),
    ] {
        *pc.platform.unlock_from_phone_refusal.lock().unwrap() = Some(platform);
        match unlock_from_phone_when_local(&phone, pc_id).await {
            Err(Error::PcUnlockRefused(reason)) => assert_eq!(reason, phone_sees, "{platform:?}"),
            other => panic!("{platform:?}: expected {phone_sees:?}, got {other:?}"),
        }
    }

    // Reported only: with nothing refusing, the same request goes through.
    *pc.platform.unlock_from_phone_refusal.lock().unwrap() = None;
    phone.node.unlock_from_phone(pc_id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_unlocks_its_pc_only_as_enrolled_and_with_its_biometric() {
    use nectarlink_core::unlock::{MAX_FAILURES, Secret};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let sid = "S-1-5-21-1004336348-1177238915-682003330-1001";
    let password = || Secret::new(b"hunter2 is not my password".to_vec());

    // Neither side offers it yet.
    assert!(matches!(pc.node.unlock_enroll(phone_id, sid, "bee", password()).await, Err(Error::Unsupported)));

    pc.node.update_power(PowerLevel::NotApplicable, vec!["unlock.pc".into()]).await;
    phone.node.update_power(PowerLevel::Basic, vec!["unlock.key".into()]).await;
    // Wait until each side has the other's capabilities.
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.unlock_enroll(phone_id, sid, "bee", password()).await;
        if matches!(r, Err(Error::Denied)) {
            break; // offered both ways now; refused because the toggles are off
        }
        assert!(tokio::time::Instant::now() < deadline, "capabilities never arrived: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // On at the PC only: the phone still refuses, as off there (not declined).
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    assert!(matches!(pc.node.unlock_enroll(phone_id, sid, "bee", password()).await, Err(Error::Unsupported)));
    assert!(phone.platform.unlock_asks.lock().unwrap().is_empty(), "the phone's owner was never asked");

    // On at both: the phone's owner agrees, and only sealed data stays on the PC.
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    with_timeout("enroll", pc.node.unlock_enroll(phone_id, sid, "bee", password())).await.unwrap();
    let ask = phone.platform.unlock_asks.lock().unwrap().last().cloned().unwrap();
    assert_eq!((ask.pc_name.as_str(), ask.user_name.as_str(), ask.user.as_str()), ("Desktop", "bee", sid));
    assert_eq!(pc.node.unlock_users(phone_id).unwrap(), vec![(sid.to_owned(), "bee".to_owned())]);

    // An unlock gets exactly the password back, after the phone asks again.
    let got = with_timeout("unlock", pc.node.unlock_password(phone_id, sid)).await.unwrap();
    assert_eq!(got.expose(), password().expose());
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), 2, "asked for each use");
    assert!(
        matches!(pc.node.unlock_password(phone_id, "S-1-5-21-1-2-3-1002").await, Err(Error::NotFound)),
        "a user who never enrolled"
    );

    // The owner declines: no password.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)));

    // The phone's key is gone (a new fingerprint): enroll again.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::KeyGone;
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::NotFound)));

    // Keys that don't open it count as failures, and enough of them lock it
    // out, even for the right key afterwards.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::WrongKey;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)), "locked out");
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the phone isn't even asked");

    // Turned off on the phone: its keys go, and so does the PC's sealed copy.
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    eventually("the PC kept the sealed password", || pc.node.unlock_users(phone_id).unwrap().is_empty())
        .await;
    // The phone forgets its keys on a task of its own, so it may finish after the PC.
    let forgot = || {
        phone
            .platform
            .unlock_forgotten
            .lock()
            .unwrap()
            .iter()
            .any(|(pc, user)| *pc == pc_id && user.is_none())
    };
    while !forgot() {
        assert!(tokio::time::Instant::now() < deadline, "the phone kept its keys");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn declined_unlock_prompts_count_toward_the_lockout() {
    use nectarlink_core::unlock::{MAX_FAILURES, Secret};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let sid = "S-1-5-21-1004336348-1177238915-682003330-1001";
    pc.node.update_power(PowerLevel::NotApplicable, vec!["unlock.pc".into()]).await;
    phone.node.update_power(PowerLevel::Basic, vec!["unlock.key".into()]).await;
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.unlock_enroll(phone_id, sid, "bee", Secret::new(b"pw".to_vec())).await;
        if r.is_ok() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Someone at the lock screen keeps asking; the phone's owner keeps saying no.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)));
    }
    // Then it stops asking for a while, even if the owner would agree now.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    assert!(pc.node.unlock_locked_out(), "the lock screen can say it's locked out");
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)), "locked out");
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the phone isn't asked again");
}

/// A prompt the phone's system closed before its owner answered (#929: the lock
/// screen took it away) is no refusal: neither the PC nor the phone counts it,
/// so it never locks unlocking out, while a real no still does.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_the_phone_closed_by_itself_isnt_counted() {
    use nectarlink_core::unlock::MAX_FAILURES;

    let (pc, phone) = unlock_enrolled().await;
    let phone_id = phone.node.device_id();
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Dismissed;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    for _ in 0..=MAX_FAILURES {
        let r = unlock_when_local(&pc, phone_id).await;
        assert!(matches!(r, Err(Error::Declined)), "{:?}", r.err());
    }
    assert!(!pc.node.unlock_locked_out(), "no lockout on the PC");
    assert_eq!(
        phone.platform.unlock_asks.lock().unwrap().len(),
        asked + MAX_FAILURES + 1,
        "the phone asked its owner every time: it isn't resting either"
    );

    // The owner answers now: it unlocks.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    with_timeout("unlock after dismissed prompts", pc.node.unlock_password(phone_id, UNLOCK_SID))
        .await
        .unwrap();

    // A real no still counts.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, UNLOCK_SID).await, Err(Error::Denied)));
    }
    assert!(pc.node.unlock_locked_out());
}

/// The same for Linux, where the phone keeps the only count: prompts its system
/// closed don't make it back off, refusals do.
#[tokio::test(flavor = "multi_thread")]
async fn a_linux_prompt_the_phone_closed_by_itself_isnt_counted() {
    use nectarlink_core::unlock::MAX_FAILURES;
    use nectarlink_protocol::{
        LinuxUnlockChallenge,
        messages::linux_unlock::{CAP_KEY, CAP_PC},
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[CAP_KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let challenge = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [0x45; 32] };
    with_timeout("Linux unlock enrollment", async {
        loop {
            match pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee").await {
                Ok(_) => break,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    })
    .await;

    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Dismissed;
    for i in 0..=MAX_FAILURES {
        let challenge = LinuxUnlockChallenge { nonce: [i as u8; 32], ..challenge };
        assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let signed = with_timeout("signing after dismissed prompts", pc.node.linux_unlock_sign(challenge)).await;
    assert!(signed.is_ok(), "the phone didn't back off: {:?}", signed.err());

    // Refusals still make it back off, even once the owner would agree.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)), "backing off");
}

const UNLOCK_SID: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

/// Enrolls `UNLOCK_SID` with `phone`, waiting for capabilities and a local path.
async fn unlock_enroll(pc: &TestDevice, phone: nectarlink_core::DeviceId) {
    use nectarlink_core::unlock::Secret;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.unlock_enroll(phone, UNLOCK_SID, "bee", Secret::new(b"pw".to_vec())).await;
        if r.is_ok() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A PC and a phone, paired, with unlocking on at both and `UNLOCK_SID` enrolled.
async fn unlock_enrolled() -> (TestDevice, TestDevice) {
    use nectarlink_core::unlock::{KEY, PC};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    unlock_enroll(&pc, phone_id).await;
    (pc, phone)
}

/// Asks the phone to unlock, past the moment a fresh connection has no local path yet.
async fn unlock_when_local(
    pc: &TestDevice,
    phone: nectarlink_core::DeviceId,
) -> Result<nectarlink_core::unlock::Secret, Error> {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match pc.node.unlock_password(phone, UNLOCK_SID).await {
            Err(Error::Offline) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => return other,
        }
    }
}

/// The phone stops connecting to the PC; both see the other go.
async fn part(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_reconnect(pc_id, false).unwrap();
    for (dev, peer) in [(&mut *phone, pc_id), (&mut *pc, phone_id)] {
        wait_for(dev, "peer offline", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
            _ => None,
        })
        .await;
    }
}

/// The phone connects to the PC again.
async fn rejoin(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(phone, pc_id).await;
    wait_online(pc, phone_id).await;
}

/// Waits until `done` holds.
async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !done() {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A phone with unlocking off (one before 0.1.7 never tells the PC) refuses
/// without asking its owner, and the PC neither counts it nor locks out.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_with_unlocking_off_isnt_asked_or_counted() {
    use nectarlink_core::unlock::{FORGET_UNLOCK, MAX_FAILURES};

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    eventually("the phone keeps the forget for later", || {
        phone.node.debug_unlock_forgets_owed(&pc_id) == vec![(FORGET_UNLOCK.to_owned(), None)]
    })
    .await;
    // As a 0.1.6 phone: the PC is never told.
    phone.node.debug_unlock_forget_unsent(&pc_id, FORGET_UNLOCK, None, false).unwrap();
    rejoin(&mut pc, &mut phone).await;
    assert_eq!(pc.node.unlock_users(phone_id).unwrap().len(), 1);

    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    for _ in 0..=MAX_FAILURES {
        let r = unlock_when_local(&pc, phone_id).await;
        assert!(matches!(r, Err(Error::Unsupported)), "{:?}", r.err());
    }
    assert!(!pc.node.unlock_locked_out(), "not a decline: no lockout");
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the owner was never asked");
}

/// After too many unconfirmed prompts the phone rests; a PC that lost its own
/// count (it restarted) gets that as "can't now", not as declines.
#[tokio::test(flavor = "multi_thread")]
async fn a_resting_phone_isnt_counted() {
    use nectarlink_core::unlock::{MAX_FAILURES, PC};

    let (pc, mut phone) = unlock_enrolled().await;
    let phone_id = phone.node.device_id();
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, UNLOCK_SID).await, Err(Error::Denied)));
    }
    assert!(pc.node.unlock_locked_out());

    pc.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = pc;
    drop(old_node);
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    pc.node.update_power(PowerLevel::NotApplicable, vec!["media.control".into(), PC.into()]).await;
    wait_online_after_start(&mut pc, phone_id).await;
    assert!(!pc.node.unlock_locked_out(), "a new count after the restart");
    let pc_id = pc.node.device_id();
    wait_online_after_start(&mut phone, pc_id).await;

    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    for _ in 0..=MAX_FAILURES {
        let r = unlock_when_local(&pc, phone_id).await;
        assert!(matches!(r, Err(Error::Unsupported)), "{:?}", r.err());
    }
    assert!(!pc.node.unlock_locked_out());
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the resting phone didn't ask");
}

/// Turned off on the phone while the PC is away: the PC drops its sealed
/// password as soon as they connect again, without trying to unlock.
#[tokio::test(flavor = "multi_thread")]
async fn unlocking_turned_off_on_an_away_phone_reaches_the_pc_later() {
    use nectarlink_core::unlock::FORGET_UNLOCK;

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    eventually("the phone keeps the forget for later", || {
        phone.node.debug_unlock_forgets_owed(&pc_id) == vec![(FORGET_UNLOCK.to_owned(), None)]
    })
    .await;
    assert_eq!(pc.node.unlock_users(phone_id).unwrap().len(), 1, "the PC hasn't heard yet");

    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    rejoin(&mut pc, &mut phone).await;
    eventually("the PC drops the sealed password", || pc.node.unlock_users(phone_id).unwrap().is_empty())
        .await;
    eventually("sent once", || phone.node.debug_unlock_forgets_owed(&pc_id).is_empty()).await;
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked);
}

/// A user forgotten on the PC while the phone is away: the phone drops that
/// key when it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_forgotten_while_the_phone_is_away_is_forgotten_there_later() {
    use nectarlink_core::unlock::FORGET_UNLOCK;

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    pc.node.unlock_forget(phone_id, Some(UNLOCK_SID)).await.unwrap();
    assert!(pc.node.unlock_users(phone_id).unwrap().is_empty());
    assert_eq!(
        pc.node.debug_unlock_forgets_owed(&phone_id),
        vec![(FORGET_UNLOCK.to_owned(), Some(UNLOCK_SID.to_owned()))]
    );
    assert!(phone.platform.unlock_forgotten.lock().unwrap().is_empty());

    rejoin(&mut pc, &mut phone).await;
    let forgot = || {
        phone
            .platform
            .unlock_forgotten
            .lock()
            .unwrap()
            .iter()
            .any(|(pc, user)| *pc == pc_id && user.as_deref() == Some(UNLOCK_SID))
    };
    eventually("the phone drops the key", forgot).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "sent once");
}

/// A forget that couldn't be sent, then the same user set up again before
/// the phone reconnects: the old forget must not drop the new key.
#[tokio::test(flavor = "multi_thread")]
async fn a_forget_that_wasnt_sent_doesnt_undo_a_new_enrollment() {
    use nectarlink_core::unlock::FORGET_UNLOCK;

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.debug_unlock_forget_unsent(&phone_id, FORGET_UNLOCK, Some(UNLOCK_SID), true).unwrap();
    assert!(pc.node.unlock_users(phone_id).unwrap().is_empty());
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id).len(), 1);

    unlock_enroll(&pc, phone_id).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "the new enrollment replaces it");

    part(&mut pc, &mut phone).await;
    rejoin(&mut pc, &mut phone).await;
    let got = unlock_when_local(&pc, phone_id).await.unwrap();
    assert_eq!(got.expose(), b"pw");
    // Nothing to wait on for a forget that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !phone.platform.unlock_forgotten.lock().unwrap().iter().any(|(pc, _)| *pc == pc_id),
        "the phone was never told to drop the new key"
    );
}

/// The same for Linux unlock: turned off on the PC while the phone is away,
/// the phone drops its keys when it's back; a lost forget followed by a new
/// enrollment leaves the new key alone.
#[tokio::test(flavor = "multi_thread")]
async fn linux_unlock_forgets_reach_an_away_phone_later() {
    use nectarlink_core::unlock::{FORGET_LINUX, FORGET_UNLOCK};
    use nectarlink_protocol::messages::linux_unlock::{CAP_KEY, CAP_PC};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[CAP_KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let enroll = || async {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let r = pc.node.linux_unlock_enroll(phone_id, 1000, "bee").await;
            if r.is_ok() {
                break;
            }
            assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    enroll().await;

    // Lost on the way, then set up again: the new key stays.
    pc.node.debug_unlock_forget_unsent(&phone_id, FORGET_LINUX, Some("1000"), true).unwrap();
    enroll().await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "the new enrollment replaces it");

    // Off on the PC while the phone is away.
    part(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone_id, "unlock", false).unwrap();
    eventually("the PC keeps the forget for later", || {
        pc.node.debug_unlock_forgets_owed(&phone_id)
            == vec![(FORGET_LINUX.to_owned(), None), (FORGET_UNLOCK.to_owned(), None)]
    })
    .await;
    assert!(!phone.platform.linux_unlock_keys.lock().unwrap().is_empty(), "the phone hasn't heard yet");

    rejoin(&mut pc, &mut phone).await;
    eventually("the phone drops its Linux keys", || {
        phone.platform.linux_unlock_keys.lock().unwrap().is_empty()
    })
    .await;
    eventually("sent once", || pc.node.debug_unlock_forgets_owed(&phone_id).is_empty()).await;
}

/// Turned off and straight back on, on either side while the other is away,
/// before anything in the background has run: nothing is owed, and the other
/// side isn't told to drop what's set up afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn unlocking_turned_off_and_straight_back_on_owes_nothing() {
    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone_id, "unlock", false).unwrap();
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty());
    assert!(phone.node.debug_unlock_forgets_owed(&pc_id).is_empty());
    // The background part of "off" has had its time: still nothing owed.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty());
    assert!(phone.node.debug_unlock_forgets_owed(&pc_id).is_empty());
    let forgotten = phone.platform.unlock_forgotten.lock().unwrap().len();

    // "Off" dropped the PC's sealed password; set up again once connected.
    assert!(pc.node.unlock_users(phone_id).unwrap().is_empty());
    rejoin(&mut pc, &mut phone).await;
    unlock_enroll(&pc, phone_id).await;
    // Nothing to wait on for a forget that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.node.unlock_users(phone_id).unwrap().len(), 1, "the phone sent no forget");
    assert_eq!(phone.platform.unlock_forgotten.lock().unwrap().len(), forgotten, "the PC sent no forget");
    let got = unlock_when_local(&pc, phone_id).await.unwrap();
    assert_eq!(got.expose(), b"pw");
}

/// An owed forget stays noted until the other side has it: a delivery cut
/// off half way leaves it for the next connection, and one whose forget was
/// dropped meanwhile (unlocking turned back on) doesn't bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn an_owed_forget_stays_until_delivered_and_isnt_brought_back() {
    use nectarlink_core::unlock::FORGET_LINUX;
    use nectarlink_protocol::messages::linux_unlock::{CAP_KEY, CAP_PC};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[CAP_KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.linux_unlock_enroll(phone_id, 1000, "bee").await;
        if r.is_ok() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let owed_1000 = vec![(FORGET_LINUX.to_owned(), Some("1000".to_owned()))];

    // Removed on the PC while the phone is away: noted, not an error.
    part(&mut pc, &mut phone).await;
    pc.node.linux_unlock_forget(phone_id, 1000).await.unwrap();
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id), owed_1000);

    // Back, the phone stalls removing it, and the connection drops: still owed.
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_forget_pause.lock().unwrap() = Some((started, wait_resume));
    rejoin(&mut pc, &mut phone).await;
    with_timeout("the phone started removing the key", wait_started).await.unwrap();
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id), owed_1000, "kept while on its way");
    part(&mut pc, &mut phone).await;
    resume.send(()).unwrap();
    // The stalled removal finishes after the connection dropped; nothing marks
    // that on the PC, so give it time to (wrongly) clear what is owed.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id), owed_1000, "kept when it didn't get through");

    // The next connection delivers it, once.
    rejoin(&mut pc, &mut phone).await;
    eventually("delivered", || pc.node.debug_unlock_forgets_owed(&phone_id).is_empty()).await;

    // Turned off on the PC; the phone stalls; turned back on; the connection
    // drops. The stalled delivery mustn't note the dropped forget again.
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_forget_pause.lock().unwrap() = Some((started, wait_resume));
    pc.node.set_device_toggle(phone_id, "unlock", false).unwrap();
    with_timeout("the phone started removing the keys", wait_started).await.unwrap();
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty());
    part(&mut pc, &mut phone).await;
    resume.send(()).unwrap();
    // The stalled removal finishes after the connection dropped; nothing marks
    // that on the PC, so give it time to (wrongly) bring the forget back.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "not brought back");
}

#[tokio::test(flavor = "multi_thread")]
async fn voice_recordings_arrive_with_markers_and_respect_capability_and_toggle() {
    use nectarlink_core::{RECORDER, RecordingMarker, TransferFailure};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let audio = data(64 * 1024 + 31, 42);
    let markers = vec![
        RecordingMarker { at_ms: 1_250, label: Some("Intro".into()) },
        RecordingMarker { at_ms: 4_800, label: None },
    ];

    // Without the `recorder` capability on the PC, a recording transfer is refused as unsupported.
    let tid = phone
        .node
        .send_recording(pc_id, outgoing(src.path(), "rec1.m4a", &audio), markers.clone())
        .await
        .unwrap();
    let failure = wait_transfer(&mut phone, &tid, "refused without capability", |t| match &t.state {
        TransferState::Failed(f) => Some(f.clone()),
        _ => None,
    })
    .await;
    assert!(
        matches!(failure, TransferFailure::Other(ref s) if s.to_ascii_lowercase().contains("unsupported")),
        "{failure:?}"
    );

    // The PC announces `recorder`.
    pc.node.update_power(PowerLevel::NotApplicable, vec![RECORDER.into()]).await;
    wait_for(&mut phone, "files.recordings available", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("files.recordings") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // The recording arrives on the PC and is reported with `recording == true` and its markers.
    let tid = phone
        .node
        .send_recording(pc_id, outgoing(src.path(), "Recording.m4a", &audio), markers.clone())
        .await
        .unwrap();
    let (received_paths, got_recording, got_markers) =
        wait_transfer(&mut pc, &tid, "recording received", |t| {
            saved(t).map(|paths| (paths, t.recording, t.markers.clone()))
        })
        .await;
    assert!(got_recording);
    assert_eq!(got_markers, markers);
    assert_eq!(received_paths.len(), 1);
    assert_eq!(std::fs::read(&received_paths[0]).unwrap(), audio);
    wait_transfer(&mut phone, &tid, "recording sent", saved).await;

    // Turning off the `recordings` toggle on the PC denies incoming recordings while regular files still work.
    pc.node.set_device_toggle(phone_id, "recordings", false).unwrap();
    let tid =
        phone.node.send_recording(pc_id, outgoing(src.path(), "rec2.m4a", &audio), Vec::new()).await.unwrap();
    let denied = wait_transfer(&mut phone, &tid, "denied by toggle", |t| match &t.state {
        TransferState::Failed(f) => Some(f.clone()),
        _ => None,
    })
    .await;
    assert_eq!(denied, TransferFailure::Denied);
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_toggles_arrive_on_connect_change_and_respect_capabilities_and_toggle() {
    use nectarlink_core::{
        PhoneToggleValue, PhoneToggles, TOGGLES_BLUETOOTH, TOGGLES_BRIGHTNESS, TOGGLES_DND,
        TOGGLES_FLASHLIGHT, TOGGLES_READ, TOGGLES_RINGER, TOGGLES_SHOW, TOGGLES_VOLUME, TOGGLES_WIFI,
        ringer_modes, toggle_ids,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[TOGGLES_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[TOGGLES_READ, TOGGLES_RINGER, TOGGLES_VOLUME, TOGGLES_FLASHLIGHT],
    )
    .await;

    let initial = PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: Some(false),
        volume: 65,
        brightness: 40,
        wifi: true,
        bluetooth: true,
        location: None,
    };
    phone.node.toggles_changed(initial.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial state arrives on connect.
    let got = wait_for(&mut pc, "initial toggles", |e| match e {
        NodeEvent::PhoneToggles { device, toggles } if *device == phone_id => Some(toggles.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got, initial);

    // Volume, ringer (vibrate), and flashlight work at Basic without extra permissions.
    with_timeout(
        "set volume",
        pc.node.set_phone_toggle(phone_id, toggle_ids::VOLUME.into(), PhoneToggleValue::Level(80)),
    )
    .await
    .unwrap();
    with_timeout(
        "set ringer vibrate",
        pc.node.set_phone_toggle(
            phone_id,
            toggle_ids::RINGER.into(),
            PhoneToggleValue::Mode(ringer_modes::VIBRATE.into()),
        ),
    )
    .await
    .unwrap();
    with_timeout(
        "set flashlight on",
        pc.node.set_phone_toggle(phone_id, toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(true)),
    )
    .await
    .unwrap();

    // Silent ringer and DND require `toggles.dnd`; brightness requires `toggles.brightness`;
    // Wi-Fi requires `toggles.wifi` (Elevated).
    assert!(matches!(
        pc.node
            .set_phone_toggle(
                phone_id,
                toggle_ids::RINGER.into(),
                PhoneToggleValue::Mode(ringer_modes::SILENT.into()),
            )
            .await,
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::DND.into(), PhoneToggleValue::Bool(true)).await,
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::BRIGHTNESS.into(), PhoneToggleValue::Level(50)).await,
        Err(Error::Unsupported)
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::WIFI.into(), PhoneToggleValue::Bool(false)).await,
        Err(Error::Unsupported)
    ));

    // Invalid IDs or out-of-range values are rejected as protocol errors.
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, "unknown".into(), PhoneToggleValue::Bool(true)).await,
        Err(Error::Protocol(_))
    ));
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::VOLUME.into(), PhoneToggleValue::Level(101)).await,
        Err(Error::Protocol(_))
    ));

    // Phone unlocks DND, brightness, and Elevated toggles.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                "media.control".into(),
                TOGGLES_READ.into(),
                TOGGLES_RINGER.into(),
                TOGGLES_VOLUME.into(),
                TOGGLES_FLASHLIGHT.into(),
                TOGGLES_DND.into(),
                TOGGLES_BRIGHTNESS.into(),
                TOGGLES_WIFI.into(),
                TOGGLES_BLUETOOTH.into(),
            ],
        )
        .await;
    wait_for(&mut pc, "toggles.wifi available", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("toggles.wifi") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    with_timeout(
        "set ringer silent",
        pc.node.set_phone_toggle(
            phone_id,
            toggle_ids::RINGER.into(),
            PhoneToggleValue::Mode(ringer_modes::SILENT.into()),
        ),
    )
    .await
    .unwrap();
    with_timeout(
        "set dnd on",
        pc.node.set_phone_toggle(phone_id, toggle_ids::DND.into(), PhoneToggleValue::Bool(true)),
    )
    .await
    .unwrap();
    with_timeout(
        "set brightness",
        pc.node.set_phone_toggle(phone_id, toggle_ids::BRIGHTNESS.into(), PhoneToggleValue::Level(90)),
    )
    .await
    .unwrap();
    with_timeout(
        "set wifi off",
        pc.node.set_phone_toggle(phone_id, toggle_ids::WIFI.into(), PhoneToggleValue::Bool(false)),
    )
    .await
    .unwrap();

    let recorded = phone.platform.phone_toggles.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec![
            (toggle_ids::VOLUME.into(), PhoneToggleValue::Level(80)),
            (toggle_ids::RINGER.into(), PhoneToggleValue::Mode(ringer_modes::VIBRATE.into())),
            (toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(true)),
            (toggle_ids::RINGER.into(), PhoneToggleValue::Mode(ringer_modes::SILENT.into())),
            (toggle_ids::DND.into(), PhoneToggleValue::Bool(true)),
            (toggle_ids::BRIGHTNESS.into(), PhoneToggleValue::Level(90)),
            (toggle_ids::WIFI.into(), PhoneToggleValue::Bool(false)),
        ]
    );

    // Phone pushes updated toggles state; PC receives it.
    let updated = PhoneToggles {
        dnd: true,
        ringer: ringer_modes::SILENT.into(),
        flashlight: Some(true),
        volume: 80,
        brightness: 90,
        wifi: false,
        bluetooth: true,
        // Location travels too (#746).
        location: Some(true),
    };
    phone.node.toggles_changed(updated.clone()).await.unwrap();
    let got_updated = wait_for(&mut pc, "updated toggles", |e| match e {
        NodeEvent::PhoneToggles { device, toggles } if *device == phone_id && *toggles == updated => {
            Some(toggles.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_updated, updated);

    // Turning off the `toggles` device toggle on the phone refuses `phone.toggle.set`.
    phone.node.set_device_toggle(pc_id, "toggles", false).unwrap();
    assert!(matches!(
        pc.node.set_phone_toggle(phone_id, toggle_ids::VOLUME.into(), PhoneToggleValue::Level(50)).await,
        Err(Error::Denied)
    ));
}

/// A device relays Wake-on-LAN only for an address one of its paired PCs
/// gave as its own (#74 audit), never for any MAC another device names.
#[tokio::test(flavor = "multi_thread")]
async fn wake_relay_is_only_for_a_paired_pcs_own_address() {
    use nectarlink_core::{PC_WAKE, PcWakeInfo};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_WAKE]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pc.node
        .set_wake_info(PcWakeInfo { macs: vec!["00:00:5E:00:53:01".into()], broadcasts: Vec::new() })
        .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    wait_for(&mut phone, "wake info", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    // A paired PC's own address is authorized. The global broadcast can
    // still fail on a runner without a broadcast-capable network interface.
    let own = with_timeout(
        "relay own",
        pc.node.wake_via_relay(&phone_id, [0x00, 0x00, 0x5e, 0x00, 0x53, 0x01], None),
    )
    .await;
    match own {
        Ok(()) => {}
        Err(Error::Protocol(msg)) => assert_eq!(msg, "INTERNAL: couldn't send Wake-on-LAN packet"),
        other => panic!("unexpected result for a paired PC's own address: {other:?}"),
    }
    // Any other address: refused, regardless of whether broadcasting works.
    let other = with_timeout(
        "relay other",
        pc.node.wake_via_relay(&phone_id, [0x02, 0x11, 0x22, 0x33, 0x44, 0x55], None),
    )
    .await;
    assert!(matches!(other, Err(Error::Denied)), "{other:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn wake_info_syncs_persists_respects_toggle_and_sends_magic_packet() {
    use nectarlink_core::{PC_WAKE, PcWakeInfo, magic_packet};
    use std::net::Ipv4Addr;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_WAKE]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    pc.node
        .set_wake_info(PcWakeInfo {
            macs: vec!["00:00:5E:00:53:01".into()],
            broadcasts: vec!["192.168.1.255".into()],
        })
        .await;

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial wake info arrives on connect and is stored on the phone.
    wait_for(&mut phone, "initial wake info", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        phone.node.wake_info(pc_id).unwrap(),
        Some(PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: vec!["192.168.1.255".into()] })
    );
    assert!(phone.node.paired_devices().unwrap().iter().any(|d| d.id == pc_id && d.can_wake));

    // Adapter change on the PC updates connected phones immediately.
    pc.node
        .set_wake_info(PcWakeInfo {
            macs: vec!["00:00:5E:00:53:01".into(), "aa-bb-cc-dd-ee-ff".into()],
            broadcasts: vec!["192.168.1.255".into(), "10.0.0.255".into()],
        })
        .await;
    let phone_node = phone.node.clone();
    wait_for(&mut phone, "updated wake info", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true }
            if *device == pc_id
                && phone_node
                    .wake_info(pc_id)
                    .ok()
                    .flatten()
                    .is_some_and(|w| w.macs.len() == 2 && w.broadcasts.len() == 2) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Turning `pc_actions` off on the PC clears the phone's stored wake info; turning it back on restores it.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    wait_for(&mut phone, "wake info cleared", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: false } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(phone.node.wake_info(pc_id).unwrap(), None);
    assert!(matches!(phone.node.wake(pc_id).await, Err(Error::Unsupported)));

    pc.node.set_device_toggle(phone_id, "pc_actions", true).unwrap();
    wait_for(&mut phone, "wake info restored", |e| match e {
        NodeEvent::WakeInfoChanged { device, can_wake: true } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    // The PC goes offline and the phone restarts: stored wake info survives across restarts.
    pc.node.shutdown().await;
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    assert!(phone.node.paired_devices().unwrap().iter().any(|d| d.id == pc_id && d.can_wake));

    // Waking the offline PC sends the 102-byte magic packet over UDP.
    let listener = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    phone.node.wake_on_ports(pc_id, &[port], &[Ipv4Addr::LOCALHOST]).await.unwrap();

    let mut buf = [0u8; 256];
    let (n, _) = with_timeout("receive magic packet", listener.recv_from(&mut buf)).await.unwrap();
    assert_eq!(n, 102);
    assert_eq!(&buf[..102], &magic_packet(&[0x00, 0x00, 0x5E, 0x00, 0x53, 0x01])[..]);

    // When no packet can go out (e.g. no ports to send to), wake surfaces a Network error.
    let err = phone.node.wake_on_ports(pc_id, &[], &[]).await.unwrap_err();
    assert!(matches!(err, Error::Network(_)), "got {err:?}");
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deck_tiles_picture_reaches_the_phone_checked_against_its_id() {
    use nectarlink_core::{DECK_ACTIONS, DeckConfig, deck::image_id};

    // Only the header is read by the core: enough for a 64 x 64 PNG.
    let png = |seed: u8| {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&[seed; 200]);
        bytes
    };
    let (picture, too_big) = (png(1), vec![0x89; 100_000]);
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    let mut cfg = DeckConfig::default_deck();
    cfg.pages[0].tiles[0].image = Some(image_id(&picture));
    // A picture the PC doesn't have: that tile keeps its icon.
    cfg.pages[0].tiles[1].image = Some(image_id(&png(2)));
    pc.node.set_deck_images(vec![picture.clone(), too_big]);
    pc.node.set_deck_layout(cfg.to_wire_layout()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let id = image_id(&picture);
    // The layout arrives, then again once its picture is here.
    for _ in 0..3 {
        if phone.node.deck_image(pc_id, &id).is_some() {
            break;
        }
        wait_for(&mut phone, "a deck layout", |e| match e {
            NodeEvent::DeckLayout { device, .. } if *device == pc_id => Some(()),
            _ => None,
        })
        .await;
    }
    assert_eq!(phone.node.deck_image(pc_id, &id), Some(picture));
    assert_eq!(phone.node.deck_image(pc_id, &image_id(&png(2))), None);

    // Taken off the tile: the phone lets it go with the next layout.
    cfg.pages[0].tiles[0].image = None;
    pc.node.set_deck_layout(cfg.to_wire_layout()).await.unwrap();
    wait_for(&mut phone, "the layout without it", |e| match e {
        NodeEvent::DeckLayout { device, layout }
            if *device == pc_id && layout.pages[0].tiles[0].image.is_none() =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(phone.node.deck_image(pc_id, &id), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn deck_layout_and_state_arrive_press_runs_action_and_respects_toggles_and_unknown_tile() {
    use nectarlink_core::{
        DECK_ACTIONS, DeckAction, DeckConfig, DeckLayout, DeckState, DeckTileConfig, deck_colors, deck_icons,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    let mut cfg = DeckConfig::default_deck();
    cfg.pages[0].tiles.push(DeckTileConfig {
        image: None,
        id: "run_build".into(),
        label: "Build".into(),
        icon: deck_icons::TERMINAL.into(),
        color: deck_colors::CORAL.into(),
        action: DeckAction::RunCommand { command: "cargo check".into() },
    });
    let expected_layout = cfg.to_wire_layout();
    pc.node.set_deck_layout(expected_layout.clone()).await.unwrap();
    let initial_state = DeckState {
        playing: true,
        volume: 60,
        muted: false,
        mic_muted: Some(false),
        output_devices: Vec::new(),
        toggles_on: Vec::new(),
        wifi: None,
        bluetooth: None,
        locked: None,
    };
    pc.node.set_deck_state(initial_state.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial layout and live state arrive on connect.
    let got_layout = wait_for(&mut phone, "initial deck layout", |e| match e {
        NodeEvent::DeckLayout { device, layout } if *device == pc_id => Some(layout.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got_layout, expected_layout);
    assert_eq!(phone.node.deck_layout(pc_id), Some(expected_layout));

    let got_state = wait_for(&mut phone, "initial deck state", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == initial_state => {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_state, initial_state);
    assert_eq!(phone.node.deck_state(pc_id), Some(initial_state));

    // Both `remote_input` and `commands` are off by default on the PC.
    let toggles = pc.node.device_toggles(phone_id).unwrap();
    assert!(toggles.contains(&("remote_input", false)));
    assert!(toggles.contains(&("commands", false)));

    // Pressing any tile while `remote_input` is off is denied and emits the one-time prompt.
    assert!(matches!(phone.node.deck_press(pc_id, "play_pause".into()).await, Err(Error::Denied)));
    wait_for(&mut pc, "remote input prompt from deck", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.platform.deck_presses.lock().unwrap().is_empty());

    // Enable `remote_input`: built-in tiles work, unknown tiles return NotFound,
    // and `run_command` tiles are still denied while `commands` is off.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    with_timeout("press play_pause", phone.node.deck_press(pc_id, "play_pause".into())).await.unwrap();
    with_timeout("press mic_mute", phone.node.deck_press(pc_id, "mic_mute".into())).await.unwrap();
    assert!(matches!(phone.node.deck_press(pc_id, "no_such_tile".into()).await, Err(Error::NotFound)));
    assert!(matches!(phone.node.deck_press(pc_id, "bad tile!".into()).await, Err(Error::Protocol(_))));
    assert!(matches!(phone.node.deck_press(pc_id, "run_build".into()).await, Err(Error::Denied)));

    // Enable `commands`: the `run_build` tile now runs.
    pc.node.set_device_toggle(phone_id, "commands", true).unwrap();
    with_timeout("press run_build", phone.node.deck_press(pc_id, "run_build".into())).await.unwrap();

    assert_eq!(
        *pc.platform.deck_presses.lock().unwrap(),
        vec!["play_pause".to_owned(), "mic_mute".to_owned(), "run_build".to_owned()]
    );

    // Live state updates push to the phone.
    let updated_state = DeckState {
        playing: false,
        volume: 45,
        muted: true,
        mic_muted: Some(true),
        output_devices: Vec::new(),
        toggles_on: Vec::new(),
        wifi: None,
        bluetooth: None,
        locked: Some(true),
    };
    pc.node.set_deck_state(updated_state.clone()).await.unwrap();
    let got_updated = wait_for(&mut phone, "updated deck state", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == updated_state => {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_updated, updated_state);

    // Layout edits push to the phone; removed tiles can no longer be pressed.
    let default_only = DeckLayout::default_layout();
    pc.node.set_deck_layout(default_only.clone()).await.unwrap();
    wait_for(&mut phone, "updated deck layout", |e| match e {
        NodeEvent::DeckLayout { device, layout } if *device == pc_id && *layout == default_only => Some(()),
        _ => None,
    })
    .await;
    assert!(matches!(phone.node.deck_press(pc_id, "run_build".into()).await, Err(Error::NotFound)));
}

/// A phone browses a PC's shared folders: the toggles named `storage` (on
/// the PC: browse that phone; on the phone: let that PC browse it) don't
/// stand in the way, whichever way they are set.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_browses_a_pcs_shared_folders() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT, STORAGE_READ]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let shared = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(shared.path().join("Downloads")).unwrap();
    std::fs::write(shared.path().join("Downloads/report.pdf"), b"pdf").unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    for (pc_toggle, phone_toggle) in [(None, None), (Some(false), Some(false)), (Some(true), Some(true))] {
        if let Some(on) = pc_toggle {
            pc.node.set_device_toggle(phone_id, "storage", on).unwrap();
        }
        if let Some(on) = phone_toggle {
            phone.node.set_device_toggle(pc_id, "storage", on).unwrap();
        }
        let root = with_timeout("list the PC", phone.node.storage_list(pc_id, "")).await.unwrap();
        assert_eq!(root.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Downloads"], "{pc_toggle:?}");
        let files =
            with_timeout("list Downloads", phone.node.storage_list(pc_id, "Downloads")).await.unwrap();
        assert_eq!(files.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["report.pdf"]);
    }

    // A PC that doesn't share its folders says no.
    *pc.platform.storage.lock().unwrap() = None;
    assert!(phone.node.storage_list(pc_id, "").await.is_err());
}

/// A folder whose entries don't fit one answer comes back whole, page by
/// page (a camera folder of thousands of photos, say).
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_too_big_for_one_answer_is_listed_whole() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT, STORAGE_READ]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let shared = tempfile::tempdir().unwrap();
    let camera = shared.path().join("Camera");
    std::fs::create_dir_all(&camera).unwrap();
    // Long names, so a few thousand entries pass one frame (1 MiB).
    let count = 8_000;
    for i in 0..count {
        std::fs::write(camera.join(format!("{i:05}-{}.jpg", "x".repeat(140))), b"").unwrap();
    }
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let listed = with_timeout("list a big folder", phone.node.storage_list(pc_id, "Camera")).await.unwrap();
    assert_eq!(listed.len(), count, "every entry, across pages");
    let mut names: Vec<_> = listed.iter().map(|e| e.name.clone()).collect();
    names.dedup();
    assert_eq!(names.len(), count, "no entry twice");
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_storage_changes_are_not_hidden_by_the_pc_browser_toggle() {
    use nectarlink_core::{FolderStorage, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_READ, STORAGE_WRITE]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let storage_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(storage_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // On a PC this toggle means "browse that phone here", not "share this PC's
    // folders" (#862): it stays off while the phone browses the PC.
    assert!(pc.node.device_toggles(phone_id).unwrap().contains(&("storage", false)));
    with_timeout("list PC root", phone.node.storage_list(pc_id, "")).await.unwrap();
    with_timeout("make a PC folder", phone.node.storage_mkdir(pc_id, "Projects")).await.unwrap();

    let changed = wait_for(&mut phone, "PC storage changed on root", |e| match e {
        NodeEvent::StorageChanged { device, path } if *device == pc_id => Some(path.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed, "");
    assert!(storage_root.path().join("Projects").is_dir());
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_audio_stops_when_media_is_turned_off() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let pcm = vec![0u8; 960];

    pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm.clone()).await.unwrap();
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    assert!(matches!(pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_storage_lists_reads_ranges_writes_resumes_mutates_and_enforces_security() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;

    let storage_root = tempfile::tempdir().unwrap();
    let trash_root = tempfile::tempdir().unwrap();
    let outside_root = tempfile::tempdir().unwrap();
    std::fs::write(outside_root.path().join("outside.txt"), b"do not expose").unwrap();

    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    std::fs::create_dir_all(storage_root.path().join("DCIM")).unwrap();
    std::fs::write(storage_root.path().join("Documents/readme.txt"), b"0123456789abcdef").unwrap();
    std::fs::write(storage_root.path().join("DCIM/photo.jpg"), b"fake-jpeg-bytes").unwrap();

    // Create a directory link inside storage_root pointing to outside_root to verify symlink/junction rejection.
    #[cfg(windows)]
    {
        let link = storage_root.path().join("escape_link");
        let _ = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside_root.path())
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(outside_root.path(), storage_root.path().join("escape_link"));
    }

    *phone.platform.storage.lock().unwrap() =
        Some(FolderStorage::new(storage_root.path()).with_trash_dir(trash_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // `storage` toggle is OFF by default on the phone.
    let toggles = phone.node.device_toggles(pc_id).unwrap();
    assert!(toggles.contains(&("storage", false)));

    // Requests while `storage` is off are denied and emit `StorageRequested` once on the phone.
    assert!(matches!(pc.node.storage_list(phone_id, "").await, Err(Error::Denied)));
    wait_for(&mut phone, "storage requested prompt", |e| match e {
        NodeEvent::StorageRequested { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(matches!(
        pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None).await,
        Err(Error::Denied)
    ));
    assert!(matches!(pc.node.storage_mkdir(phone_id, "NewFolder").await, Err(Error::Denied)));

    // Enable `storage` on the phone for this PC.
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    // Root listing returns DCIM and Documents (sorted), and omits `escape_link` pointing outside root.
    let root_entries = with_timeout("list root", pc.node.storage_list(phone_id, "")).await.unwrap();
    let names: Vec<&str> = root_entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["DCIM", "Documents"]);
    assert!(root_entries.iter().all(|e| e.is_dir));
    assert!(phone.node.storage_open_folders().contains(&String::new()));

    // Listing `Documents` returns `readme.txt` with its size.
    let doc_entries =
        with_timeout("list Documents", pc.node.storage_list(phone_id, "Documents")).await.unwrap();
    assert_eq!(doc_entries.len(), 1);
    assert_eq!(doc_entries[0].name, "readme.txt");
    assert_eq!(doc_entries[0].size, 16);
    assert!(!doc_entries[0].is_dir);

    // Full read and ranged read (`offset` + `length`).
    let (meta_full, bytes_full) =
        with_timeout("read full", pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None))
            .await
            .unwrap();
    assert_eq!(meta_full.size, 16);
    assert_eq!(meta_full.length, 16);
    assert_eq!(bytes_full, b"0123456789abcdef");

    let (meta_range, bytes_range) =
        with_timeout("read range", pc.node.storage_read(phone_id, "Documents/readme.txt", 6, Some(5)))
            .await
            .unwrap();
    assert_eq!(meta_range.size, 16);
    assert_eq!(meta_range.length, 5);
    assert_eq!(bytes_range, b"6789a");

    let (meta_eof, bytes_eof) =
        with_timeout("read past eof", pc.node.storage_read(phone_id, "Documents/readme.txt", 100, Some(10)))
            .await
            .unwrap();
    assert_eq!(meta_eof.size, 16);
    assert_eq!(meta_eof.length, 0);
    assert!(bytes_eof.is_empty());

    // `mkdir` creates a directory and triggers `storage.changed` for watched parent `""`.
    with_timeout("mkdir Projects", pc.node.storage_mkdir(phone_id, "Projects")).await.unwrap();
    assert!(storage_root.path().join("Projects").is_dir());
    let changed_dir = wait_for(&mut pc, "storage changed on root", |e| match e {
        NodeEvent::StorageChanged { device, path } if *device == phone_id => Some(path.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed_dir, "");

    // `write` with interruption and resume using the same upload ID.
    let upload_src = tempfile::tempdir().unwrap();
    let payload = data(250 * 1024, 9);
    let local_file = upload_src.path().join("upload.bin");
    std::fs::write(&local_file, &payload).unwrap();

    // First attempt stops after 100 KiB.
    let interrupted = pc
        .node
        .storage_write_with_id(
            phone_id,
            "Documents/upload.bin",
            &local_file,
            Some("resume-upload-01".into()),
            Some(100 * 1024),
        )
        .await;
    assert!(interrupted.is_err());
    assert!(!storage_root.path().join("Documents/upload.bin").exists());

    // Wait briefly for the phone to flush the partial staging file, then resume with the same ID.
    // A real race: a second write of the same file is refused while the first
    // still holds its staging file, and nothing marks when it lets go.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let done = with_timeout(
        "resumed write",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/upload.bin",
            &local_file,
            Some("resume-upload-01".into()),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(done.size, payload.len() as u64);
    assert_eq!(std::fs::read(storage_root.path().join("Documents/upload.bin")).unwrap(), payload);
    // The answer carries the date the file has now, and says so.
    let kept =
        std::fs::metadata(storage_root.path().join("Documents/upload.bin")).unwrap().modified().unwrap();
    assert!(done.actual);
    assert_eq!(done.modified, kept.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);

    // If a partial upload is interrupted and the source file's content changes (same size and ID),
    // the second upload does not splice the stale prefix into the new content.
    let payload_v1 = data(200 * 1024, 11);
    let payload_v2 = data(200 * 1024, 22);
    let changed_file = upload_src.path().join("changed.bin");
    std::fs::write(&changed_file, &payload_v1).unwrap();
    let _ = pc
        .node
        .storage_write_with_id(
            phone_id,
            "Documents/changed.bin",
            &changed_file,
            Some("resume-upload-changed".into()),
            Some(80 * 1024),
        )
        .await;
    // So the rewritten file gets a later modification time than the first offer.
    tokio::time::sleep(Duration::from_millis(50)).await;
    std::fs::write(&changed_file, &payload_v2).unwrap();
    with_timeout(
        "write after content change",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/changed.bin",
            &changed_file,
            Some("resume-upload-changed".into()),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(storage_root.path().join("Documents/changed.bin")).unwrap(), payload_v2);
    pc.node.storage_delete(phone_id, "Documents/changed.bin", true).await.unwrap();

    // `rename` moves the uploaded file into `Projects/renamed.bin`.
    with_timeout(
        "rename file",
        pc.node.storage_rename(phone_id, "Documents/upload.bin", "Projects/renamed.bin", false),
    )
    .await
    .unwrap();
    assert!(!storage_root.path().join("Documents/upload.bin").exists());
    assert_eq!(std::fs::read(storage_root.path().join("Projects/renamed.bin")).unwrap(), payload);

    // A safe save's last step (#948): renamed over the file only when asked.
    std::fs::write(storage_root.path().join("Projects/db.kdbx"), b"old").unwrap();
    std::fs::write(storage_root.path().join("Projects/db.kdbx.tmp"), b"new").unwrap();
    assert!(
        pc.node.storage_rename(phone_id, "Projects/db.kdbx.tmp", "Projects/db.kdbx", false).await.is_err()
    );
    assert_eq!(std::fs::read(storage_root.path().join("Projects/db.kdbx")).unwrap(), b"old");
    with_timeout(
        "replacing rename",
        pc.node.storage_rename(phone_id, "Projects/db.kdbx.tmp", "Projects/db.kdbx", true),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(storage_root.path().join("Projects/db.kdbx")).unwrap(), b"new");
    assert!(!storage_root.path().join("Projects/db.kdbx.tmp").exists());

    // `delete`: media file moves to trash even with `confirmed = false`; non-media requires `confirmed = true`.
    with_timeout("trash photo", pc.node.storage_delete(phone_id, "DCIM/photo.jpg", false)).await.unwrap();
    assert!(!storage_root.path().join("DCIM/photo.jpg").exists());
    assert_eq!(std::fs::read(trash_root.path().join("photo.jpg")).unwrap(), b"fake-jpeg-bytes");

    assert!(matches!(
        pc.node.storage_delete(phone_id, "Projects/renamed.bin", false).await,
        Err(Error::Denied)
    ));
    with_timeout("confirmed delete", pc.node.storage_delete(phone_id, "Projects/renamed.bin", true))
        .await
        .unwrap();
    assert!(!storage_root.path().join("Projects/renamed.bin").exists());

    // Path traversal, absolute paths, `/data`, and symlinks/junctions outside root are refused.
    for bad in ["..", "../outside.txt", "Documents/../../outside.txt", "/etc/passwd", "/data/data"] {
        assert!(pc.node.storage_list(phone_id, bad).await.is_err(), "list {bad}");
        assert!(pc.node.storage_read(phone_id, bad, 0, None).await.is_err(), "read {bad}");
        assert!(pc.node.storage_mkdir(phone_id, bad).await.is_err(), "mkdir {bad}");
        assert!(pc.node.storage_delete(phone_id, bad, true).await.is_err(), "delete {bad}");
    }
    if storage_root.path().join("escape_link").exists() {
        assert!(matches!(
            pc.node.storage_list(phone_id, "escape_link").await,
            Err(Error::Denied | Error::NotFound)
        ));
        assert!(matches!(
            pc.node.storage_read(phone_id, "escape_link/outside.txt", 0, None).await,
            Err(Error::Denied | Error::NotFound)
        ));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_thumb_round_trips_and_gates_by_capability_and_toggle() {
    use nectarlink_core::{
        STORAGE_MAX_THUMB_BYTES, STORAGE_MOUNT, STORAGE_READ, STORAGE_THUMB, StorageError,
    };

    // 1. An older phone that offers `storage.read` without `storage.thumb` is never asked.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut old_phone = device_with("OldPhone", DeviceKind::Phone, &[STORAGE_READ]).await;
    pair_qr(&mut pc, &mut old_phone).await;
    let (pc_id, old_id) = (pc.node.device_id(), old_phone.node.device_id());
    old_phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    assert!(
        matches!(pc.node.storage_thumb(old_id, "DCIM/IMG_1.jpg").await, Err(Error::Unsupported)),
        "older phone without storage.thumb capability is not queried"
    );
    assert!(
        old_phone.platform.storage_thumb_calls.lock().unwrap().is_empty(),
        "no RPC should have reached the older phone"
    );

    // 2. A newer phone with `storage.read` + `storage.thumb` enforces the `storage` toggle and round-trips JPEGs.
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_THUMB]).await;
    let sample_jpeg = tiny_jpeg(b'S');
    // Small in bytes, 6000x6000 in its header.
    let huge_jpeg = vec![
        0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x17, 0x70, 0x17, 0x70, 0x01, 0x01, 0x11, 0x00, 0xff, 0xd9,
    ];
    {
        let mut thumbs = phone.platform.storage_thumbs.lock().unwrap();
        thumbs.insert("DCIM/IMG_1.jpg".into(), Ok(sample_jpeg.clone()));
        thumbs.insert("DCIM/huge.jpg".into(), Ok(huge_jpeg));
        thumbs.insert("Documents/notes.txt".into(), Err(StorageError::Unsupported));
        thumbs.insert("DCIM/too_big.jpg".into(), Ok(vec![0xAA; STORAGE_MAX_THUMB_BYTES + 1]));
    }
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    // `storage` toggle is OFF by default on the phone -> Denied.
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/IMG_1.jpg").await, Err(Error::Denied)));
    assert!(
        phone.platform.storage_thumb_calls.lock().unwrap().is_empty(),
        "platform hook is not invoked while storage toggle is off"
    );

    // Turning `storage` on allows thumbnail requests.
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    let got = with_timeout("storage thumb", pc.node.storage_thumb(phone_id, "DCIM/IMG_1.jpg")).await.unwrap();
    assert_eq!(got, sample_jpeg);

    // Non-media files report Unsupported; missing files report NotFound; oversized replies are rejected as NotFound.
    assert!(matches!(pc.node.storage_thumb(phone_id, "Documents/notes.txt").await, Err(Error::Unsupported)));
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/missing.jpg").await, Err(Error::NotFound)));
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/too_big.jpg").await, Err(Error::NotFound)));
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/huge.jpg").await, Err(Error::Protocol(_))));

    // Invalid paths fail client-side validation before hitting the wire.
    assert!(matches!(pc.node.storage_thumb(phone_id, "../escape.jpg").await, Err(Error::Protocol(_))));
    assert!(matches!(pc.node.storage_thumb(phone_id, "").await, Err(Error::Protocol(_))));

    // Turning the PC's own `storage` toggle off denies locally without sending.
    pc.node.set_device_toggle(phone_id, "storage", false).unwrap();
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/IMG_1.jpg").await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_streams_ask_allow_once_when_proximity_is_unknown() {
    use nectarlink_core::{
        FolderStorage, ProximityRadio, ProximitySettings, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let storage_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    std::fs::write(storage_root.path().join("Documents/readme.txt"), b"0123456789abcdef").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(storage_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    phone
        .node
        .set_proximity_settings(pc_id, ProximitySettings { control: true, ..Default::default() })
        .unwrap();
    phone.node.set_proximity_radio(ProximityRadio::Off);
    pc_hears_proximity(&mut pc, phone_id, "can't tell", |v| {
        v.state == nectarlink_core::ProximityState::Unknown && v.gates.control
    })
    .await;

    // Read and write streams are storage access too: while the phone can't
    // tell, the owner's "Allow once" covers them just like a folder listing.
    phone.platform.proximity_allow.store(true, std::sync::atomic::Ordering::SeqCst);
    let (_, bytes) = with_timeout(
        "read after allow once",
        pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None),
    )
    .await
    .unwrap();
    assert_eq!(bytes, b"0123456789abcdef");

    let upload = storage_root.path().join("local.bin");
    std::fs::write(&upload, b"uploaded").unwrap();
    with_timeout(
        "write after allow once",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/uploaded.bin",
            &upload,
            Some("allow-once-write".into()),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(storage_root.path().join("Documents/uploaded.bin")).unwrap(), b"uploaded");
    assert_eq!(
        phone.platform.proximity_asks.lock().unwrap().as_slice(),
        &["storage".to_owned()],
        "the first approval covers this time away"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_streams_share_one_allow_once_and_stay_quiet_after_not_now() {
    use std::sync::atomic::Ordering::SeqCst;

    use nectarlink_core::{
        FolderStorage, ProximityRadio, ProximitySettings, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let storage_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    std::fs::write(storage_root.path().join("Documents/readme.txt"), b"0123456789abcdef").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(storage_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    phone
        .node
        .set_proximity_settings(pc_id, ProximitySettings { control: true, ..Default::default() })
        .unwrap();
    phone.node.set_proximity_radio(ProximityRadio::Off);
    pc_hears_proximity(&mut pc, phone_id, "can't tell", |v| {
        v.state == nectarlink_core::ProximityState::Unknown && v.gates.control
    })
    .await;

    // Reads in a burst while the owner takes a moment to say Not now: one
    // question on the phone, and its answer settles all of them.
    phone.platform.proximity_answer_ms.store(1000, SeqCst);
    let read = || pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None);
    let (first, second, third) =
        with_timeout("reads while asking", async { tokio::join!(read(), read(), read()) }).await;
    for refused in [&first, &second, &third] {
        assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    }
    assert_eq!(phone.platform.proximity_asks.lock().unwrap().as_slice(), &["storage".to_owned()]);

    // Right after Not now, the phone asks nothing: not for a read, a write
    // or a listing, even though the owner would allow it now.
    phone.platform.proximity_allow.store(true, SeqCst);
    let refused = with_timeout("read after not now", read()).await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    let upload = storage_root.path().join("local.bin");
    std::fs::write(&upload, b"uploaded").unwrap();
    let refused = with_timeout(
        "write after not now",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/uploaded.bin",
            &upload,
            Some("quiet-write".into()),
            None,
        ),
    )
    .await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    assert!(!storage_root.path().join("Documents/uploaded.bin").exists());
    let refused = with_timeout("listing after not now", pc.node.storage_list(phone_id, "Documents")).await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    assert_eq!(
        phone.platform.proximity_asks.lock().unwrap().len(),
        1,
        "no new question within the quiet time"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_camera_streams_to_the_pc_as_a_webcam() {
    webcam_round_trip(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_negotiates_hevc_only_with_an_advertising_receiver() {
    webcam_round_trip(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_mirroring_prefers_hevc_only_when_the_receiver_advertises_it() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_HEVC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    assert_eq!(phone.node.mirror_codecs(pc_id).unwrap(), ["h265", "h264"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_mirroring_uses_h264_for_receivers_without_hevc_support() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;

    assert_eq!(phone.node.mirror_codecs(pc.node.device_id()).unwrap(), ["h264"]);
}

async fn webcam_round_trip(hevc: bool) {
    use nectarlink_core::{MirrorSend, PacketKind};
    let mut caps = vec![nectarlink_core::WEBCAM_VIRTUAL];
    if hevc {
        caps.push(nectarlink_core::WEBCAM_HEVC);
    }
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &caps).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::WEBCAM_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let codecs = phone.node.webcam_codecs(pc_id).unwrap();
    assert_eq!(codecs, if hevc { vec!["h265", "h264"] } else { vec!["h264"] });

    let options = nectarlink_core::WebcamStart {
        camera: nectarlink_core::WEBCAM_CAMERA_BACK.into(),
        width: 1920,
        height: 1080,
        fps: 30,
        bitrate: 6_000_000,
    };
    with_timeout("webcam_start", pc.node.webcam_start(phone_id, options.clone())).await.unwrap();
    assert_eq!(*phone.platform.webcam_asks.lock().unwrap(), ["start back 1920x1080 @ 30"]);

    let stream = Arc::new(with_timeout("webcam_open", phone.node.webcam_open(pc_id)).await.unwrap());
    let config = nectarlink_core::WebcamConfig {
        codec: codecs[0].clone(),
        width: 1920,
        height: 1080,
        camera: nectarlink_core::WEBCAM_CAMERA_BACK.into(),
        fps: 30,
        max_height: 2160,
        picture: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 48_000]),
            sender.send(PacketKind::Frame, 33_333, vec![0; 3_200]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut pc, "webcam on", |e| matches!(e, NodeEvent::Webcam { on: true, .. }).then_some(())).await;

    let sink = pc.platform.webcam.clone();
    eventually("the packets in the sink", || sink.got.lock().unwrap().len() >= 3).await;
    assert_eq!(*sink.got.lock().unwrap(), ["config back 1920x1080 @ 30", "key 1 48000", "frame 33333 3200"]);

    pc.node.webcam_keyframe(phone_id).await;
    pc.node.webcam_stop(phone_id).await;
    wait_for(&mut pc, "webcam off", |e| matches!(e, NodeEvent::Webcam { on: false, .. }).then_some(())).await;

    let deadline = tokio::time::Instant::now() + WAIT;
    while !stream.is_closed() && tokio::time::Instant::now() < deadline {
        let s = stream.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(stream.is_closed(), "the phone's webcam stream closes");

    for wanted in ["keyframe", "stop"] {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !phone.platform.webcam_asks.lock().unwrap().iter().any(|a| a == wanted) {
            let asks = phone.platform.webcam_asks.lock().unwrap().clone();
            assert!(std::time::Instant::now() < deadline, "{wanted}: {asks:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    // Turning off the webcam device toggle refuses new requests.
    phone.node.set_device_toggle(pc_id, "webcam", false).unwrap();
    let refused = pc.node.webcam_start(phone_id, options).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_audio_volume_mute_output_devices_and_smart_clipboard_context_chips_flow_end_to_end() {
    use nectarlink_core::{AudioOutputDevice, ClipKind, DECK_ACTIONS, DeckState, PC_AUDIO};

    let mut pc =
        device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS, PC_AUDIO, "clipboard.sync"]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clipboard.sync"]).await;

    let initial_state = DeckState {
        playing: false,
        volume: 75,
        muted: false,
        mic_muted: Some(false),
        output_devices: vec![
            AudioOutputDevice {
                id: "{0.0.0.00000000}.{speakers-id}".into(),
                name: "Speakers (Realtek Audio)".into(),
                is_default: true,
            },
            AudioOutputDevice {
                id: "{0.0.0.00000000}.{headphones-id}".into(),
                name: "Headphones (USB DAC)".into(),
                is_default: false,
            },
        ],
        toggles_on: Vec::new(),
        wifi: None,
        bluetooth: None,
        locked: None,
    };
    pc.node.set_deck_state(initial_state.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Initial DeckState with active output devices arrives on connect.
    let got_state = wait_for(&mut phone, "initial deck state with output devices", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == initial_state => {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(got_state.default_output_name(), Some("Speakers (Realtek Audio)"));
    assert_eq!(got_state.output_devices.len(), 2);

    // Phone sets PC volume and mute (`pc_actions` is ON by default).
    with_timeout("set pc volume 40", phone.node.set_pc_audio(pc_id, Some(40), None)).await.unwrap();
    let after_vol = wait_for(&mut phone, "deck state volume 40", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && state.volume == 40 => {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(after_vol.volume, 40);
    assert!(!after_vol.muted);

    with_timeout("set pc mute true", phone.node.set_pc_audio(pc_id, None, Some(true))).await.unwrap();
    let after_mute = wait_for(&mut phone, "deck state muted true", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && state.muted => Some(state.clone()),
        _ => None,
    })
    .await;
    assert!(after_mute.muted);
    assert_eq!(*pc.platform.pc_audio_changes.lock().unwrap(), vec![(Some(40), None), (None, Some(true))]);

    // The phone's volume buttons reach the PC as such, so it can press its own keys (#643).
    with_timeout("volume buttons up", phone.node.set_pc_audio_by_keys(pc_id, Some(44), Some(false)))
        .await
        .unwrap();
    wait_for(&mut phone, "deck state volume 44", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && state.volume == 44 && !state.muted => {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(*pc.platform.pc_audio_by_keys.lock().unwrap(), vec![(Some(44), Some(false))]);
    assert_eq!(pc.platform.pc_audio_changes.lock().unwrap().len(), 2, "not as a level");

    // Out-of-range volume or empty request is rejected as a protocol error.
    assert!(matches!(phone.node.set_pc_audio(pc_id, Some(101), None).await, Err(Error::Protocol(_))));
    assert!(matches!(phone.node.set_pc_audio(pc_id, None, None).await, Err(Error::Protocol(_))));

    // When both `pc_actions` and `remote_input` are off, `set_pc_audio` is denied.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    assert!(matches!(phone.node.set_pc_audio(pc_id, Some(50), None).await, Err(Error::Denied)));

    // Switching the output is a PC action too.
    let headphones = "{0.0.0.00000000}.{headphones-id}".to_owned();
    assert!(matches!(phone.node.set_pc_audio_output(pc_id, headphones.clone()).await, Err(Error::Denied)));
    assert!(pc.platform.pc_audio_outputs.lock().unwrap().is_empty());

    // Turning `pc_actions` back on re-enables `set_pc_audio`.
    pc.node.set_device_toggle(phone_id, "pc_actions", true).unwrap();

    // The phone switches the PC to the headphones; its list then shows them as the default.
    with_timeout("switch pc output", phone.node.set_pc_audio_output(pc_id, headphones.clone()))
        .await
        .unwrap();
    let switched = wait_for(&mut phone, "deck state with headphones default", |e| match e {
        NodeEvent::DeckState { device, state }
            if *device == pc_id && state.default_output_name() == Some("Headphones (USB DAC)") =>
        {
            Some(state.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(switched.output_devices.iter().filter(|d| d.is_default).count(), 1);
    assert_eq!(*pc.platform.pc_audio_outputs.lock().unwrap(), vec![headphones]);
    assert!(matches!(phone.node.set_pc_audio_output(pc_id, String::new()).await, Err(Error::Protocol(_))));
    with_timeout("set pc audio unmute + 65", phone.node.set_pc_audio(pc_id, Some(65), Some(false)))
        .await
        .unwrap();

    // Phone as speaker needs the phone's `media` permission to start; stopping is always allowed.
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    assert!(matches!(
        phone.node.set_pc_audio(pc_id, Some(nectarlink_core::deck::PHONE_SPEAKER_ON), None).await,
        Err(Error::Denied)
    ));
    with_timeout(
        "phone speaker off while media is off",
        phone.node.set_pc_audio(pc_id, Some(nectarlink_core::deck::PHONE_SPEAKER_OFF), None),
    )
    .await
    .unwrap();
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    with_timeout(
        "phone speaker on",
        phone.node.set_pc_audio(pc_id, Some(nectarlink_core::deck::PHONE_SPEAKER_ON), None),
    )
    .await
    .unwrap();

    // Smart clipboard context chips: phone sends different text clips to PC,
    // and PC classifies each into at most 1 context chip (and None for OTP).
    let cases = [
        ("https://nectarlink.app/docs?ref=clip", Some((ClipKind::WebLink, "Open"))),
        (
            "1600 Amphitheatre Parkway, Mountain View, CA 94043",
            Some((ClipKind::StreetAddress, "Open in Maps")),
        ),
        ("+1 (415) 555-0199", Some((ClipKind::PhoneNumber, "Call"))),
        ("1Z999AA10123456784", Some((ClipKind::TrackingNumber, "Track"))),
        ("hello@nectarlink.app", Some((ClipKind::Email, "Email"))),
        ("Your verification code is 482910", None),
        ("Just a regular sentence with no special action.", None),
    ];

    for (text, expected) in cases {
        with_timeout("send clipboard", phone.node.send_clipboard(pc_id, text.into())).await.unwrap();
        wait_for(&mut pc, "clipboard received", |e| match e {
            NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
            _ => None,
        })
        .await;
        let suggestion = pc.node.last_clip_suggestion();
        match expected {
            Some((kind, label)) => {
                let (from, s) = suggestion.unwrap_or_else(|| panic!("expected chip for {text:?}"));
                assert_eq!(from, phone_id);
                assert_eq!(s.kind, kind, "wrong kind for {text:?}");
                assert_eq!(s.action_label(), label, "wrong label for {text:?}");
                assert!(!format!("{s:?}").contains(&s.target), "Debug must not leak target");
            }
            None => {
                assert!(suggestion.is_none(), "expected no chip for {text:?}, got {suggestion:?}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn live_notifications_and_task_notify_flow_end_to_end() {
    use nectarlink_core::{LivePoint, LiveSegment, NotificationLive, TaskNotify};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    // Post a regular notification and an older live notification: snapshot puts live first.
    let mut regular = note("n-regular", "com.chat", "Sam", false);
    regular.when = 2_000_000_000_000;
    let mut live_note = note("n-live", "com.rides", "Driver arriving", false);
    live_note.when = 1_500_000_000_000;
    live_note.live = Some(NotificationLive {
        v: 1,
        progress: Some(40),
        max: Some(100),
        indeterminate: false,
        chip: Some("4 min".into()),
        segments: vec![
            LiveSegment { length: 50, color: Some(0xFF4C_AF50) },
            LiveSegment { length: 50, color: None },
        ],
        points: vec![LivePoint { position: 50, color: Some(0xFFFF_C107) }],
        chronometer: false,
        countdown: false,
    });
    phone.node.notifications_reset(vec![regular, live_note.clone()]).await;

    let items = wait_for(&mut pc, "snapshot with live first", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(items.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(items[0].key, "n-live");
    assert_eq!(items[0].live.as_ref().and_then(|l| l.chip.as_deref()), Some("4 min"));
    assert_eq!(items[1].key, "n-regular");

    // Updating the live notification in place delivers the updated progress and chip.
    live_note.live.as_mut().unwrap().progress = Some(85);
    live_note.live.as_mut().unwrap().chip = Some("1 min".into());
    phone.node.notification_posted(live_note).await;
    let updated = wait_for(&mut pc, "live update posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification }
            if *device == phone_id && notification.key == "n-live" =>
        {
            Some(notification.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(updated.live.as_ref().and_then(|l| l.progress), Some(85));
    assert_eq!(updated.live.as_ref().and_then(|l| l.chip.as_deref()), Some("1 min"));

    // PC sends an active task notification and then a completion task notification to the phone.
    let running = TaskNotify {
        id: "task-build-1".into(),
        title: "cargo build --release".into(),
        active: true,
        elapsed_ms: 1_500,
        exit_code: None,
    };
    with_timeout("task_notify running", pc.node.task_notify(Some(phone_id), running.clone()))
        .await
        .expect("task_notify running succeeds");

    let done = TaskNotify {
        id: "task-build-1".into(),
        title: "cargo build --release".into(),
        active: false,
        elapsed_ms: 42_000,
        exit_code: Some(0),
    };
    with_timeout("task_notify done", pc.node.task_notify(None, done.clone()))
        .await
        .expect("task_notify done succeeds");

    // A new session or a refresh re-sends the running task with its elapsed time moved on, so
    // the phone may see it more than once before the completion.
    let recorded = phone.platform.tasks.lock().unwrap().clone();
    let (last, updates) = recorded.split_last().expect("task updates recorded");
    assert_eq!(last, &done);
    assert_eq!(updates.first(), Some(&running));
    for update in updates {
        assert_eq!(update.id, running.id);
        assert!(update.active && update.exit_code.is_none());
        assert!(update.elapsed_ms >= running.elapsed_ms);
    }

    // With the PC's notifications off on the phone, a task's end only takes
    // down what was shown: no "finished" notification.
    phone.node.set_device_toggle(pc.node.device_id(), "notifications", false).unwrap();
    let failed = TaskNotify { id: "task-build-2".into(), exit_code: Some(1), ..done.clone() };
    with_timeout("task_notify done while off", pc.node.task_notify(Some(phone_id), failed.clone()))
        .await
        .expect("a task's end still goes through");
    let last = phone.platform.tasks.lock().unwrap().last().cloned().expect("recorded");
    assert_eq!(last, TaskNotify { exit_code: None, ..failed });
}

#[tokio::test(flavor = "multi_thread")]
async fn material_you_accent_syncs_updates_live_and_persists_offline() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    // Set initial Material You seed on the phone before pairing.
    phone.node.update_accent(Some(0xFF8A_5100)).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let paired = pc.node.paired_devices().unwrap();
    assert_eq!(paired.len(), 1);
    assert_eq!(paired[0].info.accent, Some(0xFF8A_5100));

    // Live wallpaper change on the phone sends HelloUpdate via update_accent.
    phone.node.update_accent(Some(0xFF00_FF00)).await;
    let info1 = wait_for(&mut pc, "accent updated to green", |e| match e {
        NodeEvent::PeerInfoChanged { device, info }
            if *device == phone_id && info.accent == Some(0xFF00_FF00) =>
        {
            Some(info.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(info1.accent, Some(0xFF00_FF00));
    assert_eq!(pc.node.paired_devices().unwrap()[0].info.accent, Some(0xFF00_FF00));

    // When the phone later updates DeviceInfo with accent = None (e.g. name change),
    // the PC preserves the phone's last stored seed in SQLite and in PeerInfoChanged.
    let mut renamed = info("Pixel Pro", DeviceKind::Phone);
    renamed.accent = None;
    phone.node.update_device_info(renamed).await;
    let info2 = wait_for(&mut pc, "renamed with preserved accent", |e| match e {
        NodeEvent::PeerInfoChanged { device, info } if *device == phone_id && info.name == "Pixel Pro" => {
            Some(info.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(info2.accent, Some(0xFF00_FF00));
    assert_eq!(pc.node.paired_devices().unwrap()[0].info.accent, Some(0xFF00_FF00));
}

#[tokio::test(flavor = "multi_thread")]
async fn timeline_records_files_clips_links_photos_recordings_and_sessions_without_duplicating_clips() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_VIEW, MirrorConfig, PHOTOS_READ, PHOTOS_SHOW, PacketKind, RECORDER,
        RecordingMarker, TimelineKind, TimelineQuery, WEBCAM_STREAM, WEBCAM_VIRTUAL, WebcamConfig,
    };

    let mut pc =
        device_with("Desktop", DeviceKind::Desktop, &[PHOTOS_SHOW, RECORDER, MIRROR_VIEW, WEBCAM_VIRTUAL])
            .await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[PHOTOS_READ, MIRROR_CAPTURE, WEBCAM_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // 1. Outgoing & incoming file transfer.
    let file_path = phone.dir.path().join("report.pdf");
    std::fs::write(&file_path, b"quarterly report").unwrap();
    let tid = phone
        .node
        .send_files(
            pc_id,
            vec![OutgoingFile {
                name: "report.pdf".into(),
                folder: None,
                source: FileSource::Path(file_path),
            }],
        )
        .await
        .unwrap();
    let _ = wait_transfer(&mut pc, &tid, "report.pdf", saved).await;

    // 2. Text clip (stored by ref_id only, never duplicated in SQLite) + OTP clip (excluded).
    let secret_clip = "super-unique-clipboard-payload-998877";
    phone.node.send_clipboard(pc_id, secret_clip.into()).await.unwrap();
    wait_for(&mut pc, "clip received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    phone
        .node
        .send_clipboard(pc_id, "Your verification code is 482910. Do not share this OTP.".into())
        .await
        .unwrap();
    wait_for(&mut pc, "otp clip received", |e| match e {
        NodeEvent::ClipboardReceived { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // 3. Web link and map handoff opened.
    phone.node.open_link(pc_id, "https://nectarlink.app/timeline".into()).await.unwrap();
    phone.node.open_link(pc_id, "geo:37.7749,-122.4194?q=San+Francisco".into()).await.unwrap();

    // 4. Photo saved from phone.
    let photo_path = phone.dir.path().join("IMG_100.jpg");
    std::fs::write(&photo_path, b"\xff\xd8\xff\xd9").unwrap();
    phone.platform.photos.lock().unwrap().insert("media:100".into(), photo_path);
    let ptid = pc.node.fetch_photo(phone_id, "media:100".into()).await.unwrap();
    let _ = wait_transfer(&mut pc, &ptid, "IMG_100.jpg", saved).await;

    // 5. Voice recording with markers.
    let rec_path = phone.dir.path().join("Voice_01.m4a");
    std::fs::write(&rec_path, b"fake-m4a-audio").unwrap();
    let rtid = phone
        .node
        .send_recording(
            pc_id,
            OutgoingFile { name: "Voice_01.m4a".into(), folder: None, source: FileSource::Path(rec_path) },
            vec![RecordingMarker { at_ms: 1000, label: Some("Intro".into()) }],
        )
        .await
        .unwrap();
    let _ = wait_transfer(&mut pc, &rtid, "Voice_01.m4a", saved).await;

    // 6. Screen mirroring session & webcam session (start/end recorded as one line with duration).
    let mstream = phone.node.mirror_open(pc_id).await.unwrap();
    let mcfg =
        MirrorConfig { codec: "h264".into(), width: 1080, height: 2400, session: 0, display: None }.to_cbor();
    let _ = tokio::task::block_in_place(|| mstream.send(PacketKind::Config, 0, mcfg));
    wait_for(&mut pc, "mirroring started", |e| match e {
        NodeEvent::Mirroring { device, on: true, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    mstream.close();
    wait_for(&mut pc, "mirroring ended", |e| match e {
        NodeEvent::Mirroring { device, on: false, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let wstream = phone.node.webcam_open(pc_id).await.unwrap();
    let wcfg = WebcamConfig {
        codec: "h264".into(),
        width: 1280,
        height: 720,
        camera: "back".into(),
        fps: 30,
        max_height: 1080,
        picture: None,
    }
    .to_cbor();
    let _ = tokio::task::block_in_place(|| wstream.send(PacketKind::Config, 0, wcfg));
    wait_for(&mut pc, "webcam started", |e| match e {
        NodeEvent::Webcam { device, on: true } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    wstream.close();
    wait_for(&mut pc, "webcam ended", |e| match e {
        NodeEvent::Webcam { device, on: false } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Query the PC's timeline.
    let page = pc.node.timeline_page(&TimelineQuery::default()).unwrap();
    let kinds: Vec<TimelineKind> = page.entries.iter().map(|i| i.kind).collect();
    assert!(kinds.contains(&TimelineKind::File), "expected File in {kinds:?}");
    assert!(kinds.contains(&TimelineKind::Clip), "expected Clip in {kinds:?}");
    assert!(kinds.contains(&TimelineKind::Link), "expected Link in {kinds:?}");
    let geo_item = page
        .entries
        .iter()
        .find(|i| i.kind == TimelineKind::Link && i.detail == "geo:37.7749,-122.4194?q=San+Francisco")
        .expect("geo link recorded with raw URI in detail");
    assert_eq!(geo_item.title, "San Francisco on a map");
    assert!(kinds.contains(&TimelineKind::Photo), "expected Photo in {kinds:?}");
    assert!(kinds.contains(&TimelineKind::Recording), "expected Recording in {kinds:?}");
    assert!(
        kinds.iter().filter(|&&k| k == TimelineKind::Session).count() >= 2,
        "expected Mirror and Webcam sessions in {kinds:?}"
    );
    for session_item in page.entries.iter().filter(|i| i.kind == TimelineKind::Session) {
        assert!(session_item.duration_secs >= 1, "session must record duration >= 1s");
    }

    // Verify OTP was never recorded in the timeline.
    let otp_search = pc
        .node
        .timeline_page(&TimelineQuery { search: Some("482910".into()), ..TimelineQuery::default() })
        .unwrap();
    assert!(otp_search.entries.is_empty(), "OTP must never appear in timeline");

    // Verify clip content is resolved in memory for search and display, but NEVER stored in SQLite!
    let clip_search = pc
        .node
        .timeline_page(&TimelineQuery {
            search: Some("super-unique-clipboard".into()),
            ..TimelineQuery::default()
        })
        .unwrap();
    assert_eq!(clip_search.entries.len(), 1);
    assert_eq!(clip_search.entries[0].kind, TimelineKind::Clip);
    assert_eq!(clip_search.entries[0].title, secret_clip);
    let clip_ref = clip_search.entries[0].ref_id.clone().expect("clip has ref_id");

    let sqlite_bytes = std::fs::read(pc.dir.path().join("nectarlink.db")).unwrap();
    let wal_bytes = std::fs::read(pc.dir.path().join("nectarlink.db-wal")).unwrap_or_default();
    assert!(
        !sqlite_bytes.windows(secret_clip.len()).any(|w| w == secret_clip.as_bytes())
            && !wal_bytes.windows(secret_clip.len()).any(|w| w == secret_clip.as_bytes()),
        "SQLite database must never duplicate clip content"
    );

    // Deleting the clip from clipboard history also removes its timeline entry.
    assert!(pc.node.delete_clipboard_history(&clip_ref));
    let after_del = pc
        .node
        .timeline_page(&TimelineQuery { kind: Some(TimelineKind::Clip), ..TimelineQuery::default() })
        .unwrap();
    assert!(after_del.entries.is_empty(), "deleting clip removes linked timeline entry");
}

#[tokio::test(flavor = "multi_thread")]
async fn messaging_style_notifications_populate_unified_chat_threads_and_reply() {
    use nectarlink_core::{NotificationChatMessage, NotificationConversation};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    let now_ms = 1_760_000_000_000i64;
    let mut wa_note = note("wa|maya", "com.whatsapp", "Maya Lin", true);
    wa_note.app_name = "WhatsApp".into();
    wa_note.when = now_ms - 60_000;
    wa_note.conversation = Some(NotificationConversation {
        v: 1,
        title: "Maya Lin".into(),
        group: false,
        avatar: Some(vec![0xff, 0xd8, 1, 2]),
        messages: vec![
            NotificationChatMessage {
                sender: Some("Maya Lin".into()),
                text: "Are you free for a quick sync?".into(),
                time: now_ms - 120_000,
                self_sent: false,
                avatar: None,
            },
            NotificationChatMessage {
                sender: Some("Maya Lin".into()),
                text: "Sent over the deck too".into(),
                time: now_ms - 60_000,
                self_sent: false,
                avatar: None,
            },
        ],
    });

    phone.node.notification_posted(wa_note).await;
    let changed_thread = wait_for(&mut pc, "chat thread updated from notification", |e| match e {
        NodeEvent::SmsChanged { device, thread: Some(tid) }
            if *device == phone_id && tid.starts_with("chat:") =>
        {
            Some(tid.clone())
        }
        _ => None,
    })
    .await;

    let threads = pc.node.chat_threads(phone_id);
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].thread_id, changed_thread);
    assert_eq!(threads[0].app, "com.whatsapp");
    assert_eq!(threads[0].app_name, "WhatsApp");
    assert_eq!(threads[0].title, "Maya Lin");
    assert!(!threads[0].is_group);
    assert_eq!(threads[0].unread, 2);
    assert!(threads[0].can_reply());
    assert!(threads[0].app_icon.is_some());
    assert!(threads[0].avatar.is_some());

    let msgs = pc.node.chat_messages(phone_id, &changed_thread, 20);
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].text, "Sent over the deck too");
    assert_eq!(msgs[1].text, "Are you free for a quick sync?");

    // Reply directly from the unified conversation thread.
    with_timeout(
        "reply_chat_thread",
        pc.node.reply_chat_thread(phone_id, &changed_thread, "Give me 5 minutes!".into()),
    )
    .await
    .unwrap();
    assert_eq!(
        *phone.platform.actions.lock().unwrap(),
        vec![("wa|maya".into(), "0".into(), Some("Give me 5 minutes!".into()))]
    );

    let after_reply = pc.node.chat_thread(phone_id, &changed_thread).unwrap();
    assert_eq!(after_reply.unread, 0);
    assert_eq!(after_reply.snippet, "You: Give me 5 minutes!");
    let msgs = pc.node.chat_messages(phone_id, &changed_thread, 20);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0].text, "Give me 5 minutes!");
    assert!(msgs[0].self_sent);

    // Removing the notification disables inline reply while keeping local history.
    phone.node.notification_removed("wa|maya".into()).await;
    wait_for(&mut pc, "chat reply availability changed", |e| match e {
        NodeEvent::SmsChanged { device, thread: Some(tid) }
            if *device == phone_id && tid == &changed_thread =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut pc, "notification removed", |e| match e {
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id && key == "wa|maya" => Some(()),
        _ => None,
    })
    .await;
    let after_removed = pc.node.chat_thread(phone_id, &changed_thread).unwrap();
    assert!(!after_removed.can_reply());
    assert!(matches!(
        pc.node.reply_chat_thread(phone_id, &changed_thread, "Still there?".into()).await,
        Err(Error::NotFound)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn mms_image_attachments_send_over_sms_service() {
    use nectarlink_core::{SMS_MAX_ATTACHMENT_BYTES, SmsAttachment};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::SMS_SHOW]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::SMS_READ, nectarlink_core::SMS_SEND])
            .await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let jpeg = SmsAttachment { mime: "image/jpeg".into(), data: vec![0xff, 0xd8, 1, 2, 3, 4] };
    let png = SmsAttachment { mime: "image/png".into(), data: vec![0x89, b'P', b'N', b'G', 5, 6] };

    // Send MMS with both caption and a JPEG attachment.
    with_timeout(
        "send mms with caption",
        pc.node.send_sms_with_attachments(
            phone_id,
            vec!["+15550100".into()],
            "Check this out".into(),
            vec![jpeg.clone()],
        ),
    )
    .await
    .unwrap();

    // Send image-only MMS (empty body, PNG attachment).
    with_timeout(
        "send image-only mms",
        pc.node.send_sms_with_attachments(
            phone_id,
            vec!["+15550188".into()],
            String::new(),
            vec![png.clone()],
        ),
    )
    .await
    .unwrap();

    let sent = phone.platform.mms_sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].0, vec!["+15550100".to_owned()]);
    assert_eq!(sent[0].1, "Check this out");
    assert_eq!(sent[0].2, vec![jpeg.clone()]);
    assert_eq!(sent[1].0, vec!["+15550188".to_owned()]);
    assert_eq!(sent[1].1, "");
    assert_eq!(sent[1].2, vec![png.clone()]);

    // Unsupported MIME type is rejected as a protocol error; oversized or too many attachments return TooLarge.
    let bad_mime = SmsAttachment { mime: "application/x-executable".into(), data: vec![1, 2, 3] };
    assert!(matches!(
        pc.node
            .send_sms_with_attachments(phone_id, vec!["+15550100".into()], String::new(), vec![bad_mime])
            .await,
        Err(Error::Protocol(_))
    ));
    assert!(matches!(
        pc.node
            .send_sms_with_attachments(phone_id, vec!["+15550100".into()], String::new(), vec![jpeg, png])
            .await,
        Err(Error::TooLarge)
    ));
    let oversized =
        SmsAttachment { mime: "image/jpeg".into(), data: vec![0u8; SMS_MAX_ATTACHMENT_BYTES + 1] };
    assert!(matches!(
        pc.node
            .send_sms_with_attachments(phone_id, vec!["+15550100".into()], String::new(), vec![oversized])
            .await,
        Err(Error::TooLarge)
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn continuity_camera_photo_and_scan_flow() {
    use nectarlink_core::{CameraCaptureMode, CameraCaptureResultMeta};

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    assert_eq!(
        pc.node.capabilities(phone_id).unwrap().state("camera.continuity"),
        Some(FeatureState::Available)
    );

    // 1. Request a photo capture from PC.
    with_timeout(
        "request photo capture",
        pc.node.request_camera_capture(phone_id, "req-photo-1".into(), CameraCaptureMode::Photo),
    )
    .await
    .unwrap();

    let (req_peer, req_id, req_mode) = wait_for(&mut phone, "photo capture requested", |e| match e {
        NodeEvent::CameraCaptureRequested { device, request_id, mode } => {
            Some((*device, request_id.clone(), *mode))
        }
        _ => None,
    })
    .await;
    assert_eq!(req_peer, pc_id);
    assert_eq!(req_id, "req-photo-1");
    assert_eq!(req_mode, CameraCaptureMode::Photo);

    let fake_jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 0xFF, 0xD9];
    let photo_meta = CameraCaptureResultMeta {
        request_id: "req-photo-1".into(),
        mode: CameraCaptureMode::Photo,
        file_name: "IMG_20260409.jpg".into(),
        mime: "image/jpeg".into(),
        size: fake_jpeg.len() as u64,
        width: 1920,
        height: 1080,
    };
    with_timeout(
        "send photo capture result",
        phone.node.send_camera_capture_result(pc_id, photo_meta, fake_jpeg.clone()),
    )
    .await
    .unwrap();

    let (recv_peer, recv_id, recv_mode, recv_name, recv_mime, recv_w, recv_h, recv_data, saved_path) =
        wait_for(&mut pc, "photo capture received", |e| match e {
            NodeEvent::CameraCaptureReceived {
                device,
                request_id,
                mode,
                file_name,
                mime,
                width,
                height,
                data,
                saved_path,
            } => Some((
                *device,
                request_id.clone(),
                *mode,
                file_name.clone(),
                mime.clone(),
                *width,
                *height,
                data.clone(),
                saved_path.clone(),
            )),
            _ => None,
        })
        .await;
    assert_eq!(recv_peer, phone_id);
    assert_eq!(recv_id, "req-photo-1");
    assert_eq!(recv_mode, CameraCaptureMode::Photo);
    assert_eq!(recv_name, "IMG_20260409.jpg");
    assert_eq!(recv_mime, "image/jpeg");
    assert_eq!(recv_w, 1920);
    assert_eq!(recv_h, 1080);
    assert_eq!(recv_data, fake_jpeg);
    let path = saved_path.expect("saved to downloads_dir");
    assert_eq!(std::fs::read(&path).unwrap(), fake_jpeg);

    // 2. Request a document scan from PC.
    with_timeout(
        "request scan capture",
        pc.node.request_camera_capture(phone_id, "req-scan-2".into(), CameraCaptureMode::Scan),
    )
    .await
    .unwrap();

    let (_, scan_id, scan_mode) = wait_for(&mut phone, "scan capture requested", |e| match e {
        NodeEvent::CameraCaptureRequested { device, request_id, mode } => {
            Some((*device, request_id.clone(), *mode))
        }
        _ => None,
    })
    .await;
    assert_eq!(scan_id, "req-scan-2");
    assert_eq!(scan_mode, CameraCaptureMode::Scan);

    let fake_scan = vec![0xFF, 0xD8, 0xFF, 0xDB, 9, 8, 7, 6, 5, 0xFF, 0xD9];
    let scan_meta = CameraCaptureResultMeta {
        request_id: "req-scan-2".into(),
        mode: CameraCaptureMode::Scan,
        // A drive-prefixed name must still land in the downloads folder.
        file_name: "C:Scan_20260409.jpg".into(),
        mime: "image/jpeg".into(),
        size: fake_scan.len() as u64,
        width: 1654,
        height: 2339,
    };
    with_timeout(
        "send scan capture result",
        phone.node.send_camera_capture_result(pc_id, scan_meta, fake_scan.clone()),
    )
    .await
    .unwrap();

    let (_, got_scan_id, got_scan_mode, got_scan_name, _, got_w, got_h, got_scan_data, got_scan_path) =
        wait_for(&mut pc, "scan capture received", |e| match e {
            NodeEvent::CameraCaptureReceived {
                device,
                request_id,
                mode,
                file_name,
                mime,
                width,
                height,
                data,
                saved_path,
            } => Some((
                *device,
                request_id.clone(),
                *mode,
                file_name.clone(),
                mime.clone(),
                *width,
                *height,
                data.clone(),
                saved_path.clone(),
            )),
            _ => None,
        })
        .await;
    assert_eq!(got_scan_id, "req-scan-2");
    assert_eq!(got_scan_mode, CameraCaptureMode::Scan);
    assert_eq!(got_scan_name, "C_Scan_20260409.jpg");
    assert_eq!(got_w, 1654);
    assert_eq!(got_h, 2339);
    assert_eq!(got_scan_data, fake_scan);
    let got_scan_path = got_scan_path.unwrap();
    assert!(got_scan_path.exists());
    assert_eq!(got_scan_path.parent(), path.parent());
    assert_eq!(got_scan_path.file_name().unwrap(), "C_Scan_20260409.jpg");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn continuity_camera_cancel_propagates() {
    use nectarlink_core::CameraCaptureMode;

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Phone cancels an active request -> PC receives CameraCaptureCancelled.
    with_timeout(
        "request capture 1",
        pc.node.request_camera_capture(phone_id, "req-cancel-1".into(), CameraCaptureMode::Photo),
    )
    .await
    .unwrap();
    wait_for(&mut phone, "capture 1 requested", |e| match e {
        NodeEvent::CameraCaptureRequested { request_id, .. } if request_id == "req-cancel-1" => Some(()),
        _ => None,
    })
    .await;

    with_timeout(
        "phone cancels capture 1",
        phone.node.cancel_camera_capture(pc_id, "req-cancel-1".into(), Some("user dismissed".into())),
    )
    .await
    .unwrap();

    let (from, id, reason) = wait_for(&mut pc, "pc sees cancel 1", |e| match e {
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            Some((*device, request_id.clone(), reason.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(from, phone_id);
    assert_eq!(id, "req-cancel-1");
    assert_eq!(reason.as_deref(), Some("user dismissed"));

    // PC cancels an active request -> Phone receives CameraCaptureCancelled.
    with_timeout(
        "request capture 2",
        pc.node.request_camera_capture(phone_id, "req-cancel-2".into(), CameraCaptureMode::Scan),
    )
    .await
    .unwrap();
    wait_for(&mut phone, "capture 2 requested", |e| match e {
        NodeEvent::CameraCaptureRequested { request_id, .. } if request_id == "req-cancel-2" => Some(()),
        _ => None,
    })
    .await;

    with_timeout(
        "pc cancels capture 2",
        pc.node.cancel_camera_capture(phone_id, "req-cancel-2".into(), Some("cancelled on PC".into())),
    )
    .await
    .unwrap();

    let (from2, id2, reason2) = wait_for(&mut phone, "phone sees cancel 2", |e| match e {
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            Some((*device, request_id.clone(), reason.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(from2, pc_id);
    assert_eq!(id2, "req-cancel-2");
    assert_eq!(reason2.as_deref(), Some("cancelled on PC"));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn continuity_camera_respects_photos_toggle() {
    use nectarlink_core::CameraCaptureMode;

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (_pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Turning off photos toggle on PC blocks outgoing request_camera_capture with Error::Denied.
    pc.node.set_device_toggle(phone_id, "photos", false).unwrap();
    let res =
        pc.node.request_camera_capture(phone_id, "req-denied-pc".into(), CameraCaptureMode::Photo).await;
    assert!(matches!(res, Err(Error::Denied)));

    // Re-enable on PC, but disable photos toggle on phone -> phone replies with cancel.
    pc.node.set_device_toggle(phone_id, "photos", true).unwrap();
    phone.node.set_device_toggle(pc.node.device_id(), "photos", false).unwrap();
    with_timeout(
        "request with phone photos toggle off",
        pc.node.request_camera_capture(phone_id, "req-denied-phone".into(), CameraCaptureMode::Photo),
    )
    .await
    .unwrap();

    let (from, id, reason) = wait_for(&mut pc, "phone cancels because photos off", |e| match e {
        NodeEvent::CameraCaptureCancelled { device, request_id, reason } => {
            Some((*device, request_id.clone(), reason.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(from, phone_id);
    assert_eq!(id, "req-denied-phone");
    assert!(reason.unwrap_or_default().contains("photos"));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phones_wallpaper_comes_when_asked_again_on_change_and_respects_both_photos_toggles() {
    use nectarlink_core::{Wallpaper, wallpaper};
    use std::sync::atomic::Ordering;

    fn jpeg(fill: u8) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x03, 0x0C, 0x01, 0x68, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(30_000, fill);
        bytes
    }
    async fn next_wallpaper(pc: &mut TestDevice, phone: nectarlink_core::DeviceId, what: &str) -> Wallpaper {
        wait_for(pc, what, |e| match e {
            NodeEvent::Wallpaper { device, wallpaper } if *device == phone => Some(wallpaper.clone()),
            _ => None,
        })
        .await
    }

    let mut pc = device("PC", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[wallpaper::SEND]).await;
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(1)));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 0, "not read before a PC asks");

    // Asked: it comes right away.
    with_timeout("watch the wallpaper", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "the wallpaper").await, Wallpaper::picture(jpeg(1)));

    // Changed on the phone: read once and sent again.
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(2)));
    phone.node.wallpaper_changed().await;
    assert_eq!(next_wallpaper(&mut pc, phone_id, "the new wallpaper").await, Wallpaper::picture(jpeg(2)));
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 2);

    // Told of a change that changed nothing (Android does on colour changes):
    // read again, and the same picture isn't sent again. Were it sent, it
    // would come before the next event below.
    phone.node.wallpaper_changed().await;
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 3);

    // Photos off for this PC on the phone: no picture, and it says why.
    phone.node.set_device_toggle(pc_id, "photos", false).unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "photos off").await, Wallpaper::without(wallpaper::OFF));
    phone.node.set_device_toggle(pc_id, "photos", true).unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "photos on again").await, Wallpaper::picture(jpeg(2)));
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 3, "the picture read last is kept");

    // A live wallpaper: no picture, and why.
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::without(wallpaper::LIVE));
    phone.node.wallpaper_changed().await;
    assert_eq!(
        next_wallpaper(&mut pc, phone_id, "a live wallpaper").await,
        Wallpaper::without(wallpaper::LIVE)
    );

    // A picture the phone's app made too big never goes out.
    *phone.platform.wallpaper.lock().unwrap() =
        Some(Wallpaper::picture(vec![0xFF; wallpaper::MAX_BYTES + 10]));
    phone.node.wallpaper_changed().await;
    assert_eq!(
        next_wallpaper(&mut pc, phone_id, "a picture too big").await,
        Wallpaper::without(wallpaper::NONE)
    );

    // Stopped: a change isn't even read.
    with_timeout("stop watching", pc.node.watch_wallpaper(phone_id, false)).await.unwrap();
    let reads = phone.platform.wallpaper_reads.load(Ordering::SeqCst);
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(3)));
    phone.node.wallpaper_changed().await;
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), reads, "nobody watches");

    // Changed while nobody watched and the phone's app wasn't listening: the
    // next PC to ask gets the new one, not the one kept from before.
    with_timeout("watch again", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    assert_eq!(next_wallpaper(&mut pc, phone_id, "watched again").await, Wallpaper::picture(jpeg(3)));
    with_timeout("stop again", pc.node.watch_wallpaper(phone_id, false)).await.unwrap();
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(4)));
    with_timeout("watch once more", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    assert_eq!(
        next_wallpaper(&mut pc, phone_id, "the one changed unseen").await,
        Wallpaper::picture(jpeg(4))
    );
    with_timeout("stop once more", pc.node.watch_wallpaper(phone_id, false)).await.unwrap();

    // Photos off for the phone on this PC: it doesn't ask.
    pc.node.set_device_toggle(phone_id, "photos", false).unwrap();
    assert!(matches!(pc.node.watch_wallpaper(phone_id, true).await, Err(Error::Denied)));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_wallpaper_read_holds_up_nothing_else_from_that_pc() {
    use nectarlink_core::{Wallpaper, wallpaper};
    use std::sync::atomic::Ordering;

    let mut pc = device("PC", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[wallpaper::SEND]).await;
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::without(wallpaper::LIVE));
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (entered, reading) = tokio::sync::oneshot::channel();
    let (release, resume) = std::sync::mpsc::channel();
    *phone.platform.wallpaper_pause.lock().unwrap() = Some((entered, resume));
    with_timeout("watch the wallpaper", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
    with_timeout("the phone starts reading it", reading).await.unwrap();

    // While that read takes its time, the PC asking again and anything else
    // it sends are answered at once.
    let quick = Duration::from_secs(3);
    tokio::time::timeout(quick, pc.node.watch_wallpaper(phone_id, true))
        .await
        .expect("asking again isn't held up by the read")
        .unwrap();
    tokio::time::timeout(quick, pc.node.ring(phone_id, true))
        .await
        .expect("a ring isn't held up by the read")
        .unwrap();

    release.send(()).unwrap();
    let got = wait_for(&mut pc, "the wallpaper", |e| match e {
        NodeEvent::Wallpaper { device, wallpaper } if *device == phone_id => Some(wallpaper.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got, Wallpaper::without(wallpaper::LIVE));
    assert_eq!(phone.platform.wallpaper_reads.load(Ordering::SeqCst), 1, "read once for both asks");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_from_before_wallpapers_isnt_asked() {
    // A 0.1.6 phone doesn't offer `wallpaper.send`: the PC doesn't send it
    // a message it would only refuse, and keeps its own look.
    let mut pc = device("PC", DeviceKind::Desktop).await;
    let mut phone = device("Older phone", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    assert!(!pc.node.peer_offers(phone_id, nectarlink_core::wallpaper::SEND));
    assert!(matches!(pc.node.watch_wallpaper(phone_id, true).await, Err(Error::Unsupported)));
    assert_eq!(phone.platform.wallpaper_reads.load(std::sync::atomic::Ordering::SeqCst), 0);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_capture_the_pc_never_asked_for_isnt_saved() {
    use nectarlink_core::{CameraCaptureMode, CameraCaptureResultMeta};

    let mut pc = device_with("pc", DeviceKind::Desktop, &["camera.continuity"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["camera.capture"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let picture = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4, 0xFF, 0xD9];
    let meta = CameraCaptureResultMeta {
        request_id: "never-asked".into(),
        mode: CameraCaptureMode::Photo,
        file_name: "unasked.jpg".into(),
        mime: "image/jpeg".into(),
        size: picture.len() as u64,
        width: 1,
        height: 1,
    };
    let sent =
        with_timeout("send an unasked capture", phone.node.send_camera_capture_result(pc_id, meta, picture))
            .await;
    assert!(sent.is_err(), "the PC turns it away");
    assert!(!pc.dir.path().join("received").join("unasked.jpg").exists());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn data_retention_counts_and_clear_all_local_data_preserves_pairing_and_settings() {
    use nectarlink_core::{
        Notification, NotificationAction, NotificationChatMessage, NotificationConversation,
    };

    let mut pc = device_with("pc", DeviceKind::Desktop, &["notify.show", "clip.write"]).await;
    let mut phone = device_with("phone", DeviceKind::Phone, &["notify.mirror", "notify.reply"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Configure non-default retention and a device toggle on PC.
    pc.node
        .set_timeline_retention(nectarlink_core::timeline::TimelineRetention {
            max_days: 30,
            max_entries: 5000,
        })
        .unwrap();
    pc.node.set_device_toggle(phone_id, "clipboard", true).unwrap();

    // Send a clipboard item from phone -> PC.
    with_timeout("send clip", phone.node.send_clipboard(pc_id, "Secret recipe notes".into())).await.unwrap();
    wait_for(&mut pc, "clip history changed", |e| match e {
        NodeEvent::ClipboardHistoryChanged => Some(()),
        _ => None,
    })
    .await;

    // Post a MessagingStyle chat notification from phone -> PC.
    let note = Notification {
        key: "sig|sam".into(),
        app: "org.thoughtcrime.securesms".into(),
        app_name: "Signal".into(),
        title: Some("Sam Rivera".into()),
        text: Some("Dinner at 7?".into()),
        sub: None,
        when: 1_760_000_000_000,
        actions: vec![NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true }],
        silent: false,
        ongoing: false,
        sounded: false,
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            title: "Sam Rivera".into(),
            group: false,
            avatar: None,
            messages: vec![NotificationChatMessage {
                sender: Some("Sam Rivera".into()),
                text: "Dinner at 7?".into(),
                time: 1_760_000_000_000,
                self_sent: false,
                avatar: None,
            }],
        }),
    };
    phone.node.notification_posted(note).await;
    wait_for(&mut pc, "chat sms changed", |e| match e {
        NodeEvent::SmsChanged { device, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let counts = pc.node.data_retention_counts();
    assert!(counts.clipboard_items >= 1);
    assert!(counts.timeline_items >= 1);
    assert_eq!(counts.timeline_retention_days, 30);
    assert_eq!(counts.chat_threads, 1);
    assert_eq!(counts.chat_messages, 1);

    // Clear everything on PC: all history and caches become 0, while pairing and settings remain intact.
    pc.node.clear_all_local_data().unwrap();
    let after = pc.node.data_retention_counts();
    assert_eq!(after.clipboard_items, 0);
    assert_eq!(after.timeline_items, 0);
    assert_eq!(after.chat_threads, 0);
    assert_eq!(after.chat_messages, 0);
    assert_eq!(after.received_file_records, 0);
    assert_eq!(after.timeline_retention_days, 30, "timeline retention setting must be preserved");
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1, "paired devices must never be deleted");
    assert!(
        pc.node.device_toggles(phone_id).unwrap().into_iter().any(|(k, v)| k == "clipboard" && v),
        "per-device toggles must be preserved"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

async fn start_localsend_in(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    port: Option<u16>,
) -> TestDevice {
    init_logging();
    let mut config = NodeConfig::new(dir.path(), info(name, kind), "0.0.1-test");
    config.lan_discovery = false;
    config.away_mode = false;
    match port {
        Some(port) => config.localsend_port = port,
        None => {
            config.localsend_port = 0;
            config.localsend_ephemeral_port = true;
        }
    }
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

async fn wait_localsend_receiving(dev: &TestDevice) -> u16 {
    eventually("LocalSend receiving", || dev.node.localsend_receiving()).await;
    assert!(dev.node.localsend_receiving(), "{}: LocalSend server did not start receiving", dev.name);
    let port = dev.node.localsend_bound_port();
    assert_ne!(port, 0, "{}: LocalSend bound port must be non-zero", dev.name);
    port
}

#[tokio::test]
async fn localsend_is_off_by_default_and_persists_setting() {
    let dir = tempfile::tempdir().unwrap();
    let mut dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;

    assert!(!dev.node.localsend_enabled());
    assert!(!dev.node.localsend_receiving());
    assert!(dev.node.localsend_peers().is_empty());

    dev.node.set_localsend_enabled(true).unwrap();
    wait_for(&mut dev, "localsend enabled event", |e| match e {
        NodeEvent::LocalSendChanged => Some(()),
        _ => None,
    })
    .await;
    assert!(dev.node.localsend_enabled());
    let _ = wait_localsend_receiving(&dev).await;

    let dir = dev.dir;
    dev.node.shutdown().await;

    let dev2 = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;
    assert!(dev2.node.localsend_enabled(), "enabled state must persist across restarts");
    let _ = wait_localsend_receiving(&dev2).await;
    dev2.node.shutdown().await;
}

/// Apps turn LocalSend on from their UI thread, outside the node's runtime.
#[tokio::test(flavor = "multi_thread")]
async fn localsend_turns_on_from_a_thread_outside_the_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let mut dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;
    let node = dev.node.clone();
    std::thread::spawn(move || {
        node.set_localsend_enabled(true).unwrap();
        node.refresh_localsend();
    })
    .join()
    .expect("turning LocalSend on outside the runtime doesn't panic");
    let _ = wait_localsend_receiving(&dev).await;
    dev.node.set_localsend_enabled(false).unwrap();
    wait_for(&mut dev, "localsend changed event", |e| match e {
        NodeEvent::LocalSendChanged => Some(()),
        _ => None,
    })
    .await;
    dev.node.shutdown().await;
}

#[tokio::test]
async fn localsend_coexists_when_port_is_already_bound() {
    let occupied = std::net::TcpListener::bind(("0.0.0.0", 0)).expect("bind occupied port");
    let port = occupied.local_addr().unwrap().port();

    let dir = tempfile::tempdir().unwrap();
    let dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, Some(port)).await;
    dev.node.set_localsend_enabled(true).unwrap();
    // Nothing marks a server that stayed off: give the start time to (wrongly) bind.
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert!(dev.node.localsend_enabled());
    assert!(
        !dev.node.localsend_receiving(),
        "when port is occupied by standalone LocalSend, NectarLink must leave receiving to it without failing"
    );

    dev.node.shutdown().await;
    drop(occupied);
}

/// A paired phone also answers LocalSend (NectarLink does). It isn't listed
/// as a LocalSend device nearby too, until it's unpaired.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_is_left_out_of_localsend_nearby() {
    let mut pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    let mut phone = start_localsend_in(tempfile::tempdir().unwrap(), "Pixel", DeviceKind::Phone, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    phone.node.set_localsend_enabled(true).unwrap();
    let phone_port = wait_localsend_receiving(&phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let found = pc.node.probe_localsend_peer("127.0.0.1", phone_port).await.expect("probe the phone");
    assert_eq!(found.alias, "Pixel");
    assert!(
        !pc.node.localsend_peers().iter().any(|p| p.id == found.id),
        "the paired phone is reached as itself, not listed again as LocalSend"
    );

    pc.node.unpair(phone_id).await.unwrap();
    wait_for(&mut pc, "device removed", |e| matches!(e, NodeEvent::DeviceRemoved(_)).then_some(())).await;
    assert!(
        pc.node.localsend_peers().iter().any(|p| p.id == found.id),
        "once unpaired, it's a LocalSend device like any other"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test]
async fn localsend_discovers_peer_requires_accept_and_transfers_files_over_https() {
    let mut sender =
        start_localsend_in(tempfile::tempdir().unwrap(), "Phone Sender", DeviceKind::Phone, None).await;
    let mut receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;

    sender.node.set_localsend_enabled(true).unwrap();
    receiver.node.set_localsend_enabled(true).unwrap();
    let receiver_port = wait_localsend_receiving(&receiver).await;

    let peer = sender
        .node
        .probe_localsend_peer("127.0.0.1", receiver_port)
        .await
        .expect("probe receiver over HTTPS");
    assert_eq!(peer.alias, "PC Receiver");
    assert_eq!(peer.port, receiver_port);
    assert_eq!(peer.protocol, "https");
    assert_eq!(peer.device_type, "desktop");
    assert!(sender.node.localsend_peers().iter().any(|p| p.id == peer.id));

    let src_dir = sender.dir.path().join("src_files");
    std::fs::create_dir_all(src_dir.join("sub")).unwrap();
    let file_a = src_dir.join("notes.txt");
    let file_b = src_dir.join("sub").join("hello.txt");
    std::fs::write(&file_a, b"LocalSend interop over HTTPS!").unwrap();
    std::fs::write(&file_b, b"Nested folder payload").unwrap();

    let out_id = sender
        .node
        .send_files(
            peer.id,
            vec![
                OutgoingFile { name: "notes.txt".into(), folder: None, source: FileSource::Path(file_a) },
                OutgoingFile {
                    name: "hello.txt".into(),
                    folder: Some("sub".into()),
                    source: FileSource::Path(file_b),
                },
            ],
        )
        .await
        .expect("start LocalSend upload");

    let req: Transfer = wait_for(&mut receiver, "incoming LocalSend transfer request", |e| match e {
        NodeEvent::Transfer(t)
            if t.direction == Direction::Incoming && t.state == TransferState::Requested =>
        {
            Some(t.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(req.files, 2);
    assert!(
        !receiver.dir.path().join("received").join("notes.txt").exists(),
        "unpaired LocalSend transfer must wait for user acceptance before writing files"
    );

    receiver.node.accept_transfer(&req.id);

    wait_for(&mut sender, "sender LocalSend transfer done", |e| match e {
        NodeEvent::Transfer(t) if t.id == out_id && matches!(t.state, TransferState::Done { .. }) => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut receiver, "receiver LocalSend transfer done", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && matches!(t.state, TransferState::Done { .. }) => Some(()),
        _ => None,
    })
    .await;

    let dl_a = receiver.dir.path().join("received").join("notes.txt");
    let dl_b = receiver.dir.path().join("received").join("sub").join("hello.txt");
    assert_eq!(std::fs::read(&dl_a).unwrap(), b"LocalSend interop over HTTPS!");
    assert_eq!(std::fs::read(&dl_b).unwrap(), b"Nested folder payload");

    assert!(
        !sender
            .node
            .timeline_page(&nectarlink_core::timeline::TimelineQuery::default())
            .unwrap()
            .entries
            .is_empty()
    );
    assert!(
        !receiver
            .node
            .timeline_page(&nectarlink_core::timeline::TimelineQuery::default())
            .unwrap()
            .entries
            .is_empty()
    );

    sender.node.shutdown().await;
    receiver.node.shutdown().await;
}

/// One HTTP/1.1 request over plain TCP to a LocalSend server, as a LocalSend
/// sender would send it; returns the status and the body.
async fn localsend_request(port: u16, method: &str, target: &str, body: &[u8]) -> (u16, Vec<u8>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    tcp.write_all(head.as_bytes()).await.unwrap();
    tcp.write_all(body).await.unwrap();
    let mut out = Vec::new();
    let _ = tcp.read_to_end(&mut out).await;
    let text = String::from_utf8_lossy(&out);
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").map_or(out.len(), |i| i + 4);
    (status, out[split..].to_vec())
}

fn localsend_offer(files: &[(&str, &str, &str, u64)]) -> Vec<u8> {
    let files: serde_json::Map<String, serde_json::Value> = files
        .iter()
        .map(|(key, id, name, size)| {
            (
                (*key).to_owned(),
                serde_json::json!({ "id": id, "fileName": name, "size": size, "fileType": "text/plain" }),
            )
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "info": { "alias": "Raw sender", "version": "2.1", "deviceType": "mobile", "fingerprint": "raw-sender-fp", "port": 1, "protocol": "http" },
        "files": files,
    }))
    .unwrap()
}

fn part_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(part_files(&path));
        } else if path.extension().is_some_and(|e| e == "part") {
            found.push(path);
        }
    }
    found
}

/// A sender that offers duplicate file ids is refused; one that sends one of
/// two files and cancels leaves that file, a timeline entry saying it only
/// partly arrived, no staged parts, and no session (#72 audit).
#[tokio::test]
async fn localsend_refuses_duplicate_ids_and_records_a_cancelled_partial_delivery() {
    let mut receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;
    receiver.node.set_localsend_enabled(true).unwrap();
    let port = wait_localsend_receiving(&receiver).await;

    let (status, _) = localsend_request(
        port,
        "POST",
        "/api/localsend/v2/prepare-upload",
        &localsend_offer(&[("a", "same", "a.txt", 5), ("b", "same", "b.txt", 5)]),
    )
    .await;
    assert_eq!(status, 400, "two files with one id could never both arrive");

    let offer = localsend_offer(&[("f1", "f1", "first.txt", 5), ("f2", "f2", "second.txt", 6)]);
    let prepare = tokio::spawn(async move {
        localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
    });
    let req: Transfer = wait_for(&mut receiver, "offer", |e| match e {
        NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(t.clone()),
        _ => None,
    })
    .await;
    receiver.node.accept_transfer(&req.id);
    let (status, body) = with_timeout("prepare-upload", prepare).await.unwrap();
    assert_eq!(status, 200);
    let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let session = answer["sessionId"].as_str().unwrap().to_owned();
    let token = answer["files"]["f1"].as_str().unwrap().to_owned();

    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f1&token={token}"),
        b"hello",
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f1&token={token}"),
        b"again",
    )
    .await;
    assert_eq!(status, 403, "a file that arrived isn't uploaded twice");

    let (status, _) =
        localsend_request(port, "POST", &format!("/api/localsend/v2/cancel?sessionId={session}"), b"").await;
    assert_eq!(status, 200);
    wait_for(&mut receiver, "cancelled", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Cancelled => Some(()),
        _ => None,
    })
    .await;

    let saved = receiver.dir.path().join("received").join("first.txt");
    assert_eq!(std::fs::read(&saved).unwrap(), b"hello", "what arrived is kept");
    let entries =
        receiver.node.timeline_page(&nectarlink_core::timeline::TimelineQuery::default()).unwrap().entries;
    assert!(
        entries.iter().any(|e| e.detail.contains("1 of 2 files") && e.target.contains("first.txt")),
        "{:?}",
        entries.iter().map(|e| &e.detail).collect::<Vec<_>>()
    );
    assert!(part_files(receiver.dir.path()).is_empty(), "no staged parts are left");
    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f2&token=x"),
        b"second",
    )
    .await;
    assert_eq!(status, 404, "the session is gone");

    receiver.node.shutdown().await;
}

async fn start_receiving_localsend() -> (TestDevice, u16) {
    let receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;
    receiver.node.set_localsend_enabled(true).unwrap();
    let port = wait_localsend_receiving(&receiver).await;
    (receiver, port)
}

/// Cancelling a receive that was accepted but hasn't started uploading ends
/// it at once: no upload runs to notice the cancel (SEC-09).
#[tokio::test]
async fn localsend_cancelling_an_accepted_idle_receive_ends_it() {
    let (mut receiver, port) = start_receiving_localsend().await;
    let offer = localsend_offer(&[("f1", "f1", "first.txt", 5)]);
    let prepare = tokio::spawn(async move {
        localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
    });
    let req: Transfer = wait_for(&mut receiver, "offer", |e| match e {
        NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(t.clone()),
        _ => None,
    })
    .await;
    receiver.node.accept_transfer(&req.id);
    let (status, body) = with_timeout("prepare-upload", prepare).await.unwrap();
    assert_eq!(status, 200);
    let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let session = answer["sessionId"].as_str().unwrap().to_owned();
    let token = answer["files"]["f1"].as_str().unwrap().to_owned();
    wait_for(&mut receiver, "running", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Running => Some(()),
        _ => None,
    })
    .await;

    receiver.node.cancel_transfer(&req.id);
    wait_for(&mut receiver, "cancelled", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Cancelled => Some(()),
        _ => None,
    })
    .await;
    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f1&token={token}"),
        b"hello",
    )
    .await;
    assert_eq!(status, 404, "the session is gone");
    assert!(!receiver.dir.path().join("received").join("first.txt").exists());
    receiver.node.shutdown().await;
}

/// One address can't stack up prompts: past two waiting for an answer, it's
/// told to try later (SEC-06).
#[tokio::test]
async fn localsend_limits_waiting_prompts_per_sender() {
    let (mut receiver, port) = start_receiving_localsend().await;
    let mut waiting = Vec::new();
    for n in 0..2 {
        let offer = localsend_offer(&[("f", "f", &format!("{n}.txt"), 5)]);
        waiting.push(tokio::spawn(async move {
            localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
        }));
        wait_for(&mut receiver, "offer", |e| match e {
            NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(()),
            _ => None,
        })
        .await;
    }
    let offer = localsend_offer(&[("f", "f", "third.txt", 5)]);
    let (status, _) = localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await;
    assert_eq!(status, 429);
    receiver.node.shutdown().await;
    for prompt in waiting {
        prompt.abort();
    }
}

#[tokio::test]
async fn localsend_declining_transfer_returns_denied_to_sender() {
    let mut sender =
        start_localsend_in(tempfile::tempdir().unwrap(), "Phone Sender", DeviceKind::Phone, None).await;
    let mut receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;

    sender.node.set_localsend_enabled(true).unwrap();
    receiver.node.set_localsend_enabled(true).unwrap();
    let receiver_port = wait_localsend_receiving(&receiver).await;

    let peer = sender.node.probe_localsend_peer("127.0.0.1", receiver_port).await.unwrap();

    let file_a = sender.dir.path().join("reject_me.txt");
    std::fs::write(&file_a, b"do not accept").unwrap();

    let out_id = sender
        .node
        .send_files(
            peer.id,
            vec![OutgoingFile {
                name: "reject_me.txt".into(),
                folder: None,
                source: FileSource::Path(file_a),
            }],
        )
        .await
        .unwrap();

    let req: Transfer = wait_for(&mut receiver, "incoming LocalSend transfer request", |e| match e {
        NodeEvent::Transfer(t)
            if t.direction == Direction::Incoming && t.state == TransferState::Requested =>
        {
            Some(t.clone())
        }
        _ => None,
    })
    .await;

    receiver.node.cancel_transfer(&req.id);

    wait_for(&mut sender, "sender sees Denied failure", |e| match e {
        NodeEvent::Transfer(t)
            if t.id == out_id && t.state == TransferState::Failed(TransferFailure::Denied) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    assert!(!receiver.dir.path().join("received").join("reject_me.txt").exists());

    sender.node.shutdown().await;
    receiver.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn transfer_blake3_integrity_verified_and_mismatch_keeps_partial() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();

    // 1. A transfer whose bytes are altered on the sender after the offer hash is computed
    //    must fail with TransferFailure::Integrity on both sides and keep the .part file.
    let payload = data(48 * 1024 * 1024, 42);
    let src_path = src.path().join("corrupt_me.bin");
    std::fs::write(&src_path, &payload).unwrap();

    let id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "corrupt_me.bin".into(),
                folder: None,
                source: FileSource::Path(src_path.clone()),
            }],
        )
        .await
        .unwrap();

    // Paused as soon as it runs: the offer and its hash are sent by then, and
    // waiting for the first progress report lets an optimized build finish
    // all 48 MB before it comes.
    wait_transfer(&mut pc, &id, "sending before pause", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;
    pc.node.pause_transfer(&id);
    wait_transfer(&mut pc, &id, "sender paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    wait_transfer(&mut phone, &id, "receiver paused", |t| (t.state == TransferState::Paused).then_some(()))
        .await;

    // Flip the last byte of the source file while paused so the remaining stream bytes
    // no longer match the BLAKE3 digest in the offer.
    let mut corrupted = payload.clone();
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0xFF;
    std::fs::write(&src_path, &corrupted).unwrap();

    pc.node.resume_transfer(&id);

    let phone_state = wait_transfer(&mut phone, &id, "receiver integrity failure", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    let pc_state = wait_transfer(&mut pc, &id, "sender integrity failure", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    assert_eq!(phone_state, TransferState::Failed(TransferFailure::Integrity));
    assert_eq!(pc_state, TransferState::Failed(TransferFailure::Integrity));

    // The partial file is kept in staging (<save_to>/.nectarlink-incoming or fallback) and NOT moved to received/.
    let part_path = incoming_part_dir(phone.dir.path(), pc_id, &id).join("0.part");
    assert!(part_path.exists(), "partial .part file must be kept on integrity failure");
    assert!(!phone.dir.path().join("received").join("corrupt_me.bin").exists());

    // 2. Restore the valid bytes and send again: normal BLAKE3 verification succeeds.
    std::fs::write(&src_path, &payload).unwrap();
    let id2 = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "corrupt_me.bin".into(),
                folder: None,
                source: FileSource::Path(src_path),
            }],
        )
        .await
        .unwrap();
    let received = wait_transfer(&mut phone, &id2, "valid transfer received", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), payload);
    wait_transfer(&mut pc, &id2, "valid transfer sent", saved).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn transfer_manual_pause_and_resume_both_sides() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();

    let big = data(64 * 1024 * 1024, 77);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "movie.bin", &big)]).await.unwrap();

    // 1. Pause from the sender (PC) as soon as it runs: an optimized build can
    //    send all 64 MB before the first progress report.
    wait_transfer(&mut phone, &id, "receiving initial", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;
    pc.node.pause_transfer(&id);

    wait_transfer(&mut pc, &id, "pc paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    wait_transfer(&mut phone, &id, "phone paused", |t| (t.state == TransferState::Paused).then_some(()))
        .await;

    let part_path = incoming_part_dir(phone.dir.path(), pc_id, &id).join("0.part");
    assert!(part_path.exists(), "partial file kept while paused");

    // 2. Resume from the sender (PC), then pause from the receiver (phone), then resume from the receiver.
    pc.node.resume_transfer(&id);
    wait_transfer(&mut phone, &id, "phone running after sender resume", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;

    phone.node.pause_transfer(&id);
    wait_transfer(&mut phone, &id, "phone paused by receiver", |t| {
        (t.state == TransferState::Paused).then_some(())
    })
    .await;
    wait_transfer(&mut pc, &id, "pc paused by receiver", |t| {
        (t.state == TransferState::Paused).then_some(())
    })
    .await;

    phone.node.resume_transfer(&id);
    let received = wait_transfer(&mut phone, &id, "received after receiver resume", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    wait_transfer(&mut pc, &id, "sent after receiver resume", saved).await;

    // 3. Pause a transfer and cancel it while paused from the receiver: partial files are cleaned up
    //    and both sides transition to Cancelled.
    let id2 =
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "cancel_paused.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &id2, "receiving second", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;
    phone.node.pause_transfer(&id2);
    wait_transfer(&mut phone, &id2, "phone paused second", |t| {
        (t.state == TransferState::Paused).then_some(())
    })
    .await;
    wait_transfer(&mut pc, &id2, "pc paused second", |t| (t.state == TransferState::Paused).then_some(()))
        .await;

    phone.node.cancel_transfer(&id2);
    let phone_end = wait_transfer(&mut phone, &id2, "phone cancelled from pause", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    let pc_end = wait_transfer(&mut pc, &id2, "pc cancelled from pause", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    assert_eq!((phone_end, pc_end), (TransferState::Cancelled, TransferState::Cancelled));
    for root in incoming_staging_roots(phone.dir.path()) {
        let part_dir2 = root.join(pc_id.to_string()).join(&id2);
        assert!(!part_dir2.exists(), "cancelled paused transfer removes incoming directory");
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The receiver's resume travels on the control stream and its pause as the
/// transfer stream's reset, so the resume can reach the sender first. The
/// sender then mustn't stay paused once the reset comes in.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_that_overtakes_its_pause_still_resumes() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();

    let big = data(64 * 1024 * 1024, 91);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "overtaken.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &id, "receiving", |t| (t.state == TransferState::Running).then_some(())).await;

    // In arrival order at the PC: the resume, then the pause.
    phone.node.resume_transfer(&id);
    // Apart, so the two reach the PC in that order.
    tokio::time::sleep(Duration::from_millis(50)).await;
    phone.node.pause_transfer(&id);

    let received = wait_transfer(&mut phone, &id, "received despite the late pause", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    wait_transfer(&mut pc, &id, "sent despite the late pause", saved).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A sender that's gone (#1055): the receiver's row still ends on Cancel,
/// whether it stopped paused (and a resume went unanswered) or waiting.
#[tokio::test(flavor = "multi_thread")]
async fn an_incoming_row_ends_on_cancel_once_the_sender_is_gone() {
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let src = tempfile::tempdir().unwrap();
    let big = data(64 * 1024 * 1024, 93);

    // Paused by the sender, which then goes away.
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let paused = pc.node.send_files(phone_id, vec![outgoing(src.path(), "paused.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &paused, "receiving", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    pc.node.pause_transfer(&paused);
    wait_transfer(&mut phone, &paused, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    pc.node.shutdown().await;
    drop(pc);
    phone.node.resume_transfer(&paused);
    // The resume goes out to a sender that is gone and gets no answer.
    tokio::time::sleep(Duration::from_millis(300)).await;
    phone.node.cancel_transfer(&paused);
    wait_transfer(&mut phone, &paused, "cancelled from pause", |t| {
        (t.state == TransferState::Cancelled).then_some(())
    })
    .await;
    let part_dirs: Vec<_> = incoming_staging_roots(phone.dir.path())
        .into_iter()
        .map(|root| root.join(pc_id.to_string()).join(&paused))
        .collect();
    for _ in 0..100 {
        if part_dirs.iter().all(|d| !d.exists()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(part_dirs.iter().all(|d| !d.exists()), "what arrived is removed");

    // The sender goes away mid-transfer: the receiver waits for it.
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    pair_qr(&mut pc, &mut phone).await;
    let waiting =
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "waiting.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &waiting, "receiving", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    pc.node.shutdown().await;
    drop(pc);
    let stopped = wait_transfer(&mut phone, &waiting, "stopped", |t| {
        (t.state != TransferState::Running).then(|| t.state.clone())
    })
    .await;
    assert_eq!(stopped, TransferState::Waiting);
    phone.node.cancel_transfer(&waiting);
    wait_transfer(&mut phone, &waiting, "cancelled while waiting", |t| {
        (t.state == TransferState::Cancelled).then_some(())
    })
    .await;

    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn battery_signal_strength_and_peer_diagnostics_flow() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (_pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // 1. Signal strength fields in Battery flow intact and clamp/sanitize on the wire.
    let signal_battery = Battery {
        level: 64,
        charging: false,
        plugged: None,
        full_in: None,
        cell_bars: Some(4),
        cell_type: Some("5G".into()),
        wifi_bars: Some(3),
        unplug_at: None,
        plug_in_at: None,
    };
    phone.node.update_battery(signal_battery.clone()).await;
    let received = wait_for(&mut pc, "battery with signal", |e| match e {
        NodeEvent::Battery { device, battery } if *device == phone_id => Some(battery.clone()),
        _ => None,
    })
    .await;
    assert_eq!(received, signal_battery);

    // 2. PeerDiagnostics starts empty when mDNS is disabled in test harness, and records
    //    LAN sightings and dial failures accurately.
    let initial = pc.node.peer_diagnostics(&phone_id);
    assert_eq!(initial.mdns_seen_ago_secs, None);
    assert!(initial.mdns_addrs.is_empty());
    assert_eq!(initial.dial_failures, 0);

    let lan_addr: SocketAddr = "192.168.1.55:4242".parse().unwrap();
    pc.node.record_lan_sighting(phone_id, vec![lan_addr]);
    pc.node.record_dial_failure(phone_id);
    pc.node.record_dial_failure(phone_id);

    let diag = pc.node.peer_diagnostics(&phone_id);
    assert!(diag.mdns_seen_ago_secs.is_some_and(|s| s < 5));
    assert_eq!(diag.mdns_addrs, vec![lan_addr]);
    assert_eq!(diag.dial_failures, 2);
    assert!(!diag.declined_by_peer);

    // 3. Unpairing clears LAN sighting and dial failure diagnostics for the peer.
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    let cleared = pc.node.peer_diagnostics(&phone_id);
    assert_eq!(cleared.mdns_seen_ago_secs, None);
    assert!(cleared.mdns_addrs.is_empty());
    assert_eq!(cleared.dial_failures, 0);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

async fn start_usb_device(
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
) -> TestDevice {
    start_usb_device_in(tempfile::tempdir().unwrap(), name, kind, usb_port, offers).await
}

async fn start_usb_device_in(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
) -> TestDevice {
    start_usb_node(dir, name, kind, usb_port, offers, false).await
}

/// [`start_usb_device_in`], with each connection kept on the path it opened on
/// (the `test-support` hook): a test of the USB or Bluetooth link stays on it,
/// not on the direct path two nodes on one machine also have.
async fn start_pinned_usb_device_in(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    offers: &[&str],
) -> TestDevice {
    start_usb_node(dir, name, kind, None, offers, true).await
}

async fn start_usb_node(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    usb_port: Option<u16>,
    offers: &[&str],
    pin_first_path: bool,
) -> TestDevice {
    init_logging();
    let mut config = NodeConfig::new(dir.path(), info(name, kind), "0.0.1-test");
    config.pin_first_path = pin_first_path;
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
fn usb_nonce() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!("{:032x}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Opens `pc`'s USB tunnel into `phone` the way it goes through adb: the phone is given
/// a fresh nonce for that PC first (adb's probe), and the PC's hello carries it.
async fn usb_tunnel_from_adb(pc: &TestDevice, phone: &TestDevice) -> nectarlink_core::DeviceId {
    let nonce = usb_nonce();
    let answer = phone.node.allow_usb_pairing(&pc.node.device_id().to_string(), &nonce);
    assert_eq!(answer, Some(phone.node.device_id().to_string()), "the probe names the phone");
    let usb_port = phone.node.usb_port().expect("phone bound its USB listener");
    let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
    pc.node.connect_usb_tunnel(tunnel_addr, Some(&nonce)).await.expect("connect USB tunnel")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_usb_tunnel_adb_did_not_open_pairs_only_in_pairing_mode() {
    // Something on the phone reaches the tunnel's port while adb is on, with a hello that
    // carries no nonce, one the phone wasn't given, or one it was given for another PC
    // (learned by taking the tunnel's port before the app, say): it may not pair without
    // pairing mode.
    #[derive(Debug, Clone, Copy)]
    enum Hello {
        NoNonce,
        NotGiven,
        GivenForAnotherPc,
    }
    for case in [Hello::NoNonce, Hello::NotGiven, Hello::GivenForAnotherPc] {
        let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
        let mut pc = start_usb_device("Not adb", DeviceKind::Desktop, None, &[]).await;
        let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
        let usb_port = phone.node.usb_port().expect("phone bound ephemeral USB TCP listener");
        let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
        let nonce = match case {
            Hello::NoNonce => None,
            Hello::NotGiven => Some(usb_nonce()),
            Hello::GivenForAnotherPc => {
                let nonce = usb_nonce();
                let real_pc = nectarlink_core::DeviceId([0x5a; 32]).to_string();
                assert!(phone.node.allow_usb_pairing(&real_pc, &nonce).is_some());
                Some(nonce)
            }
        };
        let nonce = nonce.as_deref();
        pc.node.connect_usb_tunnel(tunnel_addr, nonce).await.expect("the tunnel itself still opens");
        // Without a nonce adb didn't vouch for the listener, so the PC doesn't start pairing
        // on its own: start it by hand, once the tunnel is up.
        let by_hand = nonce.is_none();
        let start_by_hand = |pc: &TestDevice| {
            let node = pc.node.clone();
            tokio::spawn(async move {
                let _ = node.pairing_start_nearby(phone_id).await;
            });
        };
        if by_hand {
            wait_for(&mut pc, "the phone over the tunnel", |e| match e {
                NodeEvent::Discovered(d) if d.id == phone_id => Some(()),
                _ => None,
            })
            .await;
            start_by_hand(&pc);
        }

        let refused = wait_for(&mut pc, "pairing refused", |e| match e {
            NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
            NodeEvent::Pairing(PairingEvent::SasCode { .. }) => {
                panic!("a code without pairing mode ({case:?})")
            }
            _ => None,
        })
        .await;
        assert_eq!(refused, PairingFailure::NotPairing, "{case:?}");
        while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), phone.events.recv()).await {
            assert!(
                !matches!(ev, NodeEvent::Pairing(PairingEvent::SasCode { .. })),
                "the phone showed a code"
            );
        }

        // In pairing mode the same tunnel pairs, with both users confirming the code.
        phone.node.pairing_start_qr().await.expect("phone pairing mode");
        if by_hand {
            start_by_hand(&pc);
        } else {
            pc.node.refresh().await;
        }
        for dev in [&mut pc, &mut phone] {
            wait_for(dev, "a code in pairing mode", |e| match e {
                NodeEvent::Pairing(PairingEvent::SasCode { .. }) => Some(()),
                _ => None,
            })
            .await;
        }
        pc.node.pairing_confirm(true).unwrap();
        phone.node.pairing_confirm(true).unwrap();
        wait_for(&mut phone, "phone paired in pairing mode", |e| match e {
            NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == pc_id => Some(()),
            _ => None,
        })
        .await;
        wait_for(&mut pc, "pc paired", |e| match e {
            NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == phone_id => Some(()),
            _ => None,
        })
        .await;

        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_tunnel_pairing_needs_adb_to_be_possible() {
    // Something on the phone that isn't adb (adb is off) reaches the tunnel's
    // port and asks to pair: the phone isn't in pairing mode, so it refuses
    // without showing a code.
    let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
    phone.platform.adb_off.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    let phone_id = phone.node.device_id();
    usb_tunnel_from_adb(&pc, &phone).await;

    wait_for(&mut pc, "pc pairing refused", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(_)) => Some(()),
        NodeEvent::Pairing(PairingEvent::SasCode { peer, .. }) if *peer == phone_id => {
            panic!("the PC got a code from a phone that should have refused")
        }
        _ => None,
    })
    .await;
    while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(500), phone.events.recv()).await {
        assert!(!matches!(ev, NodeEvent::Pairing(PairingEvent::SasCode { .. })), "the phone showed a code");
    }
    assert!(phone.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_usb_listener_adb_did_not_vouch_for_pairs_with_the_pc_only_in_pairing_mode() {
    // Something on the phone took the tunnel's port, and adb said it isn't the phone's
    // app, so the PC's hello carries no nonce. The tunnel still runs, but the PC doesn't
    // start pairing over it, and when that listener asks the PC to pair over it, the PC
    // refuses without pairing mode.
    let mut squatter = start_usb_device("Not the app", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    let pc_id = pc.node.device_id();
    let usb_port = squatter.node.usb_port().expect("the listener is up");
    let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
    pc.node.connect_usb_tunnel(tunnel_addr, None).await.expect("the tunnel itself still opens");
    wait_for(&mut squatter, "the PC over the tunnel", |e| match e {
        NodeEvent::Discovered(d) if d.id == pc_id => Some(()),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("the PC started pairing"),
        _ => None,
    })
    .await;
    // The PC's own endpoint has to have used the tunnel for anything to reach it back
    // through it: the user starts pairing with the listener by hand, which isn't pairing.
    let squatter_id = squatter.node.device_id();
    let node = pc.node.clone();
    tokio::spawn(async move {
        let _ = node.pairing_start_nearby(squatter_id).await;
    });
    let refused = wait_for(&mut pc, "the PC's pairing refused", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        _ => None,
    })
    .await;
    assert_eq!(refused, PairingFailure::NotPairing);

    let initiator = squatter.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
    wait_for(&mut squatter, "the PC refused", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::NotPairing)) => Some(()),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("the PC took it without pairing mode"),
        NodeEvent::Pairing(PairingEvent::Failed(other)) => panic!("failed as {other:?}"),
        _ => None,
    })
    .await;
    let result = with_timeout("pairing towards the PC", task).await.unwrap();
    assert!(result.is_err(), "the PC isn't in pairing mode");
    while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), pc.events.recv()).await {
        assert!(!matches!(ev, NodeEvent::Pairing(PairingEvent::SasCode { .. })), "the PC showed a code");
    }
    assert!(pc.node.paired_devices().unwrap().is_empty());

    pc.node.shutdown().await;
    squatter.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_profiles_on_one_phone_each_get_their_own_usb_port() {
    // Android profiles (personal, work, a cloned app) share one loopback: both apps ask
    // for the same port, and the second takes the next one rather than a random port the
    // PC never tries. Each port then reaches its own profile.
    // Other tests take ports all the time, so a range that looked free can be gone
    // by the time the devices start: then try another one.
    let (base, personal, work) = 'range: loop {
        let base = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let Some(last) = base.checked_add(nectarlink_core::USB_PORT_COUNT) else { continue };
        if !(base..=last).all(|p| std::net::TcpListener::bind(("127.0.0.1", p)).is_ok()) {
            continue;
        }
        let personal = start_usb_device("Pixel", DeviceKind::Phone, Some(base), &[]).await;
        let work = start_usb_device("Pixel (Work)", DeviceKind::Phone, Some(base), &[]).await;
        if personal.node.usb_port().is_some() && work.node.usb_port().is_some() {
            break 'range (base, personal, work);
        }
        personal.node.shutdown().await;
        work.node.shutdown().await;
    };
    let pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;

    // Other tests run alongside and take ports too, so which ones are free can vary; what
    // matters is that both stay in the range the PC tries, and apart.
    let range = base..base + nectarlink_core::USB_PORT_COUNT;
    let personal_port = personal.node.usb_port().expect("personal profile listens");
    let work_port = work.node.usb_port().expect("work profile listens");
    assert!(
        range.contains(&personal_port) && range.contains(&work_port),
        "{personal_port}, {work_port} in {range:?}"
    );
    assert_ne!(personal_port, work_port);

    let at = |port: u16| -> SocketAddr { ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into() };
    let reached =
        pc.node.connect_usb_tunnel(at(personal_port), None).await.expect("tunnel to the personal profile");
    assert_eq!(reached, personal.node.device_id());
    let reached = pc.node.connect_usb_tunnel(at(work_port), None).await.expect("tunnel to the work profile");
    assert_eq!(reached, work.node.device_id());

    pc.node.shutdown().await;
    work.node.shutdown().await;
    personal.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_auto_pair_requires_consent_on_both_sides_and_connects_over_usb() {
    use nectarlink_core::ConnectionPath;

    let mut phone = start_usb_device("Pixel USB", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop USB", DeviceKind::Desktop, None, &[]).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    usb_tunnel_from_adb(&pc, &phone).await;

    // 1. Both PC and Phone emit NodeEvent::Discovered for each other.
    let mut pc_saw_discovered = false;
    let mut pc_code: Option<String> = None;
    while !pc_saw_discovered || pc_code.is_none() {
        let ev = wait_for(&mut pc, "pc discovered + sas code", |e| Some(e.clone())).await;
        match ev {
            NodeEvent::Discovered(d) if d.id == phone_id => pc_saw_discovered = true,
            NodeEvent::Pairing(PairingEvent::SasCode { peer, code }) if peer == phone_id => {
                pc_code = Some(code);
            }
            _ => {}
        }
    }

    let mut phone_saw_discovered = false;
    let mut phone_code: Option<String> = None;
    while !phone_saw_discovered || phone_code.is_none() {
        let ev = wait_for(&mut phone, "phone discovered + sas code", |e| Some(e.clone())).await;
        match ev {
            NodeEvent::Discovered(d) if d.id == pc_id => phone_saw_discovered = true,
            NodeEvent::Pairing(PairingEvent::SasCode { peer, code }) if peer == pc_id => {
                phone_code = Some(code);
            }
            _ => {}
        }
    }

    // 2. Both emitted matching 6-digit SAS codes without calling pairing_start_qr or pairing_start_nearby.
    let code_a = pc_code.unwrap();
    let code_b = phone_code.unwrap();
    assert_eq!(code_a.len(), 6);
    assert_eq!(code_a, code_b);

    // 3. Before user confirmation on both sides, neither device is paired.
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());

    // 4. Declining on one side aborts pairing and keeps paired_devices() empty on both sides.
    phone.node.pairing_confirm(false).unwrap();
    let phone_fail = wait_for(&mut phone, "phone pairing declined", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        _ => None,
    })
    .await;
    let pc_fail = wait_for(&mut pc, "pc pairing rejected", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        _ => None,
    })
    .await;
    assert_eq!(phone_fail, PairingFailure::Declined);
    assert_eq!(pc_fail, PairingFailure::Rejected);
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());

    // 5. Right after a decline, pairing over the cable needs the phone's pairing mode, so it
    //    can't bring up prompt after prompt: re-triggering (via refresh) is refused.
    pc.node.refresh().await;
    let refused = wait_for(&mut pc, "pc pairing refused after the decline", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(r)) => Some(r.clone()),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("a second prompt right after a decline"),
        _ => None,
    })
    .await;
    assert_eq!(refused, PairingFailure::NotPairing);

    // 6. In pairing mode, re-triggering over USB starts a fresh SAS prompt; confirming on both
    //    sides pairs and connects with ConnectionPath::Usb.
    phone.node.pairing_start_qr().await.expect("phone pairing mode");
    pc.node.refresh().await;
    let code_pc_2 = wait_for(&mut pc, "pc second sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code }) if *peer == phone_id => Some(code.clone()),
        _ => None,
    })
    .await;
    let code_phone_2 = wait_for(&mut phone, "phone second sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code }) if *peer == pc_id => Some(code.clone()),
        _ => None,
    })
    .await;
    assert_eq!(code_pc_2, code_phone_2);

    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();

    wait_for(&mut pc, "pc paired over usb", |e| match e {
        NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == phone_id => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone paired over usb", |e| match e {
        NodeEvent::Pairing(PairingEvent::Paired(d)) if d.id == pc_id => Some(()),
        _ => None,
    })
    .await;

    // Neither side keeps offering the other as a nearby device once paired (#514).
    wait_for(&mut pc, "pc nearby entry gone", |e| match e {
        NodeEvent::DiscoveryExpired(id) if *id == phone_id => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone nearby entry gone", |e| match e {
        NodeEvent::DiscoveryExpired(id) if *id == pc_id => Some(()),
        _ => None,
    })
    .await;

    wait_for(&mut pc, "pc online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // 7. Plugged in, the link stays up: the phone lets the PC dial through the cable instead
    //    of racing it, so neither side sees its connection replaced and dropped.
    let settle = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut drops = 0;
    while tokio::time::Instant::now() < settle {
        tokio::select! {
            ev = pc.events.recv() => if let Ok(NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }) = ev
                && device == phone_id { drops += 1 },
            ev = phone.events.recv() => if let Ok(NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }) = ev
                && device == pc_id { drops += 1 },
            () = tokio::time::sleep_until(settle) => {}
        }
    }
    assert_eq!(drops, 0, "the USB link must not drop while plugged in");
    let pc_paired = pc.node.paired_devices().unwrap();
    assert!(
        matches!(pc_paired[0].link, LinkState::Online { path: ConnectionPath::Usb, .. }),
        "still connected over USB after settling"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_transport_carries_features_when_wifi_unavailable() {
    use nectarlink_core::{ConnectionPath, MirrorSend, PacketKind};

    let mut phone = start_usb_device(
        "Pixel USB",
        DeviceKind::Phone,
        Some(0),
        &["clip.write", nectarlink_core::MIRROR_CAPTURE],
    )
    .await;
    let mut pc = start_usb_device(
        "Desktop USB",
        DeviceKind::Desktop,
        None,
        &["clip.write", nectarlink_core::MIRROR_VIEW],
    )
    .await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    usb_tunnel_from_adb(&pc, &phone).await;

    let code_pc = wait_for(&mut pc, "pc sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code }) if *peer == phone_id => Some(code.clone()),
        _ => None,
    })
    .await;
    let code_phone = wait_for(&mut phone, "phone sas code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code }) if *peer == pc_id => Some(code.clone()),
        _ => None,
    })
    .await;
    assert_eq!(code_pc, code_phone);

    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();

    wait_for(&mut pc, "pc online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // 4. paired_devices() reports LinkState::Online { path: ConnectionPath::Usb, .. }.
    let pc_paired = pc.node.paired_devices().unwrap();
    assert_eq!(pc_paired.len(), 1);
    assert!(matches!(pc_paired[0].link, LinkState::Online { path: ConnectionPath::Usb, .. }));

    // 1. Clipboard sync over USB tunnel.
    with_timeout("send clipboard over USB", pc.node.send_clipboard(phone_id, "Clipboard over USB!".into()))
        .await
        .unwrap();
    wait_for(&mut phone, "phone clipboard history changed", |e| match e {
        NodeEvent::ClipboardHistoryChanged => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["Clipboard over USB!"]);

    // 2. File transfer over USB tunnel.
    let src = tempfile::tempdir().unwrap();
    let payload = b"USB cable file payload 1234567890".repeat(512);
    let transfer_id = with_timeout(
        "send file over USB",
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "usb_file.bin", &payload)]),
    )
    .await
    .unwrap();
    let received_paths = wait_transfer(&mut phone, &transfer_id, "phone received usb_file.bin", saved).await;
    assert_eq!(std::fs::read(&received_paths[0]).unwrap(), payload);
    wait_transfer(&mut pc, &transfer_id, "pc sent usb_file.bin", saved).await;

    // 3. Screen mirroring over USB tunnel.
    let options = nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 60,
        bitrate: 6_000_000,
        audio: false,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    with_timeout("start mirror over USB", pc.node.mirror_start(phone_id, options)).await.unwrap();
    let stream = Arc::new(with_timeout("open mirror over USB", phone.node.mirror_open(pc_id)).await.unwrap());
    let mirror_cfg = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1080,
        height: 2400,
        session: 0,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, mirror_cfg.to_cbor()),
            sender.send(PacketKind::Keyframe, 42, vec![7u8; 16_384]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");

    wait_for(&mut pc, "pc mirroring active over USB", |e| {
        matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())
    })
    .await;

    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 2).await;
    assert_eq!(*screen.got.lock().unwrap(), ["config 1080x2400", "key 42 16384"]);

    pc.node.mirror_stop(phone_id, 0).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_can_only_list_and_view_windows_from_a_pc_that_shares_its_screen() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_SCREEN, MIRROR_WINDOWS, MirrorStart, PC_MIRROR_TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_WINDOWS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let phone_id = phone.node.device_id();
    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        window: Some("123:456:789".into()),
        notification_key: None,
        app_user: None,
        no_prompt: false,
        camera: false,
    };

    let denied = with_timeout("list without consent", phone.node.mirror_windows(pc_id)).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    let denied = with_timeout("view without consent", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    assert_eq!(
        phone.node.capabilities(pc_id).unwrap().state("mirror.windows"),
        Some(FeatureState::Available)
    );
    let windows = with_timeout("list windows", phone.node.mirror_windows(pc_id)).await.unwrap();
    assert_eq!(windows, pc.platform.mirror_windows(true));
    with_timeout("view a window", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    let mut old_pc = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut old_pc, &mut phone).await;
    let old_id = old_pc.node.device_id();
    old_pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    assert_ne!(
        phone.node.capabilities(old_id).unwrap().state("mirror.windows"),
        Some(FeatureState::Available)
    );
    assert!(with_timeout("no window support", phone.node.mirror_windows(old_id)).await.unwrap().is_empty());
    assert!(
        with_timeout("no fallback to the full screen", phone.node.mirror_start(old_id, options))
            .await
            .is_err()
    );
    assert!(old_pc.platform.mirror_asks.lock().unwrap().is_empty());
}

/// A phone views a PC's webcam instead of its screen: only from a PC that
/// offers `mirror.camera` and shares its screen with that phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_views_the_pcs_webcam_only_from_a_pc_that_offers_it() {
    use nectarlink_core::{
        MIRROR_CAMERA, MIRROR_CAPTURE, MIRROR_SCREEN, MirrorStart, PC_CAMERA_TOGGLE, PC_MIRROR_TOGGLE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAMERA]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let phone_id = phone.node.device_id();
    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        window: None,
        notification_key: None,
        app_user: None,
        no_prompt: false,
        camera: true,
    };

    let denied =
        with_timeout("camera without consent", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    // Sharing the screen doesn't share the webcam: it has its own permission.
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    let denied =
        with_timeout("camera with the screen allowed", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    pc.node.set_device_toggle(phone_id, PC_CAMERA_TOGGLE, true).unwrap();
    assert!(phone.node.peer_offers(pc_id, MIRROR_CAMERA));
    // The phone's app shows the webcam card from the capability matrix.
    assert_eq!(phone.node.capabilities(pc_id).unwrap().state("mirror.camera"), Some(FeatureState::Available));
    with_timeout("view the webcam", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    // The screen's permission turned off leaves the webcam view running.
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, false).unwrap();
    // Nothing to wait on for a stop that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    // Each one-time allow ends with its own view: stopping the webcam keeps the screen's.
    pc.node.set_device_toggle(phone_id, PC_CAMERA_TOGGLE, false).unwrap();
    pc.node.set_pc_mirror_session_allowed(phone_id, true);
    pc.node.set_pc_camera_session_allowed(phone_id, true);
    with_timeout("view the webcam once", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    with_timeout("stop the webcam", phone.node.mirror_stop(pc_id, MIRROR_SCREEN)).await;
    eventually("the PC stops", || pc.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"))
        .await;
    let again = with_timeout("the webcam again", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(again, Err(Error::Denied)), "{again:?}");
    let screen = MirrorStart { camera: false, ..options.clone() };
    with_timeout("the screen, still allowed once", phone.node.mirror_start(pc_id, screen.clone()))
        .await
        .unwrap();

    // The PC's Allow starts the webcam itself (the phone doesn't ask again):
    // the phone's stop still ends the webcam's one-time allow, not the screen's.
    pc.node.set_pc_camera_session_allowed(phone_id, true);
    pc.node.set_pc_camera_view(phone_id, true);
    with_timeout("stop the webcam the PC allowed", phone.node.mirror_stop(pc_id, MIRROR_SCREEN)).await;
    eventually("the PC stops again", || {
        pc.platform.mirror_asks.lock().unwrap().iter().filter(|a| *a == "stop 0").count() >= 2
    })
    .await;
    let again = with_timeout("the webcam once more", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(again, Err(Error::Denied)), "{again:?}");
    with_timeout("the screen, allowed once still", phone.node.mirror_start(pc_id, screen)).await.unwrap();

    // A PC without a webcam to share says so before asking: no prompt, no screen instead.
    let mut old_pc = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut old_pc, &mut phone).await;
    assert_ne!(
        phone.node.capabilities(old_pc.node.device_id()).unwrap().state("mirror.camera"),
        Some(FeatureState::Available)
    );
    let refused = with_timeout("no camera", phone.node.mirror_start(old_pc.node.device_id(), options)).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert!(old_pc.platform.mirror_asks.lock().unwrap().is_empty());
}

/// A phone viewing a PC lists its screens and picks one (#442): only from a
/// PC that offers `mirror.displays` and shares its screen with that phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_picks_which_of_the_pcs_screens_it_views() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_DISPLAYS, MIRROR_SCREEN, MirrorStart, PC_MIRROR_TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_DISPLAYS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let phone_id = phone.node.device_id();

    // Not while the PC doesn't share its screen with this phone.
    let refused =
        with_timeout("displays before sharing", phone.node.mirror_displays_with_previews(pc_id, true)).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert!(pc.platform.display_asks.lock().unwrap().is_empty());

    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    let displays = with_timeout("displays", phone.node.mirror_displays(pc_id)).await.unwrap();
    assert_eq!(*pc.platform.display_asks.lock().unwrap(), [phone_id]);
    assert_eq!(
        displays.iter().map(|d| (d.id, d.width, d.primary)).collect::<Vec<_>>(),
        [(0, 1920, true), (1, 2560, false)]
    );
    assert!(displays.iter().all(|display| display.preview.is_empty()));
    let previews = with_timeout("display previews", phone.node.mirror_displays_with_previews(pc_id, true))
        .await
        .unwrap();
    assert!(previews.iter().all(|display| display.preview == [17]));

    let second = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: Some(1),
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    with_timeout("view the second screen", phone.node.mirror_start(pc_id, second)).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280 on screen 1"]);

    // A PC that doesn't list its screens: none, and nothing asked.
    let mut other = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut other, &mut phone).await;
    let none = with_timeout("no displays", phone.node.mirror_displays(other.node.device_id())).await.unwrap();
    assert!(none.is_empty());
}

/// Sound on phone: a phone viewing a PC's screen asks for its sound too, and
/// gets it from a PC that sends it (`mirror.capture.sound`). An older PC is
/// asked for the screen alone, as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_viewing_a_pc_asks_for_its_sound_only_where_it_is_sent() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_CAPTURE_SOUND, MIRROR_SCREEN, MirrorStart, PC_MIRROR_TOGGLE,
    };

    let view = |audio: bool| MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAPTURE_SOUND]).await;
    pair_qr(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone.node.device_id(), PC_MIRROR_TOGGLE, true).unwrap();
    let pc_id = pc.node.device_id();

    with_timeout("view with sound", phone.node.mirror_start(pc_id, view(true))).await.unwrap();
    with_timeout("view without", phone.node.mirror_start(pc_id, view(false))).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280 with sound", "start 1280"]);

    // A PC from before Sound on phone: the screen alone, never refused for it.
    let mut older = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut older, &mut phone).await;
    older.node.set_device_toggle(phone.node.device_id(), PC_MIRROR_TOGGLE, true).unwrap();
    with_timeout("older PC", phone.node.mirror_start(older.node.device_id(), view(true))).await.unwrap();
    assert_eq!(*older.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    pc.node.shutdown().await;
    older.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ordered_pc_mirror_control_waits_for_stop_before_restarting() {
    pc_mirror_stop_with_concurrent_requests(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn default_pc_mirror_control_still_acknowledges_a_stop_without_waiting() {
    pc_mirror_stop_with_concurrent_requests(false).await;
}

async fn pc_mirror_stop_with_concurrent_requests(ordered: bool) {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_DISPLAYS, MIRROR_SCREEN, MIRROR_VIEW, MirrorStart, PC_MIRROR_TOGGLE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_DISPLAYS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIRROR_VIEW]).await;
    pc.platform.ordered_pc_mirror_control.store(ordered, std::sync::atomic::Ordering::Relaxed);
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();

    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };
    with_timeout("first screen start", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, resume) = std::sync::mpsc::channel();
    *pc.platform.mirror_stop_pause.lock().unwrap() = Some((entered, resume));
    let stop = tokio::spawn({
        let node = phone.node.clone();
        async move { node.mirror_stop(pc_id, MIRROR_SCREEN).await }
    });
    with_timeout("stop enters the platform callback", waiting).await.unwrap();

    let mut restart = std::pin::pin!(phone.node.mirror_start(pc_id, options));
    if ordered {
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut restart).await.is_err(),
            "restart must not overtake stop"
        );
        assert!(!stop.is_finished(), "OK must wait for the platform to stop");
        assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);
        release.send(()).unwrap();
        with_timeout("restart after stop", &mut restart).await.unwrap();
        with_timeout("stop reply", stop).await.unwrap();
        assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280", "stop 0", "start 1280"]);
    } else {
        // The old path answers while the callback is still waiting. Offering
        // mirror.displays (as Windows does) must not select the new path.
        tokio::time::timeout(Duration::from_secs(5), stop)
            .await
            .expect("the default path answers before the stop callback finishes")
            .unwrap();
        with_timeout("background restart", &mut restart).await.unwrap();
        assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280", "start 1280"]);
        release.send(()).unwrap();
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reverse_mirror_requires_pc_consent_and_remote_input_toggle() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_INPUT, MIRROR_SCREEN, MirrorConfig, MirrorInput, MirrorSend, MirrorStart,
        PC_MIRROR_TOGGLE, PacketKind, TouchAction,
    };
    use std::sync::atomic::Ordering;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_INPUT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    // (a) A paired phone calling `mirror_start` against a PC is denied by default
    // (`pc_mirror` is false by default), and emits `NodeEvent::PcMirrorRequested` on the PC.
    let denied_default = phone.node.mirror_start(pc_id, options.clone()).await;
    assert!(
        matches!(denied_default, Err(Error::Denied)),
        "expected Denied by default, got {denied_default:?}"
    );
    let prompt_opts = wait_for(&mut pc, "pc mirror consent prompt event", |e| match e {
        NodeEvent::PcMirrorRequested { device, options } if *device == phone_id => Some(options.clone()),
        _ => None,
    })
    .await;
    assert_eq!(prompt_opts.max_size, 1280);
    assert!(pc.platform.mirror_asks.lock().unwrap().is_empty());

    // Opening a PC mirror stream from the PC while `pc_mirror` is off is also denied.
    assert!(matches!(pc.node.mirror_open(phone_id).await, Err(Error::Denied)));

    // (b) Even after enabling `pc_mirror` on the PC, if the platform consent hook
    // (`Platform::mirror_requested`) rejects, `mirror_start` is denied.
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    pc.platform.mirror_reject.store(true, Ordering::SeqCst);
    let declined = phone.node.mirror_start(pc_id, options.clone()).await;
    assert!(
        matches!(declined, Err(Error::Denied)),
        "expected Denied when consent hook rejects, got {declined:?}"
    );
    assert!(pc.platform.mirror_asks.lock().unwrap().is_empty());

    // Once both `pc_mirror` is enabled on the PC AND the platform consent hook approves,
    // `mirror_start` succeeds and the PC streams frames to the phone.
    pc.platform.mirror_reject.store(false, Ordering::SeqCst);
    with_timeout("mirror_start after toggle + consent", phone.node.mirror_start(pc_id, options.clone()))
        .await
        .unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    let stream = Arc::new(with_timeout("pc mirror_open", pc.node.mirror_open(phone_id)).await.unwrap());
    let cfg = MirrorConfig {
        codec: "h264".into(),
        width: 1280,
        height: 720,
        session: MIRROR_SCREEN,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, cfg.to_cbor()),
            sender.send(PacketKind::Keyframe, 100, vec![9u8; 4096]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut phone, "phone mirroring on", |e| {
        matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())
    })
    .await;

    // (c) `remote_input` is the PC's to decide: the phone has no such switch of its
    // own, so with it off on the PC the input is refused there and the PC asks.
    let touch = MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 0 };
    phone.node.mirror_input(pc_id, MIRROR_SCREEN, touch.clone()).await.unwrap();
    wait_for(&mut pc, "pc remote input prompt event", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        *pc.platform.mirror_asks.lock().unwrap(),
        ["start 1280"],
        "PC must refuse to inject mirror_input while remote_input is off on PC"
    );

    // Once the PC also enables `remote_input`, `mirror_input` succeeds.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    with_timeout("mirror_input with remote_input on", phone.node.mirror_input(pc_id, MIRROR_SCREEN, touch))
        .await
        .unwrap();
    eventually("both mirror asks", || pc.platform.mirror_asks.lock().unwrap().len() >= 2).await;
    assert_eq!(pc.platform.mirror_asks.lock().unwrap().len(), 2);

    phone.node.mirror_stop(pc_id, MIRROR_SCREEN).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_stylus_reaches_a_pc_that_takes_its_pen() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_PEN, PC_MIRROR_TOGGLE, PenContact, PenSample, PenTool};
    use std::sync::atomic::Ordering;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_PEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();

    let pen_at = |x: f32, contact: PenContact| PenSample {
        x,
        y: 0.25,
        contact,
        tool: PenTool::Pen,
        pressure: if contact == PenContact::Touch { 0.5 } else { 0.0 },
        tilt_x: 20.0,
        tilt_y: -10.0,
        buttons: 0,
        time_us: (x * 1_000_000.0) as u64,
    };

    // A PC that takes no pen is never sent one.
    assert!(matches!(
        pc.node.mirror_pen(phone_id, &[pen_at(0.1, PenContact::Hover)]),
        Err(Error::Unsupported)
    ));

    // A phone with a stylus says so with a pen away: that asks nothing.
    phone.node.mirror_pen(pc_id, &[pen_at(0.05, PenContact::Away)]).unwrap();
    // Nothing to wait on for a prompt that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(event) = pc.events.try_recv() {
        assert!(
            !matches!(event, NodeEvent::RemoteInputRequested { .. }),
            "a pen that only went away asks for nothing"
        );
    }

    // `remote_input` is the PC's to decide: while it's off there, the pen is
    // refused and the PC asks.
    phone.node.mirror_pen(pc_id, &[pen_at(0.1, PenContact::Hover)]).unwrap();
    wait_for(&mut pc, "pc remote input prompt event", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.platform.pen.lock().unwrap().is_empty());

    // Once it's on, every sample arrives once and in order, and none it
    // refused before, though the first report it takes repeats them.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    let stroke = [
        pen_at(0.2, PenContact::Hover),
        pen_at(0.3, PenContact::Touch),
        pen_at(0.4, PenContact::Touch),
        pen_at(0.5, PenContact::Hover),
        pen_at(0.5, PenContact::Away),
    ];
    for sample in stroke {
        phone.node.mirror_pen(pc_id, &[sample]).unwrap();
    }
    let expected: Vec<PenSample> = stroke.to_vec();
    eventually("every pen sample", || pc.platform.pen.lock().unwrap().len() >= expected.len()).await;
    assert_eq!(*pc.platform.pen.lock().unwrap(), expected);

    // The phone repeats the pen going away, for a PC that might have missed it.
    eventually("the pen's repeat", || pc.platform.pen_repeats.load(Ordering::SeqCst) > 0).await;
    assert_eq!(pc.platform.pen.lock().unwrap().len(), expected.len(), "a repeat brings nothing new");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_takes_no_pen_from_a_phone_it_doesnt_share_its_screen_with() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_PEN, PenContact, PenSample, PenTool};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_PEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // Input is allowed, but the PC shares no screen with this phone.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();

    let touching = PenSample {
        x: 0.5,
        y: 0.5,
        contact: PenContact::Touch,
        tool: PenTool::Pen,
        pressure: 0.8,
        tilt_x: 0.0,
        tilt_y: 0.0,
        buttons: 0,
        time_us: 1_000,
    };
    phone.node.mirror_pen(pc_id, &[touching]).unwrap();
    phone
        .node
        .mirror_pen(
            pc_id,
            &[PenSample { contact: PenContact::Away, pressure: 0.0, time_us: 2_000, ..touching }],
        )
        .unwrap();
    // Nothing to wait on for a pen that must not draw: give it time to.
    tokio::time::sleep(Duration::from_millis(400)).await;

    assert!(pc.platform.pen.lock().unwrap().is_empty(), "nothing drawn");
    while let Ok(event) = pc.events.try_recv() {
        assert!(
            !matches!(event, NodeEvent::RemoteInputRequested { .. }),
            "and nothing asked: the pen isn't this phone's to use here"
        );
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_offline_fifo_clipboard_replacement_and_drain_on_reconnect() {
    use nectarlink_core::{QueueKind, QueueStatus};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write", "link.open"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    assert!(
        pc.node
            .send_clipboard_rich_with_options(phone_id, "live".into(), None, None, false, true)
            .await
            .is_err()
    );
    assert!(
        pc.node
            .send_clipboard_image_with_options(phone_id, "image/png".into(), vec![1], false, true)
            .await
            .is_err()
    );
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    let src = tempfile::tempdir().unwrap();
    let file_id = pc
        .node
        .send_files(phone_id, vec![outgoing(src.path(), "alpha.txt", b"queued-alpha-payload")])
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "clip-v1".into()).await.unwrap();
    pc.node.open_link(phone_id, "https://example.com/queued".into()).await.unwrap();
    pc.node.send_clipboard(phone_id, "clip-v2".into()).await.unwrap();

    let queued = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(queued.len(), 3, "second clipboard send must replace the waiting first clipboard item");
    assert_eq!(queued[0].id, file_id);
    assert_eq!(queued[0].kind, QueueKind::Files);
    assert_eq!(queued[0].status, QueueStatus::Waiting);
    assert_eq!(queued[1].kind, QueueKind::Link);
    assert_eq!(queued[1].status, QueueStatus::Waiting);
    assert_eq!(queued[2].kind, QueueKind::Clipboard);
    assert_eq!(queued[2].title, "clip-v2");
    assert_eq!(queued[2].status, QueueStatus::Waiting);
    assert!(queued[0].seq < queued[1].seq && queued[1].seq < queued[2].seq);

    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), "clip.write".into(), "link.open".into()],
        )
        .await;

    let received = wait_transfer(&mut phone, &file_id, "queued file delivered on reconnect", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"queued-alpha-payload");

    let deadline = tokio::time::Instant::now() + WAIT;
    while (phone.platform.clipboard.lock().unwrap().is_empty()
        || phone.platform.links.lock().unwrap().is_empty()
        || !pc.node.send_queue(Some(phone_id)).unwrap().is_empty())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["clip-v2"]);
    assert_eq!(*phone.platform.links.lock().unwrap(), ["https://example.com/queued"]);
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_survives_node_restart_and_delivers_on_reconnect() {
    use nectarlink_core::QueueStatus;

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let file_id = pc
        .node
        .send_files(phone_id, vec![outgoing(src.path(), "persisted.txt", b"survives-node-restart")])
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "persisted-clip".into()).await.unwrap();
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 2);

    let pc_dir = pc.dir;
    pc.node.shutdown().await;

    let pc = start_in(pc_dir, "Desktop", DeviceKind::Desktop).await;
    let recovered = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(recovered.len(), 2);
    assert!(recovered.iter().all(|i| i.status == QueueStatus::Waiting));

    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    phone
        .node
        .update_power(PowerLevel::NotApplicable, vec!["media.control".into(), "clip.write".into()])
        .await;
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    phone.node.add_known_addrs(pc.node.device_id(), &pc.node.direct_addrs().await);

    let received = wait_transfer(&mut phone, &file_id, "persisted file delivered", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"survives-node-restart");

    let deadline = tokio::time::Instant::now() + WAIT;
    while (phone.platform.clipboard.lock().unwrap().is_empty()
        || !pc.node.send_queue(Some(phone_id)).unwrap().is_empty())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["persisted-clip"]);
    assert!(pc.node.send_queue(None).unwrap().is_empty());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_source_file_deleted_or_modified_fails_cleanly_and_retry_works() {
    use nectarlink_core::QueueStatus;

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let missing_path = src.path().join("missing.txt");
    let modified_path = src.path().join("modified.txt");
    let valid_path = src.path().join("valid.txt");
    std::fs::write(&missing_path, b"will-be-deleted").unwrap();
    std::fs::write(&modified_path, b"original-bytes").unwrap();
    std::fs::write(&valid_path, b"good-bytes").unwrap();

    let missing_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "missing.txt".into(),
                folder: None,
                source: FileSource::Path(missing_path.clone()),
            }],
        )
        .await
        .unwrap();
    let modified_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "modified.txt".into(),
                folder: None,
                source: FileSource::Path(modified_path.clone()),
            }],
        )
        .await
        .unwrap();
    let valid_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "valid.txt".into(),
                folder: None,
                source: FileSource::Path(valid_path),
            }],
        )
        .await
        .unwrap();

    // Mutate/remove the first two source files while queued.
    std::fs::remove_file(&missing_path).unwrap();
    std::fs::write(&modified_path, b"modified-after-queuing-different-length").unwrap();

    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    let received =
        wait_transfer(&mut phone, &valid_id, "valid file still delivered past failed items", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"good-bytes");

    eventually("two items queued", || pc.node.send_queue(Some(phone_id)).unwrap().len() == 2).await;

    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(queue.len(), 2);
    let missing_item = queue.iter().find(|i| i.id == missing_id).unwrap();
    assert!(matches!(
        &missing_item.status,
        QueueStatus::Failed { error } if error.contains("File was deleted before sending: missing.txt")
    ));
    let modified_item = queue.iter().find(|i| i.id == modified_id).unwrap();
    assert!(matches!(
        &modified_item.status,
        QueueStatus::Failed { error } if error.contains("File was modified before sending: modified.txt")
    ));

    // Clearing finished items removes both failed entries.
    assert_eq!(pc.node.clear_finished_queue_items(Some(phone_id)).unwrap(), 2);
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    // Also verify retry_queue_item when a toggle caused a failure while queued:
    let phone_dir2 = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline 2", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let retry_id = pc
        .node
        .send_files(phone_id, vec![outgoing(src.path(), "retry.txt", b"retry-success")])
        .await
        .unwrap();
    pc.node.set_device_toggle(phone_id, "files", false).unwrap();

    let mut phone = start_in(phone_dir2, "Pixel", DeviceKind::Phone).await;
    wait_online(&mut pc, phone_id).await;

    let deadline = tokio::time::Instant::now() + WAIT;
    while !pc
        .node
        .send_queue(Some(phone_id))
        .unwrap()
        .iter()
        .any(|i| i.id == retry_id && matches!(i.status, QueueStatus::Failed { .. }))
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    pc.node.set_device_toggle(phone_id, "files", true).unwrap();
    assert!(pc.node.retry_queue_item(&retry_id).unwrap());

    let retried_paths = wait_transfer(&mut phone, &retry_id, "retried file delivered", saved).await;
    assert_eq!(std::fs::read(&retried_paths[0]).unwrap(), b"retry-success");

    eventually("the queue drained", || pc.node.send_queue(Some(phone_id)).unwrap().is_empty()).await;
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_cancel_waiting_and_mid_transfer_cleans_up_and_unpair_drops_queue() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let fd_src_path = src.path().join("fd_source.bin");
    std::fs::write(&fd_src_path, b"staged-descriptor-bytes").unwrap();
    let fd_handle = std::fs::File::open(&fd_src_path).unwrap();

    let staged_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "staged.bin".into(),
                folder: None,
                source: FileSource::File(fd_handle),
            }],
        )
        .await
        .unwrap();

    let staging_dir = pc.dir.path().join("queue_staging").join(&staged_id);
    assert!(staging_dir.exists(), "FileSource::File must be staged in queue_staging/<id>");

    assert!(pc.node.cancel_queue_item(&staged_id).unwrap());
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());
    assert!(!staging_dir.exists(), "cancelling a queued item must delete its staged files");

    // Enqueue 2 items (one staged file + one clipboard clip) and unpair: both are dropped and
    // QueueDroppedOnUnpair is emitted with dropped_count == 2.
    let fd_handle2 = std::fs::File::open(&fd_src_path).unwrap();
    let staged_id2 = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "staged2.bin".into(),
                folder: None,
                source: FileSource::File(fd_handle2),
            }],
        )
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "dropped-on-unpair".into()).await.unwrap();
    let staging_dir2 = pc.dir.path().join("queue_staging").join(&staged_id2);
    assert!(staging_dir2.exists());
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 2);

    pc.node.unpair(phone_id).await.unwrap();
    let dropped_count = wait_for(&mut pc, "QueueDroppedOnUnpair event", |e| match e {
        NodeEvent::QueueDroppedOnUnpair { peer, dropped_count, .. } if *peer == phone_id => {
            Some(*dropped_count)
        }
        _ => None,
    })
    .await;
    assert_eq!(dropped_count, 2);
    assert!(pc.node.send_queue(None).unwrap().is_empty());
    assert!(!staging_dir2.exists(), "unpairing must clean up staged files for dropped queue items");

    pc.node.shutdown().await;
}

/// Whether the database files hold `needle`, as someone reading the disk would see them.
fn database_contains(dir: &std::path::Path, needle: &[u8]) -> bool {
    ["nectarlink.db", "nectarlink.db-wal"].iter().any(|name| {
        std::fs::read(dir.join(name)).is_ok_and(|bytes| bytes.windows(needle.len()).any(|w| w == needle))
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn clearing_removes_queued_clips_and_links_but_not_files() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write", "link.open"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let path = src.path().join("keep.txt");
    std::fs::write(&path, b"keep").unwrap();
    pc.node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "keep.txt".into(),
                folder: None,
                source: FileSource::File(std::fs::File::open(&path).unwrap()),
            }],
        )
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "a-copied-secret".into()).await.unwrap();
    pc.node.open_link(phone_id, "https://example.com/a-link".into()).await.unwrap();
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 3);

    // Clearing the clipboard history takes the clip, not the link or the file.
    pc.node.clear_clipboard_history().unwrap();
    let kinds: Vec<_> = pc.node.send_queue(Some(phone_id)).unwrap().iter().map(|i| i.title.clone()).collect();
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(!kinds.iter().any(|t| t.contains("a-copied-secret")));

    // Clearing everything takes the link too; the file the user chose to send stays.
    pc.node.clear_all_local_data().unwrap();
    let left = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].title, "keep.txt");
    pc.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_offline_no_busy_loop_timeline_only_on_delivery_and_clear_history_preserves_queue() {
    use nectarlink_core::{TimelineKind, TimelineQuery};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write", "link.open"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Enqueue a staged file, a clipboard item, and a link while phone is offline.
    let src = tempfile::tempdir().unwrap();
    let fd_src_path = src.path().join("staged_deliver.txt");
    std::fs::write(&fd_src_path, b"staged-for-delivery").unwrap();
    let fd_handle = std::fs::File::open(&fd_src_path).unwrap();
    let file_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "staged_deliver.txt".into(),
                folder: None,
                source: FileSource::File(fd_handle),
            }],
        )
        .await
        .unwrap();
    let staging_dir = pc.dir.path().join("queue_staging").join(&file_id);
    assert!(staging_dir.exists());

    // Clearing local history and caches leaves a file waiting to send, and its staged copy.
    pc.node.clear_all_local_data().unwrap();
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 1);
    assert!(staging_dir.exists(), "clear_all_local_data must not delete queue_staging");

    pc.node.send_clipboard(phone_id, "offline-clip-text".into()).await.unwrap();
    pc.node.open_link(phone_id, "https://example.com/offline-link".into()).await.unwrap();

    // 1. Timeline must NOT record any Sent/Opened entries while items are still waiting in the queue.
    let tl_before = pc
        .node
        .timeline_page(&TimelineQuery { device: Some(phone_id), limit: 50, ..Default::default() })
        .unwrap();
    assert_eq!(
        tl_before.total, 0,
        "timeline must not record queued items before they are actually delivered"
    );

    // 2. Setting a past next_retry_ms on a waiting item for an offline peer must NOT cause a 50ms busy loop.
    assert!(pc.node.debug_set_queue_retry_ms(&file_id, 1, 1_000).unwrap());
    // A measuring window: how often the coordinator wakes while the peer is away.
    tokio::time::sleep(Duration::from_millis(60)).await;
    let ticks_start = pc.node.queue_coordinator_ticks();
    tokio::time::sleep(Duration::from_millis(450)).await;
    let ticks_elapsed = pc.node.queue_coordinator_ticks().saturating_sub(ticks_start);
    assert!(
        ticks_elapsed <= 1,
        "queue coordinator must stay idle while peer is offline, got {ticks_elapsed} ticks in 450ms"
    );

    // 3. What's waiting to send isn't readable in the database, though the queue shows it.
    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    assert!(queue.iter().any(|i| i.title == "offline-clip-text"));
    assert!(!database_contains(pc.dir.path(), b"offline-clip-text"), "a queued clip is sealed on disk");
    assert!(
        !database_contains(pc.dir.path(), b"example.com/offline-link"),
        "a queued link is sealed on disk"
    );

    // 4. Bring phone online: all 3 items are delivered, staged files are deleted, and timeline records all 3.
    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), "clip.write".into(), "link.open".into()],
        )
        .await;

    let received = wait_transfer(&mut phone, &file_id, "staged file delivered", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"staged-for-delivery");

    let deadline = tokio::time::Instant::now() + WAIT;
    while (phone.platform.clipboard.lock().unwrap().is_empty()
        || phone.platform.links.lock().unwrap().is_empty()
        || !pc.node.send_queue(Some(phone_id)).unwrap().is_empty())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // Removed once delivered; on Windows that can take a moment after the send lets go of it.
    eventually("the staged directory removed", || !staging_dir.exists()).await;
    assert!(!staging_dir.exists(), "staged directory must be deleted once file delivery completes");
    let tl_after = pc
        .node
        .timeline_page(&TimelineQuery { device: Some(phone_id), limit: 50, ..Default::default() })
        .unwrap();
    assert_eq!(tl_after.total, 3, "timeline must record File, Clip, and Link once delivered");
    assert!(tl_after.entries.iter().any(|e| e.kind == TimelineKind::File && !e.incoming));
    assert!(tl_after.entries.iter().any(|e| e.kind == TimelineKind::Clip && !e.incoming));
    assert!(tl_after.entries.iter().any(|e| e.kind == TimelineKind::Link && !e.incoming));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A phone sees the PC's Wi-Fi and Bluetooth and switches them (#636), with
/// the PC's volume's permission.
#[tokio::test]
async fn a_phone_switches_the_pcs_wifi_and_bluetooth() {
    use nectarlink_core::{DECK_ACTIONS, DeckState, PC_RADIOS};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS, PC_RADIOS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    let initial = DeckState { wifi: Some(true), bluetooth: Some(false), ..DeckState::default() };
    pc.node.set_deck_state(initial.clone()).await.unwrap();

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    wait_for(&mut phone, "radios in the first deck state", |e| match e {
        NodeEvent::DeckState { device, state } if *device == pc_id && *state == initial => Some(()),
        _ => None,
    })
    .await;

    with_timeout("bluetooth on", phone.node.set_pc_radio(pc_id, None, Some(true))).await.unwrap();
    wait_for(&mut phone, "bluetooth on in the deck state", |e| match e {
        NodeEvent::DeckState { device, state }
            if *device == pc_id && state.bluetooth == Some(true) && state.wifi == Some(true) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(*pc.platform.pc_radio_changes.lock().unwrap(), vec![(None, Some(true))]);

    // Nothing to switch is the phone's mistake.
    assert!(matches!(phone.node.set_pc_radio(pc_id, None, None).await, Err(Error::Protocol(_))));
    // With PC actions and remote input off, it's denied.
    pc.node.set_device_toggle(phone_id, "pc_actions", false).unwrap();
    assert!(matches!(phone.node.set_pc_radio(pc_id, Some(false), None).await, Err(Error::Denied)));
    assert_eq!(pc.platform.pc_radio_changes.lock().unwrap().len(), 1);
}

/// A PC that doesn't offer `pc.radios` isn't asked.
#[tokio::test]
async fn a_pc_without_radio_controls_is_not_asked() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::DECK_ACTIONS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    assert!(matches!(phone.node.set_pc_radio(pc_id, Some(true), None).await, Err(Error::Unsupported)));
    assert!(pc.platform.pc_radio_changes.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_audio_reaches_the_phone_over_both_paths() {
    use nectarlink_core::{DECK_ACTIONS, PC_AUDIO};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[DECK_ACTIONS, PC_AUDIO]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    // "Phone speaker" can be turned on from either device, so the phone plays whatever its
    // paired PC streams: small frames go as datagrams, larger ones on a stream.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut heard = 0;
    while heard == 0 && tokio::time::Instant::now() < deadline {
        let _ = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![1u8; 480]).await;
        let _ = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![2u8; 4000]).await;
        while let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(40), phone.events.recv()).await {
            if matches!(ev, NodeEvent::PcAudioFrame { .. }) {
                heard += 1;
            }
        }
    }
    assert!(heard > 0, "the phone never surfaced the PC's audio");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Play on phone for a video file: the phone reads only the file the PC
/// offered, in ranges, while the offer is open.
#[tokio::test(flavor = "multi_thread")]
async fn play_on_phone_offers_a_video_file_the_phone_reads_in_ranges() {
    use nectarlink_core::{MEDIA_STREAM, MEDIA_WATCH, MEDIA_WATCH_MAX_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MEDIA_STREAM]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[MEDIA_WATCH, nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Nothing offered yet: nothing to read.
    let early = phone.node.watch_file_read(pc_id, 0, 1024).await;
    assert!(matches!(early, Err(Error::Denied)), "{early:?}");

    let dir = tempfile::tempdir().unwrap();
    let movie = dir.path().join("Holiday.mp4");
    let bytes: Vec<u8> = (0..(MEDIA_WATCH_MAX_READ as usize + 300_000)).map(|i| (i % 251) as u8).collect();
    std::fs::write(&movie, &bytes).unwrap();
    with_timeout(
        "offer the file",
        pc.node.offer_watch_file(phone_id, "vlc.exe".into(), Some("Holiday".into()), movie.clone(), 61_500),
    )
    .await
    .unwrap();
    let offered = format!("vlc.exe: Holiday [Holiday.mp4 {} at 61500]", bytes.len());
    assert_eq!(*phone.platform.watch_offers.lock().unwrap(), [offered]);

    // Ranges come back as they are on the PC, capped at one read's worth.
    let (size, head) =
        with_timeout("read the start", phone.node.watch_file_read(pc_id, 0, 1000)).await.unwrap();
    assert_eq!((size, head.as_slice()), (bytes.len() as u64, &bytes[..1000]));
    let (_, big) = with_timeout("read a lot", phone.node.watch_file_read(pc_id, 10, u64::MAX)).await.unwrap();
    assert_eq!(big.len() as u64, MEDIA_WATCH_MAX_READ);
    assert_eq!(big.as_slice(), &bytes[10..10 + MEDIA_WATCH_MAX_READ as usize]);
    let tail_at = bytes.len() as u64 - 100;
    let (_, tail) =
        with_timeout("read the end", phone.node.watch_file_read(pc_id, tail_at, 4096)).await.unwrap();
    assert_eq!(tail.as_slice(), &bytes[tail_at as usize..]);
    let (_, past) =
        with_timeout("read past it", phone.node.watch_file_read(pc_id, bytes.len() as u64 + 5, 10))
            .await
            .unwrap();
    assert!(past.is_empty());

    // Turning media off revokes the open file offer permanently (re-enabling
    // media does not revive the old offer without offering again).
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    let revoked = phone.node.watch_file_read(pc_id, 0, 10).await;
    assert!(matches!(revoked, Err(Error::Denied)), "{revoked:?}");
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let still_revoked = phone.node.watch_file_read(pc_id, 0, 10).await;
    assert!(matches!(still_revoked, Err(Error::Denied)), "{still_revoked:?}");

    // A streamed offer replaces it: the file can't be read any more.
    with_timeout("offer a stream", pc.node.offer_watch(phone_id, "Chrome".into(), None)).await.unwrap();
    let after = phone.node.watch_file_read(pc_id, 0, 10).await;
    assert!(matches!(after, Err(Error::Denied)), "{after:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn play_on_phone_lets_the_phone_watch_only_what_the_pc_offered() {
    use nectarlink_core::{MEDIA_STREAM, MEDIA_WATCH, MIRROR_SCREEN, MirrorStart};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MEDIA_STREAM]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[MEDIA_WATCH, nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let watch = |player: &str| MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: true,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: Some(player.into()),
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    // Not offered: the phone can't watch, and the PC isn't asked to share its screen.
    let early = phone.node.mirror_start(pc_id, watch("Chrome")).await;
    assert!(matches!(early, Err(Error::Denied)), "{early:?}");
    assert!(pc.platform.mirror_asks.lock().unwrap().is_empty());

    with_timeout("offer", pc.node.offer_watch(phone_id, "Chrome".into(), Some("A video".into())))
        .await
        .unwrap();
    assert_eq!(*phone.platform.watch_offers.lock().unwrap(), ["Chrome: A video"]);

    // Another player than the one offered: no.
    let other = phone.node.mirror_start(pc_id, watch("Spotify")).await;
    assert!(matches!(other, Err(Error::Denied)), "{other:?}");

    // The one offered: the PC streams it, with its sound.
    with_timeout("watch", phone.node.mirror_start(pc_id, watch("Chrome"))).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280 with sound watching Chrome"]);
    // The PC may open the stream to it, though screen sharing is off for the phone.
    let stream = with_timeout("open", pc.node.mirror_open(phone_id)).await.unwrap();
    drop(stream);

    // Stopped and started again (the phone rotated): still allowed.
    with_timeout("stop", phone.node.mirror_stop(pc_id, MIRROR_SCREEN)).await;
    with_timeout("watch again", phone.node.mirror_start(pc_id, watch("Chrome"))).await.unwrap();

    // The screen itself stays off limits.
    let screen = MirrorStart { watch: None, audio: false, ..watch("Chrome") };
    let denied = phone.node.mirror_start(pc_id, screen).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    // With media off for the phone, the PC can't offer, and previously offered
    // watches can no longer start or open a stream (even if media is turned back on).
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    let watch_revoked = phone.node.mirror_start(pc_id, watch("Chrome")).await;
    assert!(matches!(watch_revoked, Err(Error::Denied)), "{watch_revoked:?}");
    let open_revoked = pc.node.mirror_open(phone_id).await;
    assert!(matches!(open_revoked, Err(Error::Denied)), "{open_revoked:?}");
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let watch_still_revoked = phone.node.mirror_start(pc_id, watch("Chrome")).await;
    assert!(matches!(watch_still_revoked, Err(Error::Denied)), "{watch_still_revoked:?}");
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    let off = pc.node.offer_watch(phone_id, "Chrome".into(), None).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn play_on_phone_needs_a_phone_that_can_watch() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MEDIA_STREAM]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let offer = pc.node.offer_watch(phone.node.device_id(), "Chrome".into(), None).await;
    assert!(matches!(offer, Err(Error::Unsupported)), "{offer:?}");
    assert!(phone.platform.watch_offers.lock().unwrap().is_empty());
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calls_sound_moves_to_the_pc_and_back() {
    use nectarlink_core::{CallState, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL, nectarlink_core::CALLS_AUDIO],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let call = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };

    // Only a call in progress: not a ringing one, not another.
    phone.node.call_changed(call.clone()).await.unwrap();
    let ringing = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(ringing, Err(Error::NotFound)), "{ringing:?}");
    phone.node.call_changed(CallState { state: "active".into(), ..call.clone() }).await.unwrap();
    let other = pc.node.call_audio_start(phone_id, "c0".into()).await;
    assert!(matches!(other, Err(Error::NotFound)), "{other:?}");
    with_timeout("call_audio_start", pc.node.call_audio_start(phone_id, "c1".into())).await.unwrap();
    assert_eq!(*phone.platform.call_audio_asks.lock().unwrap(), ["start c1"]);

    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 16_000, channels: 1 };
    async fn send(
        stream: nectarlink_core::MirrorStream,
        config: &MirrorAudioConfig,
    ) -> Arc<nectarlink_core::MirrorStream> {
        let stream = Arc::new(stream);
        let (sender, config) = (stream.clone(), config.to_cbor());
        let sent = tokio::task::spawn_blocking(move || {
            [
                sender.send(PacketKind::Config, 0, config),
                sender.send(PacketKind::Frame, 20_000, vec![7u8; 640]),
            ]
        })
        .await
        .unwrap();
        assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
        stream
    }

    // The other party, phone to PC.
    let down = with_timeout("downlink", phone.node.call_audio_open(pc_id, false)).await.unwrap();
    let _down = send(down, &config).await;
    let deadline = std::time::Instant::now() + WAIT;
    while pc.platform.call_audio.got.lock().unwrap().len() < 2 {
        assert!(std::time::Instant::now() < deadline, "{:?}", pc.platform.call_audio.got.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(pc.platform.call_audio.got.lock().unwrap()[..2], ["config 16000 Hz x1", "audio 640"]);

    // The PC's microphone, PC to phone.
    let up = with_timeout("uplink", pc.node.call_audio_open(phone_id, true)).await.unwrap();
    let _up = send(up, &config).await;
    let pcm = wait_for(&mut phone, "uplink", |e| match e {
        NodeEvent::CallAudioUplink { device, pcm } if *device == pc_id => Some(pcm.clone()),
        _ => None,
    })
    .await;
    assert_eq!(pcm, vec![7u8; 640]);

    // The PC stops: the phone is told.
    pc.node.call_audio_stop(phone_id).await;
    let deadline = std::time::Instant::now() + WAIT;
    while !phone.platform.call_audio_asks.lock().unwrap().contains(&"stop".to_owned()) {
        assert!(std::time::Instant::now() < deadline, "the phone wasn't told to stop");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // The phone loses the call's sound while the call goes on (#1183): the PC is told
    // why, not just that it stopped.
    phone
        .node
        .call_audio_lost(pc_id, Some("nothing left to hear the call with: REDIRECTED: read error -6".into()))
        .await;
    let deadline = std::time::Instant::now() + WAIT;
    while !pc.platform.call_audio_asks.lock().unwrap().contains(&"lost".to_owned()) {
        assert!(std::time::Instant::now() < deadline, "the PC wasn't told the phone lost the sound");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!pc.platform.call_audio_asks.lock().unwrap().contains(&"stop".to_owned()));

    // That call stays on the phone (#1343): asking again would flip back a moment later, so
    // the phone says no without trying, and the PC tells its user the phone doesn't allow it.
    let again = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(again, Err(Error::Unsupported)), "{again:?}");
    let starts = |p: &Mutex<Vec<String>>| {
        p.lock().unwrap().iter().filter(|a| a.starts_with("start")).cloned().collect::<Vec<_>>()
    };
    assert_eq!(starts(&phone.platform.call_audio_asks), ["start c1"]);
    // The next call tries afresh.
    phone
        .node
        .call_changed(CallState { id: "c2".into(), state: "active".into(), ..call.clone() })
        .await
        .unwrap();
    with_timeout("call_audio_start c2", pc.node.call_audio_start(phone_id, "c2".into())).await.unwrap();
    assert_eq!(starts(&phone.platform.call_audio_asks), ["start c1", "start c2"]);

    // With the call's sound (or calls) off for the PC on the phone, the PC's ask is refused.
    phone.node.set_device_toggle(pc_id, "call_audio", false).unwrap();
    let off = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    phone.node.set_device_toggle(pc_id, "call_audio", true).unwrap();
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    let off = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_test_sound_goes_to_the_phone_and_comes_back_with_no_call() {
    use nectarlink_core::{MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_AUDIO_TEST]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Streams nobody asked for are refused: the stream opens, but nothing arrives.
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));

    // No call needed.
    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();
    let up = Arc::new(with_timeout("test uplink", pc.node.call_audio_test_open(phone_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 16_000, channels: 1 };
    let sender = up.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Frame, 20_000, vec![3u8; 640]),
            sender.send(PacketKind::Frame, 40_000, vec![4u8; 640]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");

    // The phone's speaker gets each packet...
    let first = wait_for(&mut phone, "test sound", |e| match e {
        NodeEvent::CallAudioTestUplink { device, pcm } if *device == pc_id => Some(pcm.clone()),
        _ => None,
    })
    .await;
    assert_eq!(first, vec![3u8; 640]);
    // ...and the PC gets them back, as they were sent, with their times.
    let deadline = std::time::Instant::now() + WAIT;
    while pc.platform.call_audio_test.got.lock().unwrap().len() < 2 {
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            pc.platform.call_audio_test.got.lock().unwrap()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(*pc.platform.call_audio_test.got.lock().unwrap(), [(20_000, 640), (40_000, 640)]);
    assert_eq!(*pc.platform.call_audio_test.configs.lock().unwrap(), 1);
    // A call's own sound never saw any of it.
    assert!(pc.platform.call_audio.got.lock().unwrap().is_empty());
    assert!(phone.platform.call_audio_asks.lock().unwrap().is_empty());

    // The PC stops: the phone's speaker is told, and the PC's sink ends.
    pc.node.call_audio_test_stop(phone_id).await;
    wait_for(&mut phone, "test ended", |e| {
        matches!(e, NodeEvent::CallAudioTestEnded { device } if *device == pc_id).then_some(())
    })
    .await;
    let deadline = std::time::Instant::now() + WAIT;
    while !pc.platform.call_audio_test.ended.load(std::sync::atomic::Ordering::Acquire) {
        assert!(std::time::Instant::now() < deadline, "the PC's sink wasn't ended");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // With the call's sound off for the PC on the phone, the test is refused too.
    phone.node.set_device_toggle(pc_id, "call_audio", false).unwrap();
    let off = pc.node.call_audio_test_start(phone_id).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_ringing_on_the_phone_ends_a_sound_test() {
    use nectarlink_core::{CallState, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_AUDIO_TEST],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();
    let up = Arc::new(with_timeout("test uplink", pc.node.call_audio_test_open(phone_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 16_000, channels: 1 };
    let sender = up.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Frame, 20_000, vec![3u8; 640]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut phone, "test sound", |e| {
        matches!(e, NodeEvent::CallAudioTestUplink { device, .. } if *device == pc_id).then_some(())
    })
    .await;

    // A call rings: the phone's speaker stops playing the PC's microphone.
    let ringing = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(ringing).await.unwrap();
    wait_for(&mut phone, "test ended", |e| {
        matches!(e, NodeEvent::CallAudioTestEnded { device } if *device == pc_id).then_some(())
    })
    .await;
    // The PC's side ends with it, and the test is over for the PC too.
    let deadline = std::time::Instant::now() + WAIT;
    while !pc.platform.call_audio_test.ended.load(std::sync::atomic::Ordering::Acquire) {
        assert!(std::time::Instant::now() < deadline, "the PC's sink wasn't ended");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_phone_has_no_test_and_a_test_gives_way_to_a_calls_sound() {
    use nectarlink_core::CallState;

    // A phone without `call.audio.test`: the PC doesn't even ask.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut old = device_with("Old", DeviceKind::Phone, &[nectarlink_core::CALLS_STATE]).await;
    pair_qr(&mut pc, &mut old).await;
    let unsupported = pc.node.call_audio_test_start(old.node.device_id()).await;
    assert!(matches!(unsupported, Err(Error::Unsupported)), "{unsupported:?}");
    pc.node.shutdown().await;
    old.node.shutdown().await;

    // A phone that offers both: a call's sound starting ends the test, and a call's
    // sound under way keeps the test out.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::CALLS_STATE,
            nectarlink_core::CALLS_CONTROL,
            nectarlink_core::CALLS_AUDIO,
            nectarlink_core::CALLS_AUDIO_TEST,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();
    let call = CallState {
        id: "c1".into(),
        state: "active".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(call).await.unwrap();
    // Any call on the phone keeps a new test out, even with its sound on the phone.
    let busy = pc.node.call_audio_test_start(phone_id).await;
    assert!(matches!(busy, Err(Error::Denied)), "{busy:?}");
    with_timeout("call audio", pc.node.call_audio_start(phone_id, "c1".into())).await.unwrap();
    // The test ended; its stream is refused now.
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));
    let _ = pc_id;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_streams_its_microphone_when_its_user_agrees() {
    use nectarlink_core::{MIC_LISTEN, MIC_STREAM, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIC_LISTEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC asks; the phone asks its user (the platform), nothing streams yet.
    with_timeout("mic_start", pc.node.mic_start(phone_id)).await.unwrap();
    assert_eq!(*phone.platform.mic_asks.lock().unwrap(), ["start"]);

    // The user agreed: the phone streams 48 kHz mono.
    let stream = Arc::new(with_timeout("mic_open", phone.node.mic_open(pc_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 48_000, channels: 1 };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Frame, 10_000, vec![0u8; 960]),
            sender.send(PacketKind::Frame, 20_000, vec![1u8; 960]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut pc, "mic on", |e| matches!(e, NodeEvent::Mic { on: true, .. }).then_some(())).await;
    let deadline = std::time::Instant::now() + WAIT;
    while pc.platform.mic.got.lock().unwrap().len() < 3 {
        assert!(std::time::Instant::now() < deadline, "{:?}", pc.platform.mic.got.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(pc.platform.mic.got.lock().unwrap()[..3], ["config 48000 Hz x1", "audio 960", "audio 960"]);

    // The PC stops listening: the phone is told to stop recording.
    pc.node.mic_stop(phone_id).await;
    wait_for(&mut pc, "mic off", |e| matches!(e, NodeEvent::Mic { on: false, .. }).then_some(())).await;
    let deadline = std::time::Instant::now() + WAIT;
    while !phone.platform.mic_asks.lock().unwrap().contains(&"stop".to_owned()) {
        assert!(std::time::Instant::now() < deadline, "the phone wasn't told to stop");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // With the microphone off for the PC on the phone, the PC's ask is refused.
    phone.node.set_device_toggle(pc_id, "mic", false).unwrap();
    let denied = pc.node.mic_start(phone_id).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    assert_eq!(phone.platform.mic_asks.lock().unwrap().iter().filter(|a| *a == "start").count(), 1);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_can_start_its_microphone_for_a_pc_itself() {
    use nectarlink_core::{MIC_LISTEN, MIC_STREAM, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIC_LISTEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Started on the phone, as the webcam can be: the PC never asked.
    let stream = Arc::new(with_timeout("mic_open", phone.node.mic_open(pc_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 48_000, channels: 1 };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor()))
        .await
        .unwrap();
    assert_eq!(sent, MirrorSend::Queued);
    let device = wait_for(&mut pc, "mic on", |e| match e {
        NodeEvent::Mic { device, on: true } => Some(*device),
        _ => None,
    })
    .await;
    assert_eq!(device, phone_id);
    assert!(phone.platform.mic_asks.lock().unwrap().is_empty(), "nobody was asked");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_hears_when_the_phone_declines_its_microphone_request() {
    use nectarlink_core::{MIC_LISTEN, MIC_STREAM};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIC_LISTEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("mic_start", pc.node.mic_start(phone_id)).await.unwrap();
    // The user taps Not now: no sound ever came, and the PC stops waiting.
    phone.node.mic_stop(pc_id).await;
    let device = wait_for(&mut pc, "mic off", |e| match e {
        NodeEvent::Mic { device, on: false } => Some(*device),
        _ => None,
    })
    .await;
    assert_eq!(device, phone_id);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_without_mic_listen_refuses_a_phones_microphone() {
    use nectarlink_core::{MIC_STREAM, MirrorAudioConfig, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let stream = Arc::new(with_timeout("mic_open", phone.node.mic_open(pc.node.device_id())).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 48_000, channels: 1 };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor())).await.unwrap();
    // Nothing to wait on for sound that must not play: give it time to.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pc.platform.mic.got.lock().unwrap().is_empty());
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phones_notifications_show_on_a_paired_tablet_that_shows_them() {
    let mut tablet = device_with("Tab", DeviceKind::Tablet, &[nectarlink_core::NOTIFY_SHOW]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut tablet, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", true)]).await;
    let items = wait_for(&mut tablet, "snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id => Some(items.clone()),
        _ => None,
    })
    .await;
    assert_eq!(items.len(), 1);

    phone.node.notification_posted(note("b", "com.chat", "Kim", true)).await;
    let posted = wait_for(&mut tablet, "posted", |e| match e {
        NodeEvent::NotificationPosted { device, notification } if *device == phone_id => {
            Some(notification.key.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(posted, "b");

    // Dismissed on the tablet: gone on the phone too.
    with_timeout("dismiss", tablet.node.dismiss_notification(phone_id, "b".into())).await.unwrap();

    tablet.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_keeps_its_notifications_from_a_phone_that_doesnt_show_them() {
    let mut other = device("Other phone", DeviceKind::Phone).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut other, &mut phone).await;
    grant_notification_access(&phone).await;
    phone.node.notification_posted(note("a", "com.chat", "Sam", true)).await;
    let got = tokio::time::timeout(Duration::from_millis(800), async {
        loop {
            match other.events.recv().await {
                Ok(NodeEvent::NotificationPosted { .. } | NodeEvent::NotificationsReset { .. }) => {
                    return true;
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return false,
            }
        }
    })
    .await;
    assert!(!matches!(got, Ok(true)), "notifications went to a phone that doesn't show them");
    other.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test]
async fn usb_upgrade_reconnect_and_realtime_pcm_do_not_starve_control_rpcs() {
    use nectarlink_core::ConnectionPath;

    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &["find.ring"]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &["find.ring"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert!(matches!(
        pc.node.paired_devices().unwrap()[0].link,
        LinkState::Online { path: ConnectionPath::Lan, .. }
    ));

    // Attach USB tunnel while a LAN session is already live: both sides upgrade to ConnectionPath::Usb.
    let usb_port = phone.node.usb_port().expect("phone USB TCP listener");
    let tunnel_addr: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into();
    // Paired already: its keys are checked, so the tunnel needs no nonce.
    pc.node.connect_usb_tunnel(tunnel_addr, None).await.expect("connect USB tunnel");

    wait_for(&mut pc, "pc upgrades to usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone upgrades to usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // Enqueue a burst of 512 >960-byte PCM frames (2x OUTBOX_CAPACITY, going through
    // try_send_realtime) before the writer task runs and verify that excess frames past
    // half outbox capacity are dropped while control RPCs (ring) still complete promptly.
    const BURST_FRAMES: usize = 512;
    let payload = vec![0u8; 1_000];
    for _ in 0..BURST_FRAMES {
        pc.node
            .send_pc_audio_pcm(&phone_id, 48_000, 2, payload.clone())
            .await
            .expect("realtime PCM enqueue returns Ok even when dropping frames");
    }
    with_timeout("ring during realtime pcm burst", pc.node.ring(phone_id, true))
        .await
        .expect("control RPC succeeds during realtime burst");
    assert_eq!(*phone.platform.rings.lock().unwrap(), [true]);

    let mut received_pcm = 0usize;
    while let Ok(ev) = phone.events.try_recv() {
        if matches!(ev, NodeEvent::PcAudioFrame { .. }) {
            received_pcm += 1;
        }
    }
    assert!(
        (1..=128).contains(&received_pcm),
        "expected excess realtime frames to be dropped past half outbox capacity (128), got {received_pcm}"
    );

    // Shut down the phone (which closes the USB TCP tunnel) and restart it over LAN.
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline before restart", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let TestDevice { node: old_phone, dir, .. } = phone;
    drop(old_phone);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    wait_online_after_start(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    with_timeout("ring after restart", pc.node.ring(phone_id, false))
        .await
        .expect("ring works after restart");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Throughput of one large file between two devices in this process, over
/// loopback. Not a check: run it to measure (`--ignored --nocapture`, in
/// release), with NECTARLINK_BENCH_MB for the size (default 1024).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "benchmark"]
async fn bench_file_throughput() {
    use std::io::Write;
    let mb: usize = std::env::var("NECTARLINK_BENCH_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(1024);
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();
    let path = src.path().join("bench.bin");
    {
        let block = data(8 * 1024 * 1024, 7);
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        for _ in 0..mb / 8 {
            f.write_all(&block).unwrap();
        }
    }
    let files = vec![OutgoingFile { name: "bench.bin".into(), folder: None, source: FileSource::Path(path) }];
    let started = std::time::Instant::now();
    let id = pc.node.send_files(phone_id, files).await.expect("send starts");
    let first_byte =
        wait_transfer(&mut phone, &id, "first bytes", |t| (t.done > 0).then(|| started.elapsed())).await;
    wait_transfer(&mut phone, &id, "received", saved).await;
    let total = started.elapsed();
    let moving = total - first_byte;
    println!(
        "bench: {mb} MB in {:.2} s = {:.0} MB/s overall; first byte after {:.2} s, then {:.0} MB/s",
        total.as_secs_f64(),
        mb as f64 / total.as_secs_f64(),
        first_byte.as_secs_f64(),
        mb as f64 / moving.as_secs_f64()
    );
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A phone whose app reports `install_id` (the same on this phone after a reinstall).
async fn phone_with_install_id(name: &'static str, install_id: &str) -> TestDevice {
    init_logging();
    let dir = tempfile::tempdir().unwrap();
    let mut phone_info = info(name, DeviceKind::Phone);
    phone_info.install_id = Some(install_id.into());
    let mut config = NodeConfig::new(dir.path(), phone_info, "0.0.1-test");
    config.lan_discovery = false;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reinstalled_phone_replaces_its_old_pairing() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let mut old = phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut pc, &mut old).await;
    let old_id = old.node.device_id();
    old.node.shutdown().await;
    wait_for(&mut pc, "old phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == old_id => Some(()),
        _ => None,
    })
    .await;

    // Reinstalled: a new identity, the same install ID. Pairing it replaces the old entry.
    let mut new = phone_with_install_id("phone", INSTALL).await;
    let mut pc_events = pc.node.events();
    pair_qr(&mut pc, &mut new).await;
    let new_id = new.node.device_id();
    let mut removed = false;
    while let Ok(event) = pc_events.try_recv() {
        removed |= matches!(event, NodeEvent::DeviceRemoved(device) if device == old_id);
    }
    assert!(removed, "the old entry is announced as removed");
    let ids: Vec<nectarlink_core::DeviceId> =
        pc.node.paired_devices().unwrap().into_iter().map(|d| d.id).collect();
    assert_eq!(ids, vec![new_id]);

    pc.node.shutdown().await;
    new.node.shutdown().await;
}

/// The install ID a PC keeps for a phone.
fn install_id_of(dev: &TestDevice, peer: nectarlink_core::DeviceId) -> Option<String> {
    dev.node.paired_devices().unwrap().into_iter().find(|d| d.id == peer).and_then(|d| d.info.install_id)
}

/// The phone picks the PC from its nearby list and both confirm the code.
async fn pair_nearby_from(initiator: &mut TestDevice, host: &mut TestDevice) {
    host.node.pairing_start_qr().await.unwrap();
    initiator.node.add_known_addrs(host.node.device_id(), &host.node.direct_addrs().await);
    let (node, host_id) = (initiator.node.clone(), host.node.device_id());
    let task = tokio::spawn(async move { node.pairing_start_nearby(host_id).await });
    let (a, b) = (sas_code(initiator).await, sas_code(host).await);
    assert_eq!(a, b, "both screens show the same code");
    initiator.node.pairing_confirm(true).unwrap();
    host.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing", task).await.unwrap().expect("pairing succeeds");
    wait_online(initiator, host_id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_see_different_install_ids_for_one_phone_and_never_its_secret() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut desk = device("desk", DeviceKind::Desktop).await;
    let mut laptop = device("laptop", DeviceKind::Laptop).await;
    let mut phone = phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut desk, &mut phone).await;
    pair_qr(&mut laptop, &mut phone).await;
    let phone_id = phone.node.device_id();
    let at_desk = install_id_of(&desk, phone_id).expect("the desk knows the phone's install ID");
    let at_laptop = install_id_of(&laptop, phone_id).expect("the laptop knows the phone's install ID");
    assert_ne!(at_desk, at_laptop, "each PC sees its own");
    assert_ne!(at_desk, INSTALL, "the secret itself never goes");
    assert_ne!(at_laptop, INSTALL, "the secret itself never goes");
    // The PCs gave none (their apps have no secret here), and the phone shows none.
    assert_eq!(install_id_of(&phone, desk.node.device_id()), None);

    desk.node.shutdown().await;
    laptop.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Nearby pairing gives the install ID only once both confirmed: the phone's
/// in `pair.done`, a host phone's in its last `pair.confirm`. Either way a PC
/// sees the same value as with a QR code, so a reinstalled phone replaces
/// its old entry.
#[tokio::test(flavor = "multi_thread")]
async fn a_reinstalled_phone_replaces_its_old_pairing_after_nearby_pairing() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let pc_id = pc.node.device_id();
    let mut old = phone_with_install_id("phone", INSTALL).await;
    let old_id = old.node.device_id();
    pair_qr(&mut pc, &mut old).await;
    let by_qr = install_id_of(&pc, old_id).expect("a QR pairing gives it");

    // Paired again from the PC's side: the phone hosts, so its ID comes with
    // its last confirmation.
    with_timeout("unpair", pc.node.unpair(old_id)).await.unwrap();
    wait_for(&mut old, "phone forgets the PC", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    pair_nearby_from(&mut pc, &mut old).await;
    assert_eq!(install_id_of(&pc, old_id).as_deref(), Some(by_qr.as_str()), "the same in either flow");

    old.node.shutdown().await;
    wait_for(&mut pc, "old phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == old_id => Some(()),
        _ => None,
    })
    .await;

    // Reinstalled, and paired from the phone's nearby list: its ID comes with `pair.done`.
    let mut new = phone_with_install_id("phone", INSTALL).await;
    pair_nearby_from(&mut new, &mut pc).await;
    let new_id = new.node.device_id();
    assert_eq!(install_id_of(&pc, new_id).as_deref(), Some(by_qr.as_str()));
    let ids: Vec<nectarlink_core::DeviceId> =
        pc.node.paired_devices().unwrap().into_iter().map(|d| d.id).collect();
    assert_eq!(ids, vec![new_id], "the old entry is replaced");

    pc.node.shutdown().await;
    new.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_time_screen_consent_ends_with_the_pairing() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_INPUT, MIRROR_SCREEN, MirrorStart};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_INPUT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    // "Allow once" lets the phone view the PC's screen during this connection
    // (granted here before the phone starts, so nothing else clears it).
    pc.node.set_pc_mirror_session_allowed(phone_id, true);

    // After unpairing and pairing again, the phone has to be allowed again.
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    wait_for(&mut phone, "phone forgets the PC", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let again = phone.node.mirror_start(pc_id, options).await;
    assert!(matches!(again, Err(Error::Denied)), "expected Denied after re-pairing, got {again:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notification_history_keeps_the_newest_thousand() {
    let phone = device("phone", DeviceKind::Phone).await;
    for i in 0..1005i64 {
        phone
            .node
            .notification_posted(Notification {
                key: format!("app|{i:04}"),
                app: "org.example.chat".into(),
                app_name: "Chat".into(),
                title: Some(format!("Message {i}")),
                text: None,
                sub: None,
                when: 1_760_000_000_000 + i * 1000,
                silent: false,
                ongoing: false,
                sounded: false,
                actions: Vec::new(),
                icon: None,
                image: None,
                live: None,
                conversation: None,
            })
            .await;
    }
    let history = phone.node.notification_history(None, 5000);
    assert_eq!(history.len(), 1000);
    assert!(history.iter().all(|n| n.key.as_str() >= "app|0005"), "the oldest five are gone");
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn elevated_over_usb_is_refused_without_a_usb_connection() {
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let mut phone = device("phone", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let apk = "/data/app/~~a==/app.nectarlink-b==/base.apk".to_owned();
    let token = "0123456789abcdef0123456789abcdef".to_owned();

    // This PC doesn't watch adb, so it can't start anything over USB.
    let refused = phone.node.elevated_usb_start(pc_id, apk.clone(), token.clone(), Vec::new()).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    // A request for anything but the app's own helper never leaves the phone.
    let bad = phone.node.elevated_usb_start(pc_id, apk, token, vec!["reboot".into()]).await;
    assert!(matches!(bad, Err(Error::Protocol(_))), "{bad:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

struct MockAdbServer {
    addr: std::net::SocketAddr,
    commands: Arc<Mutex<Vec<String>>>,
    devices_tx: tokio::sync::watch::Sender<String>,
    helper_closed: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl MockAdbServer {
    async fn start(initial_devices: &str, probe_phone: nectarlink_core::DeviceId) -> Self {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn read_frame(stream: &mut tokio::net::TcpStream) -> Option<String> {
            let mut len_hex = [0u8; 4];
            stream.read_exact(&mut len_hex).await.ok()?;
            let len = usize::from_str_radix(std::str::from_utf8(&len_hex).ok()?, 16).ok()?;
            let mut buf = vec![0u8; len];
            stream.read_exact(&mut buf).await.ok()?;
            String::from_utf8(buf).ok()
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let commands = Arc::new(Mutex::new(Vec::<String>::new()));
        let commands_srv = commands.clone();
        let (devices_tx, devices_rx) = tokio::sync::watch::channel(initial_devices.to_owned());
        let helper_closed = Arc::new(tokio::sync::Notify::new());
        let helper_closed_srv = helper_closed.clone();

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let commands = commands_srv.clone();
                let mut rx = devices_rx.clone();
                let helper_closed = helper_closed_srv.clone();
                tokio::spawn(async move {
                    let Some(cmd) = read_frame(&mut socket).await else { return };
                    commands.lock().unwrap().push(cmd.clone());
                    if cmd == "host:track-devices" {
                        if socket.write_all(b"OKAY").await.is_err() {
                            return;
                        }
                        loop {
                            let body = rx.borrow_and_update().clone();
                            let frame = format!("{:04x}{body}", body.len());
                            if socket.write_all(frame.as_bytes()).await.is_err()
                                || socket.flush().await.is_err()
                            {
                                return;
                            }
                            if rx.changed().await.is_err() {
                                return;
                            }
                        }
                    } else if cmd == "host:devices-l" {
                        let body = rx.borrow().clone();
                        let frame = format!("OKAY{:04x}{body}", body.len());
                        let _ = socket.write_all(frame.as_bytes()).await;
                    } else if cmd.starts_with("host:transport:") {
                        if socket.write_all(b"OKAY").await.is_err() {
                            return;
                        }
                        let Some(next) = read_frame(&mut socket).await else { return };
                        commands.lock().unwrap().push(next.clone());
                        if socket.write_all(b"OKAY").await.is_err() {
                            return;
                        }
                        if let Some(shell_cmd) = next.strip_prefix("shell:") {
                            if shell_cmd.starts_with("dumpsys package app.nectarlink") {
                                let out = "[app.nectarlink.adbprobe]:\n  Provider{abc app.nectarlink/.usb.AdbProbeProvider}\n";
                                let _ = socket.write_all(out.as_bytes()).await;
                            } else if shell_cmd.starts_with("content query ") {
                                let out = format!("Row: 0 phone={probe_phone}\n");
                                let _ = socket.write_all(out.as_bytes()).await;
                            } else if shell_cmd.contains("app_process /system/bin") {
                                let _ = socket.write_all(b"ready 41234\n").await;
                                let _ = socket.flush().await;
                                let mut buf = [0u8; 64];
                                while matches!(socket.read(&mut buf).await, Ok(n) if n > 0) {}
                                helper_closed.notify_waiters();
                                return;
                            }
                            let _ = socket.shutdown().await;
                        }
                    }
                });
            }
        });
        Self { addr, commands, devices_tx, helper_closed, task }
    }
}

impl Drop for MockAdbServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn start_pc_with_adb(adb_addr: std::net::SocketAddr) -> TestDevice {
    init_logging();
    let dir = tempfile::tempdir().unwrap();
    let mut config = NodeConfig::new(dir.path(), info("pc-adb", DeviceKind::Desktop), "0.0.1-test");
    config.private_clip_lifetime = Duration::from_millis(300);
    config.lan_discovery = false;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    config.adb_server = Some(adb_addr);
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name: "pc-adb" }
}

#[tokio::test(flavor = "multi_thread")]
async fn elevated_starts_over_wireless_adb_without_opening_usb_tunnel() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::start("192.168.1.40:5555\tdevice\n", phone.node.device_id()).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let apk = "/data/app/~~a==/app.nectarlink-b==/base.apk".to_owned();
    let token = "0123456789abcdef0123456789abcdef".to_owned();
    let grants = vec!["pm grant app.nectarlink android.permission.WRITE_SECURE_SETTINGS".to_owned()];

    // Wait until the adb watcher has registered the wireless serial from track-devices.
    let deadline = tokio::time::Instant::now() + WAIT;
    let port = loop {
        match phone.node.elevated_usb_start(pc_id, apk.clone(), token.clone(), grants.clone()).await {
            Ok(port) => break port,
            Err(Error::Unsupported) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => panic!("unexpected result: {other:?}"),
        }
    };
    assert_eq!(port, 41234);

    let recorded = adb.commands.lock().unwrap().clone();
    assert!(recorded.iter().any(|c| c == "host:transport:192.168.1.40:5555"));
    assert!(recorded.iter().any(|c| c == &format!("shell:{}", grants[0])));
    assert!(recorded.iter().any(|c| c.contains("app_process /system/bin")));
    assert!(
        !recorded.iter().any(|c| c.contains(":forward:")),
        "wireless adb must not open USB forward: {recorded:?}"
    );

    // Removing the wireless adb device stops the held helper shell cleanly.
    let closed = adb.helper_closed.notified();
    adb.devices_tx.send(String::new()).unwrap();
    tokio::time::timeout(WAIT, closed).await.expect("helper shell closed after wireless adb disconnect");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn elevated_over_wireless_adb_is_refused_when_probe_names_another_device() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let other = device("other-phone", DeviceKind::Phone).await;
    let adb = MockAdbServer::start("192.168.1.40:5555\tdevice\n", other.node.device_id()).await;
    let mut pc = start_pc_with_adb(adb.addr).await;
    pair_qr(&mut pc, &mut phone).await;

    let apk = "/data/app/~~a==/app.nectarlink-b==/base.apk";
    let token = "0123456789abcdef0123456789abcdef";
    let grants = vec!["pm grant app.nectarlink android.permission.WRITE_SECURE_SETTINGS".to_owned()];

    let deadline = tokio::time::Instant::now() + WAIT;
    let recorded = loop {
        let res = phone
            .node
            .elevated_usb_start(pc.node.device_id(), apk.into(), token.into(), grants.clone())
            .await;
        assert!(matches!(res, Err(Error::Unsupported)), "{res:?}");
        let recorded = adb.commands.lock().unwrap().clone();
        if recorded.iter().any(|c| c.starts_with("shell:content query ")) {
            break recorded;
        }
        assert!(tokio::time::Instant::now() < deadline, "wireless adb probe never ran: {recorded:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    assert!(!recorded.iter().any(|c| c.starts_with("shell:pm grant")), "{recorded:?}");
    assert!(!recorded.iter().any(|c| c.contains("app_process")), "{recorded:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
    other.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spoofed_usb_hello_is_not_trusted_without_matching_quic_identity() {
    use nectarlink_core::{ConnectionPath, DeviceId};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn send_usb_hello(stream: &mut tokio::net::TcpStream, id: &DeviceId, name: &str) {
        let json = format!(r#"{{"v":1,"id":"{id}","name":"{name}"}}"#);
        let bytes = json.as_bytes();
        let mut header = [0u8; 6];
        header[..4].copy_from_slice(b"NLQU");
        header[4..6].copy_from_slice(&(bytes.len() as u16).to_be_bytes());
        stream.write_all(&header).await.unwrap();
        stream.write_all(bytes).await.unwrap();
        stream.flush().await.unwrap();
    }

    async fn read_usb_hello(stream: &mut tokio::net::TcpStream) {
        let mut header = [0u8; 6];
        stream.read_exact(&mut header).await.unwrap();
        assert_eq!(&header[..4], b"NLQU");
        let len = u16::from_be_bytes([header[4], header[5]]) as usize;
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload).await.unwrap();
    }

    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    assert!(matches!(
        phone.node.paired_devices().unwrap()[0].link,
        LinkState::Online { path: ConnectionPath::Lan, .. }
    ));

    // 1. Phone side: a local TCP client sends a spoofed UsbHello claiming the paired PC's
    //    DeviceId (and another claiming an unpaired DeviceId) without completing QUIC TLS.
    let usb_port = phone.node.usb_port().expect("phone USB TCP listener");
    let mut spoof_pc = tokio::net::TcpStream::connect(("127.0.0.1", usb_port)).await.unwrap();
    send_usb_hello(&mut spoof_pc, &pc_id, "Spoofed PC").await;
    read_usb_hello(&mut spoof_pc).await;

    let fake_id = DeviceId([0x42; 32]);
    let mut spoof_unpaired = tokio::net::TcpStream::connect(("127.0.0.1", usb_port)).await.unwrap();
    send_usb_hello(&mut spoof_unpaired, &fake_id, "Spoofed Unpaired").await;
    read_usb_hello(&mut spoof_unpaired).await;

    // 2. PC side: a local TCP listener replies to connect_usb_tunnel with a spoofed UsbHello
    //    claiming the paired phone's DeviceId, without forwarding QUIC traffic to the phone.
    let fake_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let fake_addr = fake_listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let (mut s, _) = fake_listener.accept().await.unwrap();
        read_usb_hello(&mut s).await;
        send_usb_hello(&mut s, &phone_id, "Spoofed Phone").await;
        // Holds the fake tunnel open while the PC looks at it.
        tokio::time::sleep(Duration::from_secs(2)).await;
    });
    let claimed = pc.node.connect_usb_tunnel(fake_addr, None).await.unwrap();
    assert_eq!(claimed, phone_id);

    // Nothing to wait on for a link that must not change: give it time to.
    tokio::time::sleep(Duration::from_millis(400)).await;

    // Neither side trusts the unauthenticated UsbHello: links stay on Lan and fake_id is not discovered.
    assert!(
        matches!(
            phone.node.paired_devices().unwrap()[0].link,
            LinkState::Online { path: ConnectionPath::Lan, .. }
        ),
        "phone session must remain on Lan when UsbHello is not backed by QUIC identity"
    );
    assert!(
        matches!(
            pc.node.paired_devices().unwrap()[0].link,
            LinkState::Online { path: ConnectionPath::Lan, .. }
        ),
        "pc session must remain on Lan when UsbHello is not backed by QUIC identity"
    );
    assert!(
        !phone.node.discovered_devices().iter().any(|d| d.id == fake_id),
        "unauthenticated UsbHello must not emit or record DiscoveredDevice"
    );

    server_task.abort();
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// `pc_active` quiets the phone's own notification sounds because the PC
/// shows them: where either side has notifications off, it doesn't (#384).
#[tokio::test]
async fn pc_active_needs_notifications_on_both_sides() {
    use nectarlink_core::{PhoneToggleValue, TOGGLES_READ, toggle_ids};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[TOGGLES_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let node = pc.node.clone();
    let send = || node.set_phone_toggle(phone_id, toggle_ids::PC_ACTIVE.into(), PhoneToggleValue::Bool(true));

    with_timeout("pc active", send()).await.unwrap();
    pc.node.set_device_toggle(phone_id, "notifications", false).unwrap();
    with_timeout("pc active, its notifications off", send()).await.unwrap();
    pc.node.set_device_toggle(phone_id, "notifications", true).unwrap();
    phone.node.set_device_toggle(pc_id, "notifications", false).unwrap();
    with_timeout("pc active, the phone's notifications off", send()).await.unwrap();

    let recorded = phone.platform.phone_toggles.lock().unwrap().clone();
    let pc_active = toggle_ids::PC_ACTIVE.to_owned();
    assert_eq!(
        recorded,
        vec![
            (pc_active.clone(), PhoneToggleValue::Bool(true)),
            (pc_active.clone(), PhoneToggleValue::Bool(false)),
            (pc_active, PhoneToggleValue::Bool(false)),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn report_parts_come_at_once_and_logs_only_when_shared() {
    use nectarlink_core::PeerLog;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Facts, checks and the rest come straight back, with no one asked.
    let part = with_timeout("facts", pc.node.diag_ask(phone_id, false, true)).await.unwrap();
    assert_eq!(part.log, PeerLog::NotAsked);
    assert_eq!(part.part.facts.app_version, "0.1.6");
    assert_eq!(part.part.facts.hardware, ["Google Pixel 9"]);
    assert_eq!(part.part.checks, [("battery_unrestricted".to_owned(), "off".to_owned())]);
    assert!(part.part.log.is_empty());
    assert!(!phone.node.diag_log_waiting(&pc_id));

    // Asking for the log asks the phone's user; nothing comes until they answer.
    let part = with_timeout("ask for the log", pc.node.diag_ask(phone_id, true, true)).await.unwrap();
    assert_eq!(part.log, PeerLog::Asking);
    wait_for(&mut phone, "the phone is asked", |e| match e {
        NodeEvent::DiagLogAsked { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.node.diag_log_waiting(&pc_id));

    // Asking again straight away doesn't ask the user a second time.
    let again = with_timeout("ask again", pc.node.diag_ask(phone_id, true, true)).await.unwrap();
    assert_eq!(again.log, PeerLog::Busy);

    // Not sharing sends no lines.
    with_timeout("decline", phone.node.diag_log_answer(pc_id, false)).await.unwrap();
    let lines = wait_for(&mut pc, "the answer", |e| match e {
        NodeEvent::DiagLog { device, nonce, lines } if *device == phone_id && *nonce == part.nonce => {
            Some(lines.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(lines, None);
    assert!(!phone.node.diag_log_waiting(&pc_id));

    // An answer with no request behind it does nothing.
    with_timeout("unasked", phone.node.diag_log_answer(pc_id, true)).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bluetooth_link_carries_light_messages_only() {
    use nectarlink_core::ConnectionPath;
    // The phone and PC are paired, then both come back on new ports with no
    // network discovery, so neither reaches the other any more. A Bluetooth
    // link, which each platform pipes into the core on loopback, carries the
    // session: a ring goes through, a phone storage listing doesn't.
    let mut pc = device("Desktop BT", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &["storage.read"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    // Each kept the other's addresses from the first session: forget them, so the
    // link is the only way the PC knows to reach the phone.
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    // Kept on the link: two nodes on one machine also reach each other
    // directly, and QUIC would otherwise move the session there before the
    // checks below run.
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT", DeviceKind::Desktop, &[]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel BT", DeviceKind::Phone, &["storage.read"]).await;
    assert!(
        pc.node.bluetooth_wanted().iter().any(|(id, name)| *id == phone_id && name == "Pixel BT"),
        "an offline paired phone is one Bluetooth would help"
    );

    // The app opens it from its own thread, outside the node's runtime (#654).
    let (first, again) = std::thread::scope(|s| {
        s.spawn(|| (phone.node.start_bluetooth_listener(), phone.node.start_bluetooth_listener()))
            .join()
            .expect("opening the listener off the runtime doesn't panic")
    });
    let port = first.expect("the Bluetooth listener is up");
    assert_eq!(again, Some(port), "it's opened once");
    let link: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into();
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");
    assert!(pc.node.bluetooth_wanted().is_empty(), "an online phone doesn't need a link");
    assert!(
        matches!(pc.node.connect_bluetooth(link).await, Err(Error::Denied)),
        "a second link to a connected phone is refused"
    );

    with_timeout("ring over Bluetooth", pc.node.ring(phone_id, true)).await.expect("a ring is light");
    let listed = with_timeout("list storage", pc.node.storage_list(phone_id, "")).await;
    assert!(
        matches!(listed, Err(Error::Unsupported)),
        "listing storage isn't sent over Bluetooth: {listed:?}"
    );
    // The PC's sound neither as a datagram nor queued on the control stream.
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let sound = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await;
    assert!(matches!(sound, Err(Error::Unsupported)), "the PC's sound isn't sent over Bluetooth: {sound:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn link_state_follows_path_migration_without_waiting_for_heartbeat() {
    use nectarlink_core::ConnectionPath;
    // Start pinned on a Bluetooth link, then unpin so QUIC moves the live
    // session onto the direct path between the two nodes. The cached link
    // state and LinkChanged event must follow right away instead of waiting
    // for the 7 s heartbeat.
    let mut pc = device("Desktop Migrate", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel Migrate", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }

    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop Migrate", DeviceKind::Desktop, &[]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel Migrate", DeviceKind::Phone, &[]).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let (pc_addrs, phone_addrs) = tokio::join!(pc.node.direct_addrs(), phone.node.direct_addrs());

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = SlowLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online over Bluetooth", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "starts pinned on Bluetooth");
    let connected_at = tokio::time::Instant::now();
    let epoch = pc.node.session_epoch(&phone_id).expect("session epoch");
    assert!(
        pc.node.paired_devices().unwrap().into_iter().any(|d| {
            d.id == phone_id && matches!(d.link, LinkState::Online { path: ConnectionPath::Bluetooth, .. })
        }),
        "paired_devices() starts on Bluetooth"
    );
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let blocked = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await;
    assert!(matches!(blocked, Err(Error::Unsupported)), "heavy traffic gated on Bluetooth: {blocked:?}");

    // Make the direct LAN addresses known, add latency to the Bluetooth pipe so
    // QUIC sees a clear RTT difference, and unpin both sides concurrently.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    pc.node.add_known_addrs(phone_id, &phone_addrs);
    phone.node.add_known_addrs(pc_id, &pc_addrs);
    link.set_delay(Duration::from_millis(80));
    tokio::join!(pc.node.unpin_first_path(), phone.node.unpin_first_path());
    with_timeout("nudge traffic after unpin", pc.node.ring(phone_id, true)).await.unwrap();

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            panic!(
                "timed out waiting for LinkChanged to Lan within 5 s; paired_devices link is {:?}, live path is {:?}",
                pc.node
                    .paired_devices()
                    .ok()
                    .and_then(|d| d.into_iter().find(|d| d.id == phone_id))
                    .map(|d| d.link),
                pc.node.link_test(phone_id, false).await.map(|t| t.path),
            );
        }
        let step = remaining.min(Duration::from_millis(500));
        match tokio::time::timeout(step, pc.events.recv()).await {
            Ok(Ok(NodeEvent::LinkChanged { device, link })) if device == phone_id => match link {
                LinkState::Online { path: ConnectionPath::Lan, .. } => break,
                // An initial heartbeat RTT update before migration completes is fine.
                LinkState::Online { path: ConnectionPath::Bluetooth, .. } => {}
                other => panic!("unexpected link state during path migration: {other:?}"),
            },
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(e)) => panic!("event stream ended: {e}"),
            Err(_) => {
                // Keep light traffic flowing so iroh updates path RTTs and
                // re-evaluates path selection once the direct path is open.
                let _ = tokio::time::timeout(Duration::from_millis(500), pc.node.ring(phone_id, true)).await;
            }
        }
    }
    let elapsed = connected_at.elapsed();
    assert!(
        elapsed < Duration::from_secs(6),
        "LinkChanged to Lan took {elapsed:?}, expected well under the 7 s heartbeat"
    );

    assert_eq!(
        pc.node.session_epoch(&phone_id),
        Some(epoch),
        "migrated in place on the same session without reconnecting"
    );
    assert!(
        pc.node.paired_devices().unwrap().into_iter().any(|d| {
            d.id == phone_id && matches!(d.link, LinkState::Online { path: ConnectionPath::Lan, .. })
        }),
        "paired_devices() updated to Lan"
    );
    let allowed = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await;
    assert!(allowed.is_ok(), "heavy traffic allowed after moving to Lan: {allowed:?}");

    // Ending the session must not emit a trailing Online LinkChanged after Offline.
    link.set_delay(Duration::ZERO);
    phone.node.shutdown().await;
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let quiet_until = tokio::time::Instant::now() + Duration::from_millis(300);
    loop {
        let remaining = quiet_until.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, pc.events.recv()).await {
            Ok(Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } }))
                if device == phone_id =>
            {
                panic!("received LinkChanged Online ({path:?}) after the session ended")
            }
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(_)) | Err(_) => break,
        }
    }

    pc.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bluetooth_link_isnt_wanted_while_only_the_cable_is() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone.node.shutdown().await;
    eventually("the offline phone is one Bluetooth would help", || {
        pc.node.bluetooth_wanted().iter().any(|(id, _)| *id == phone_id)
    })
    .await;
    pc.node.set_usb_only(true);
    assert!(pc.node.bluetooth_wanted().is_empty(), "only the cable is allowed");
    pc.node.shutdown().await;
}

/// A loopback relay standing in for the platform's Bluetooth pipe, which can
/// hold what it passes on for a while, as a slow link does (an idle one wakes
/// slowly, and an answer waits behind what's already on its way).
struct SlowLink {
    addr: SocketAddr,
    delay_ms: Arc<std::sync::atomic::AtomicU64>,
}

impl SlowLink {
    async fn to(target: SocketAddr) -> SlowLink {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let delay_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let delay = delay_ms.clone();
        tokio::spawn(async move {
            let Ok((inbound, _)) = listener.accept().await else { return };
            let Ok(outbound) = tokio::net::TcpStream::connect(target).await else { return };
            let _ = (inbound.set_nodelay(true), outbound.set_nodelay(true));
            let (in_read, in_write) = inbound.into_split();
            let (out_read, out_write) = outbound.into_split();
            tokio::spawn(Self::carry(in_read, out_write, delay.clone()));
            Self::carry(out_read, in_write, delay).await;
        });
        SlowLink { addr, delay_ms }
    }

    fn set_delay(&self, delay: Duration) {
        self.delay_ms.store(delay.as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    }

    /// Passes bytes on in order, each batch held for the delay set when it came.
    async fn carry(
        mut from: tokio::net::tcp::OwnedReadHalf,
        mut to: tokio::net::tcp::OwnedWriteHalf,
        delay_ms: Arc<std::sync::atomic::AtomicU64>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(tokio::time::Instant, Vec<u8>)>();
        let writer = tokio::spawn(async move {
            while let Some((due, bytes)) = rx.recv().await {
                tokio::time::sleep_until(due).await;
                if to.write_all(&bytes).await.is_err() {
                    return;
                }
            }
        });
        let mut buf = vec![0u8; 64 * 1024];
        while let Ok(n) = from.read(&mut buf).await {
            if n == 0 {
                break;
            }
            let held = Duration::from_millis(delay_ms.load(std::sync::atomic::Ordering::Relaxed));
            if tx.send((tokio::time::Instant::now() + held, buf[..n].to_vec())).is_err() {
                break;
            }
        }
        drop(tx);
        let _ = writer.await;
    }
}

/// A loopback relay standing in for the platform's Bluetooth pipe that can be
/// cut, as when the phone walks out of Bluetooth range.
struct CutLink {
    addr: SocketAddr,
    cut: Arc<tokio::sync::Notify>,
}

impl CutLink {
    async fn to(target: SocketAddr) -> CutLink {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cut = Arc::new(tokio::sync::Notify::new());
        let cut_rx = cut.clone();
        tokio::spawn(async move {
            let Ok((mut inbound, _)) = listener.accept().await else { return };
            let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await else { return };
            let _ = (inbound.set_nodelay(true), outbound.set_nodelay(true));
            tokio::select! {
                _ = cut_rx.notified() => {}
                _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound) => {}
            }
        });
        CutLink { addr, cut }
    }

    /// Drops both sockets: each side's tunnel ends.
    fn cut(&self) {
        self.cut.notify_one();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_bluetooth_link_ends_the_session_instead_of_calling_it_the_lan() {
    use nectarlink_core::ConnectionPath;
    // The session runs only over a Bluetooth link. When the link goes, the
    // session on it is closed at once; it used to be reported online over the
    // LAN on the dead tunnel until the heartbeat gave up.
    let mut pc = start_usb_device("Desktop BT", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT", DeviceKind::Desktop, &[]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel BT", DeviceKind::Phone, &[]).await;

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = CutLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");

    link.cut();
    // Well under the heartbeat's timeout, so only closing the session gets here.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, pc.events.recv()).await {
            Err(_) => panic!("the session on the dropped link stayed up"),
            Ok(Ok(NodeEvent::LinkChanged { device, link })) if device == phone_id => match link {
                LinkState::Offline { .. } | LinkState::Connecting => break,
                // A round trip measured just before the cut.
                LinkState::Online { path: ConnectionPath::Bluetooth, .. } => {}
                LinkState::Online { path, .. } => {
                    panic!("the phone was reported online over {path:?} on a dropped link")
                }
            },
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(e)) => panic!("event stream ended: {e}"),
        }
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cable_plugged_in_under_a_bluetooth_link_moves_the_session_onto_it() {
    use nectarlink_core::ConnectionPath;
    // The session runs only over a Bluetooth link, then a USB tunnel opens.
    // The Bluetooth link closes for the cable, so the session on it is closed
    // at once and reconnects over the cable; it used to stay on the dead link,
    // reported online over USB, until the heartbeat gave up.
    let mut pc = start_usb_device("Desktop BT USB", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel BT USB", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT USB", DeviceKind::Desktop, &[]).await;
    let phone = start_usb_node(phone_dir, "Pixel BT USB", DeviceKind::Phone, Some(0), &[], true).await;

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = CutLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");

    assert_eq!(usb_tunnel_from_adb(&pc, &phone).await, phone_id);
    // Well under the heartbeat's timeout, so only closing the session gets here.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, pc.events.recv()).await {
            Err(_) => panic!("the session on the replaced Bluetooth link stayed up"),
            Ok(Ok(NodeEvent::LinkChanged {
                device,
                link: LinkState::Offline { .. } | LinkState::Connecting,
            })) if device == phone_id => {
                break;
            }
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(e)) => panic!("event stream ended: {e}"),
        }
    }
    let path = wait_for(&mut pc, "the phone back online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Usb, "the new session runs over the cable");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unplugging_usb_while_on_lan_keeps_the_session_and_returns_to_lan() {
    use nectarlink_core::ConnectionPath;
    // A session already running over the LAN gets a USB tunnel plugged in and
    // then unplugged: on_usb_tunnel_disconnected must keep the live session
    // across network_change() and refresh the published path back to Lan.
    let mut pc = start_usb_device("Desktop USB LAN", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel USB LAN", DeviceKind::Phone, Some(0), &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let pc_epoch = pc.node.session_epoch(&phone_id).expect("pc session");
    let phone_epoch = phone.node.session_epoch(&pc_id).expect("phone session");

    let nonce = usb_nonce();
    assert_eq!(
        phone.node.allow_usb_pairing(&pc_id.to_string(), &nonce),
        Some(phone_id.to_string()),
        "the probe names the phone"
    );
    let usb_port = phone.node.usb_port().expect("phone bound its USB listener");
    let cable = CutLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into()).await;
    let connected =
        with_timeout("connect USB tunnel", pc.node.connect_usb_tunnel(cable.addr, Some(&nonce))).await;
    assert_eq!(connected.unwrap(), phone_id);

    wait_for(&mut pc, "pc online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch));
    assert_eq!(phone.node.session_epoch(&pc_id), Some(phone_epoch));

    cable.cut();
    for (dev, peer, side) in [(&mut pc, phone_id, "pc"), (&mut phone, pc_id, "phone")] {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, dev.events.recv()).await {
                Ok(Ok(NodeEvent::LinkChanged { device, link })) if device == peer => match link {
                    LinkState::Online { path: ConnectionPath::Lan, .. } => break,
                    LinkState::Online { path: ConnectionPath::Usb, .. } => {}
                    other => panic!("{side} dropped or hit unexpected link state on USB unplug: {other:?}"),
                },
                Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(e)) => panic!("{side}: event stream ended: {e}"),
                Err(_) => panic!("{side}: timed out waiting for LinkChanged back to Lan after USB unplug"),
            }
        }
    }

    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch), "pc session survived USB unplug");
    assert_eq!(phone.node.session_epoch(&pc_id), Some(phone_epoch), "phone session survived USB unplug");
    assert!(
        pc.node.paired_devices().unwrap().into_iter().any(|d| {
            d.id == phone_id && matches!(d.link, LinkState::Online { path: ConnectionPath::Lan, .. })
        }),
        "pc paired_devices() returned to Lan"
    );
    with_timeout("ring after USB unplug", pc.node.ring(phone_id, true)).await.expect("session still works");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quick_settings_work_over_bluetooth_and_a_network_change_keeps_the_link() {
    use nectarlink_core::{
        ConnectionPath, PhoneToggleValue, PhoneToggles, TOGGLES_FLASHLIGHT, TOGGLES_READ, TOGGLES_SHOW,
        ringer_modes, toggle_ids,
    };
    // The phone reaches the PC only over Bluetooth (#1220): the flashlight
    // goes on from the PC, and the link stays up through a network change on
    // either side while its round trip is longer than a quick ping waits.
    let toggles = PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: Some(false),
        volume: 50,
        brightness: 50,
        wifi: false,
        bluetooth: true,
        location: None,
    };
    let phone_offers = [TOGGLES_READ, TOGGLES_FLASHLIGHT];
    let mut pc = start_usb_device("Desktop BT", DeviceKind::Desktop, None, &[TOGGLES_SHOW]).await;
    let mut phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &phone_offers).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    // Kept on the link: two nodes on one machine also reach each other
    // directly, and QUIC would move the session there within seconds.
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT", DeviceKind::Desktop, &[TOGGLES_SHOW]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel BT", DeviceKind::Phone, &phone_offers).await;
    phone.node.toggles_changed(toggles).await.unwrap();

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = SlowLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");

    with_timeout(
        "flashlight on over Bluetooth",
        pc.node.set_phone_toggle(phone_id, toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(true)),
    )
    .await
    .expect("quick settings go over Bluetooth");
    assert!(
        phone
            .platform
            .phone_toggles
            .lock()
            .unwrap()
            .contains(&(toggle_ids::FLASHLIGHT.to_owned(), PhoneToggleValue::Bool(true))),
        "the phone switched its flashlight on"
    );

    // Still on the link, so the network change below meets a Bluetooth session
    // (#1220's case). The link state is refreshed only with the round trip, so
    // ask the session.
    let before = with_timeout("the path in use", pc.node.link_test(phone_id, false)).await.map(|t| t.path);
    assert!(
        matches!(before, Ok(ConnectionPath::Bluetooth)),
        "still on the link before the network change: {before:?}"
    );

    // Each way takes longer now than the 2 s ping after a network change waited.
    link.set_delay(Duration::from_millis(1200));
    // One side at a time, the phone first, as a phone with no network runs the
    // check by itself (#1220): two probes at once would each hear the other's
    // ping in time and keep the link up even without the exemption.
    for (side, node) in [("phone", &phone.node), ("PC", &pc.node)] {
        node.network_changed().await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, pc.events.recv()).await {
                Err(_) => break,
                Ok(Ok(NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }))
                    if device == phone_id =>
                {
                    panic!("a network change on the {side} closed the Bluetooth link")
                }
                Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(e)) => panic!("event stream ended: {e}"),
            }
        }
    }
    with_timeout(
        "flashlight off over a slow link",
        pc.node.set_phone_toggle(phone_id, toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(false)),
    )
    .await
    .expect("an action waits for a slow link");
    assert!(
        matches!(
            with_timeout("list storage", phone.node.storage_list(pc.node.device_id(), "")).await,
            Err(Error::Unsupported)
        ),
        "what needs a stream is refused, and the link stays"
    );
    link.set_delay(Duration::ZERO);
    with_timeout("ring over Bluetooth", pc.node.ring(phone_id, true)).await.expect("still connected");
    let after = with_timeout("the path in use", pc.node.link_test(phone_id, false)).await.map(|t| t.path);
    assert!(
        matches!(after, Ok(ConnectionPath::Bluetooth)),
        "on the link through the network change: {after:?}"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bluetooth_link_from_an_unpaired_pc_goes_nowhere() {
    let pc = start_usb_device("Desktop BT", DeviceKind::Desktop, None, &[]).await;
    let phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &[]).await;
    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into();
    assert!(matches!(pc.node.connect_bluetooth(link).await, Err(Error::NotPaired | Error::Network(_))));
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Waits up to 10 s for `check` to hold.
async fn until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

/// The PC's Bluetooth beacon: only while a paired phone asks for it, in a form
/// only paired phones recognise, and with a new secret once a phone is removed.
#[tokio::test(flavor = "multi_thread")]
async fn the_beacon_is_for_paired_phones_that_ask_for_it() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut quiet = device_with("Quiet", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut quiet).await;
    let pc_id = pc.node.device_id();
    let quiet_id = quiet.node.device_id();

    // This phone takes the secret but doesn't ask for the beacon: none.
    until("the quiet phone's secret", || !quiet.node.peer_beacon_frames(pc_id).is_empty()).await;
    assert_eq!(pc.node.beacon_frame(), None);

    let mut waker = device_with("Waker", DeviceKind::Phone, &[nectarlink_core::beacon::WAKE]).await;
    pair_qr(&mut pc, &mut waker).await;
    let waker_id = waker.node.device_id();
    until("the PC knows the phone wants it", || pc.node.peer_offers(waker_id, nectarlink_core::beacon::WAKE))
        .await;
    let frame = pc.node.beacon_frame().expect("a phone asks for it");
    assert_eq!(&frame[..5], nectarlink_core::beacon::MAGIC);
    // Nothing of the PC's device ID is in it.
    assert!(!frame.windows(4).any(|w| pc_id.as_bytes().windows(4).any(|id| id == w)));
    // Both phones recognise it.
    until("the waker's secret", || waker.node.peer_beacon_frames(pc_id).contains(&frame)).await;
    assert!(quiet.node.peer_beacon_frames(pc_id).contains(&frame));

    // The quiet phone is removed: a new secret, which only the waker gets.
    with_timeout("unpair", pc.node.unpair(quiet_id)).await.unwrap();
    let renewed = pc.node.beacon_frame().expect("the waker still asks for it");
    assert_ne!(renewed, frame);
    until("the waker's new secret", || waker.node.peer_beacon_frames(pc_id).contains(&renewed)).await;
    until("the removed phone forgets", || quiet.node.peer_beacon_frames(pc_id).is_empty()).await;

    // With the last phone that asked removed, it stops.
    with_timeout("unpair", pc.node.unpair(waker_id)).await.unwrap();
    assert_eq!(pc.node.beacon_frame(), None);
}

/// What the phone allows a PC reaches the PC (`hello.update.allows`), its
/// matrix says what's waiting on the phone, and the PC can ask the phone to
/// show where to allow it (`perm.ask`).
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_sees_what_the_phone_allows_and_can_ask_for_it() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &["storage.mount"]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &["storage.read", "storage.write", "perm.ask"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC shows the phone in File Explorer; the phone hasn't allowed it (off by default).
    pc.node.set_device_toggle(phone_id, "storage", true).unwrap();
    let waiting = |m: &nectarlink_core::CapabilityMatrix| {
        m.state("files.storage")
            == Some(FeatureState::Locked {
                upgrade: Upgrade { action: UpgradeAction::AllowOnPhone("storage"), effort: Effort::Instant },
            })
    };
    if !waiting(&pc.node.capabilities(phone_id).unwrap()) {
        wait_for(&mut pc, "waiting on the phone", |e| match e {
            NodeEvent::Capabilities(m) if m.device == phone_id && waiting(m) => Some(()),
            _ => None,
        })
        .await;
    }
    let perms = pc.node.peer_permissions(phone_id).unwrap();
    assert!(perms.can_ask);
    assert!(perms.allows.as_ref().is_some_and(|a| !a.contains("storage") && a.contains("clipboard")));

    // The PC asks; the phone hears it.
    with_timeout("ask", pc.node.ask_peer(phone_id, "allow:storage")).await.expect("ask is sent");
    let what = wait_for(&mut phone, "the ask", |e| match e {
        NodeEvent::PermissionAsked { device, what } if *device == pc_id => Some(what.clone()),
        _ => None,
    })
    .await;
    assert_eq!(what, "allow:storage");
    assert!(pc.node.ask_peer(phone_id, "allow:../x").await.is_err(), "malformed asks aren't sent");

    // The phone allows it: the PC's matrix follows.
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    wait_for(&mut pc, "allowed", |e| match e {
        NodeEvent::Capabilities(m) if m.device == phone_id => {
            (m.state("files.storage") == Some(FeatureState::Available)).then_some(())
        }
        _ => None,
    })
    .await;

    // A switch behind one that's already off changes nothing in the matrix,
    // but the matrix goes out again, so the PC's Settings shows it.
    for toggle in ["clipboard", "clipboard_receive"] {
        phone.node.set_device_toggle(pc_id, toggle, false).unwrap();
        loop {
            wait_for(&mut pc, toggle, |e| match e {
                NodeEvent::Capabilities(m) if m.device == phone_id => Some(()),
                _ => None,
            })
            .await;
            let allows = pc.node.peer_permissions(phone_id).unwrap().allows.unwrap_or_default();
            if !allows.contains(toggle) {
                break;
            }
        }
    }

    // A phone that doesn't offer perm.ask isn't asked.
    assert!(matches!(phone.node.ask_peer(pc_id, "power").await, Err(Error::Unsupported)));
}

// ---- Proximity awareness (#862) ----

/// The phone's verdict for `pc_id` as the PC hears it, the first matching `pick`.
async fn pc_hears_proximity(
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

/// Waits until the phone has `pc`'s beacon secret, and gives the frame the
/// PC broadcasts now.
async fn beacon_frame_heard(phone: &TestDevice, pc: &TestDevice) -> Vec<u8> {
    let pc_id = pc.node.device_id();
    for _ in 0..200 {
        let frames = phone.node.peer_beacon_frames(pc_id);
        if frames.len() == 3 {
            return frames[1].to_vec();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the phone never got the PC's beacon secret");
}

fn notify_while_near() -> nectarlink_core::ProximitySettings {
    nectarlink_core::ProximitySettings { notify: true, ..Default::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_are_held_while_the_phone_is_away_and_the_holds_compose() {
    use nectarlink_core::{ProximityReason, ProximityState};
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;
    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", false)]).await;
    wait_for(&mut pc, "first snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            Some(())
        }
        _ => None,
    })
    .await;
    let frame = beacon_frame_heard(&phone, &pc).await;

    // On, in the same room, and nothing heard yet: away, held.
    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    let view = pc_hears_proximity(&mut pc, phone_id, "held", |v| v.notifications_held()).await;
    assert_eq!((view.state, view.reason), (ProximityState::Away, Some(ProximityReason::NotHeard)));
    assert!(view.gates.notify && !view.gates.control);

    phone.node.notification_posted(note("b", "com.chat", "Alex", false)).await;
    // The PC's own hold, on and off: its catch-up asks the phone, which is
    // still holding for being away, so nothing comes.
    pc.node.hold_notifications(true).await;
    pc.node.hold_notifications(false).await;
    let quiet = tokio::time::timeout(Duration::from_millis(1500), async {
        loop {
            match pc.events.recv().await {
                Ok(
                    NodeEvent::NotificationPosted { device, .. }
                    | NodeEvent::NotificationsReset { device, .. },
                ) if device == phone_id => {
                    return;
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("events ended: {e}"),
            }
        }
    })
    .await;
    assert!(quiet.is_err(), "notifications reached the PC while the phone was away");

    // The beacon heard strongly: near, released, one snapshot with both.
    assert_eq!(phone.node.proximity_heard(&frame, -60), Some(pc_id));
    assert_eq!(phone.node.proximity_heard(b"NCTR\x02somebody", -40), None, "another PC's beacon");
    wait_for(&mut pc, "catch-up", |e| match e {
        NodeEvent::NotificationPosted { device, .. } if *device == phone_id => {
            panic!("a notification came through as a pop-up rather than the catch-up")
        }
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(())
        }
        _ => None,
    })
    .await;
    let view = pc_hears_proximity(&mut pc, phone_id, "near", |v| v.state == ProximityState::Near).await;
    assert_eq!(view.reason, Some(ProximityReason::Ble));
    assert!(!view.notifications_held());

    // Near, but the PC holds (locked): still nothing, until it lets go.
    pc.node.hold_notifications(true).await;
    with_timeout("ping", pc.node.run_notification_action(phone_id, "a".into(), "1".into(), None)).await.ok();
    phone.node.notification_posted(note("c", "com.chat", "Kim", false)).await;
    pc.node.hold_notifications(false).await;
    wait_for(&mut pc, "catch-up after the PC's hold", |e| match e {
        NodeEvent::NotificationPosted { device, .. } if *device == phone_id => panic!("posted while held"),
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 3 => {
            Some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_says_why_it_cant_tell_and_the_pc_says_its_beacon_state() {
    use nectarlink_core::{PcBeacon, ProximityLevel, ProximityReason, ProximityState};
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    pc.node.set_beacon_state(PcBeacon::CantAdvertise).await;
    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    // The PC's word can reach the phone before the limit is on, and the phone
    // then reports "can't tell" once without listening; wait for the view
    // judged with the limit on, which listens.
    let view = wait_for(&mut phone, "can't tell", |e| match e {
        NodeEvent::Proximity { device, view: Some(v) }
            if *device == pc_id && v.state == ProximityState::Unknown && v.gates.notify =>
        {
            Some(v.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(view.reason, Some(ProximityReason::PcNoBeacon));
    assert_eq!(view.pc_beacon, Some(PcBeacon::CantAdvertise));
    assert!(view.scanning, "it still listens, in case the PC's word is out of date");
    // The first "can't tell" can predate the limit being switched on. Listen
    // for the one that carries it, the way the phone's own view above does.
    let seen = pc_hears_proximity(&mut pc, phone_id, "unknown", |v| {
        v.state == ProximityState::Unknown && v.gates.notify
    })
    .await;
    assert_eq!(seen.reason, Some(ProximityReason::PcNoBeacon));
    assert!(seen.notifications_held(), "can't tell counts as away");

    // Bluetooth off on the phone.
    pc.node.set_beacon_state(PcBeacon::Broadcasting).await;
    phone.node.set_proximity_radio(nectarlink_core::ProximityRadio::Off);
    pc_hears_proximity(&mut pc, phone_id, "bt off", |v| v.reason == Some(ProximityReason::BtOff)).await;

    // "I'm at <PC>".
    phone.node.set_proximity_override(pc_id, true);
    let seen = pc_hears_proximity(&mut pc, phone_id, "override", |v| v.state == ProximityState::Near).await;
    assert_eq!(seen.reason, Some(ProximityReason::Override));
    let own = phone.node.proximity(pc_id).unwrap();
    assert!(own.override_until_ms.is_some());
    phone.node.set_proximity_override(pc_id, false);
    pc_hears_proximity(&mut pc, phone_id, "override ended", |v| v.state != ProximityState::Near).await;

    // On the same network: no Bluetooth needed, so nothing to listen for.
    let network =
        nectarlink_core::ProximitySettings { level: ProximityLevel::Network, ..notify_while_near() };
    phone.node.set_proximity_settings(pc_id, network).unwrap();
    let seen = pc_hears_proximity(&mut pc, phone_id, "network", |v| v.state == ProximityState::Near).await;
    assert_eq!((seen.level, seen.reason), (ProximityLevel::Network, Some(ProximityReason::Network)));
    assert!(phone.node.proximity_scan_targets().is_empty());

    // "Ask on phone" from the PC's read-only row.
    assert!(pc.node.can_ask_proximity_on_phone(phone_id));
    assert!(pc.node.ask_proximity_on_phone(phone_id).await);
    wait_for(&mut phone, "asked on the phone", |e| match e {
        NodeEvent::ProximityAsked { pc } if *pc == pc_id => Some(()),
        _ => None,
    })
    .await;
    // Only a PC asks.
    assert!(!phone.node.ask_proximity_on_phone(pc_id).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_broadcasts_for_a_local_phone_judging_by_its_beacon_only() {
    use nectarlink_core::ProximityLevel;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert_eq!(pc.node.beacon_frame(), None, "a new phone that doesn't ask to wake by it");

    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "a limit on", |v| v.gates.notify).await;
    assert!(pc.node.beacon_frame().is_some(), "the phone listens for it");
    // The PC's beacon secret reaches the phone in a message of its own.
    until("the phone has the PC's beacon secret", || !phone.node.proximity_scan_targets().is_empty()).await;
    let targets = phone.node.proximity_scan_targets();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].pc, pc_id);
    assert_eq!(targets[0].frames.len(), 3);
    assert!(targets[0].uuids.is_empty(), "this PC broadcasts manufacturer data");
    assert!(pc.node.beacon_uuid().is_some(), "the phone recognises the UUID form a Mac would send too");

    let network =
        nectarlink_core::ProximitySettings { level: ProximityLevel::Network, ..notify_while_near() };
    phone.node.set_proximity_settings(pc_id, network).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "network", |v| v.level == ProximityLevel::Network).await;
    assert_eq!(pc.node.beacon_frame(), None, "the network level needs no beacon");

    phone.node.set_proximity_settings(pc_id, nectarlink_core::ProximitySettings::default()).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "all off", |v| !v.gates.notify).await;
    assert_eq!(pc.node.beacon_frame(), None, "no limit on");

    // A PC with a "moves away" rule asks the phone to judge anyway.
    pc.node.set_proximity_watch(true, None).await;
    for _ in 0..200 {
        if pc.node.beacon_frame().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(pc.node.beacon_frame().is_some());
    for _ in 0..200 {
        if !phone.node.proximity_scan_targets().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(phone.node.proximity_scan_targets().len(), 1, "the phone listens for the PC that asked");

    phone.node.shutdown().await;
    wait_for(&mut pc, "the phone gone", |e| match e {
        NodeEvent::Proximity { device, view: None } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(pc.node.beacon_frame(), None, "not for a phone that's gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn mirroring_needs_the_phone_near_and_stops_when_it_moves_away() {
    use nectarlink_core::{ProximityLevel, ProximitySettings};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let options = nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
    };

    let control_room = ProximitySettings { control: true, ..Default::default() };
    phone.node.set_proximity_settings(pc_id, control_room).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "control limit", |v| v.gates.control).await;
    let refused = with_timeout("refused", pc.node.mirror_start(phone_id, options.clone())).await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    // Find my phone always works.
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring while away");
    with_timeout("ring off", pc.node.ring(phone_id, false)).await.expect("ring off");
    assert_eq!(*phone.platform.rings.lock().unwrap(), vec![true, false]);

    // Near (same network): it starts.
    let control_network = ProximitySettings { level: ProximityLevel::Network, ..control_room };
    phone.node.set_proximity_settings(pc_id, control_network).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "near", |v| v.state == nectarlink_core::ProximityState::Near).await;
    with_timeout("start", pc.node.mirror_start(phone_id, options)).await.expect("starts while near");

    // Away again: the phone says why by code, then stops with no reason
    // text, and the PC's "moves away" rules run for a confirmed move.
    phone.node.set_proximity_settings(pc_id, control_room).unwrap();
    let (mut notice, mut stopped, mut walked) = (None, false, None);
    wait_for(&mut pc, "notice, stop and move", |e| {
        match e {
            NodeEvent::MirrorEnded { .. } => panic!("a stop reason was sent"),
            NodeEvent::MirrorNotice { device, session: 0, code } if *device == phone_id => {
                notice = Some(code.clone());
            }
            NodeEvent::Mirroring { device, session: 0, on: false } if *device == phone_id => stopped = true,
            NodeEvent::PhoneWalked { device, away } if *device == phone_id => walked = Some(*away),
            _ => {}
        }
        (notice.is_some() && stopped && walked.is_some()).then_some(())
    })
    .await;
    assert_eq!(notice.as_deref(), Some(nectarlink_core::proximity::NOTICE_PHONE_AWAY));
    assert_eq!(walked, Some(true), "moved away");
}

/// PC sound goes to the phone as PCM over the session, unchanged: the rate,
/// the channels and every byte (moved from scale_tests.rs, #1053).
#[tokio::test(flavor = "multi_thread")]
async fn pc_audio_pcm_arrives_intact() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let pcm: Vec<u8> = (0..1920).map(|i| (i % 251) as u8).collect();
    pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm.clone()).await.expect("send PCM");
    let (from, rate, channels, got) = wait_for(&mut phone, "PCM frame", |e| match e {
        NodeEvent::PcAudioFrame { device, sample_rate, channels, pcm } => {
            Some((*device, *sample_rate, *channels, pcm.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!((from, rate, channels), (pc_id, 48_000, 2));
    assert_eq!(got, pcm);
}

/// The PC's screen magnifier from the phone: only to a PC that offers it,
/// under the same remote input toggle, and a PC that can't zoom right now
/// says so (unsupported) rather than doing nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_magnifier_steps_reach_a_pc_that_offers_it_and_one_that_cannot_says_so() {
    use nectarlink_core::{INPUT_INJECT, INPUT_MAGNIFIER, MagnifyAction, RemoteInput};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[INPUT_INJECT]).await;
    let mut phone = device("Galaxy", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    let zoom_in = RemoteInput::Magnify { action: MagnifyAction::In };

    // A PC from before it (input, but no magnifier): the phone doesn't send it.
    assert!(matches!(phone.node.remote_input(pc_id, zoom_in.clone()).await, Err(Error::Unsupported)));
    assert_ne!(
        phone.node.capabilities(pc_id).unwrap().state("input.magnifier"),
        Some(FeatureState::Available)
    );

    pc.node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), INPUT_INJECT.into(), INPUT_MAGNIFIER.into()],
        )
        .await;
    wait_for(&mut phone, "the magnifier offered", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("input.magnifier") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    for action in [MagnifyAction::In, MagnifyAction::Out, MagnifyAction::Off] {
        with_timeout("magnify", phone.node.remote_input(pc_id, RemoteInput::Magnify { action }))
            .await
            .unwrap();
    }
    assert_eq!(
        *pc.platform.remote_inputs.lock().unwrap(),
        [MagnifyAction::In, MagnifyAction::Out, MagnifyAction::Off]
            .map(|action| RemoteInput::Magnify { action })
    );

    // Can't zoom right now: unsupported, not silence.
    pc.platform.magnifier_unavailable.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(matches!(phone.node.remote_input(pc_id, zoom_in.clone()).await, Err(Error::Unsupported)));

    // Remote input turned off for the phone: refused like any other input.
    pc.platform.magnifier_unavailable.store(false, std::sync::atomic::Ordering::SeqCst);
    pc.node.set_device_toggle(phone_id, "remote_input", false).unwrap();
    assert!(matches!(phone.node.remote_input(pc_id, zoom_in).await, Err(Error::Denied)));
    assert_eq!(pc.platform.remote_inputs.lock().unwrap().len(), 3);
}

/// Only PCs that can render a quiet ring receive it, including on connect.
#[tokio::test(flavor = "multi_thread")]
async fn a_silenced_ring_reaches_capable_pcs_and_one_that_connects_later() {
    use nectarlink_core::{CallCommand, CallState};
    let caps = [nectarlink_core::CALLS_SHOW, nectarlink_core::CALLS_SILENCED];
    let mut desk = device_with("Desktop", DeviceKind::Desktop, &caps).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &caps).await;
    let mut legacy = device_with("Older PC", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Galaxy",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL],
    )
    .await;
    pair_qr(&mut desk, &mut phone).await;
    pair_qr(&mut legacy, &mut phone).await;
    let phone_id = phone.node.device_id();
    let ringing = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: Some("+15550100".into()),
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: Some(false),
        silenced: false,
    };
    fn call_of(phone: nectarlink_core::DeviceId) -> impl FnMut(&NodeEvent) -> Option<CallState> {
        move |e| match e {
            NodeEvent::Call { device, call } if *device == phone => Some(call.clone()),
            _ => None,
        }
    }
    phone.node.call_changed(ringing.clone()).await.unwrap();
    assert!(!wait_for(&mut desk, "ringing", call_of(phone_id)).await.silenced);
    assert!(!wait_for(&mut legacy, "ringing", call_of(phone_id)).await.silenced);

    // The PC's Silence reaches the phone; the phone says its ringer stopped.
    with_timeout("silence", desk.node.call_command(phone_id, "c1".into(), CallCommand::Silence))
        .await
        .unwrap();
    assert_eq!(*phone.platform.calls.lock().unwrap(), [("c1".to_owned(), CallCommand::Silence)]);
    let silenced = CallState { silenced: true, ..ringing.clone() };
    phone.node.call_changed(silenced.clone()).await.unwrap();
    // (The ringing call sent as the session started may arrive in between.)
    let seen = wait_for(&mut desk, "silenced", |e| call_of(phone_id)(e).filter(|c| c.silenced)).await;
    assert_eq!(seen, silenced, "still ringing for the caller, with the ring silenced");

    // A PC that connects now hears the call silenced, and can still answer it.
    pair_qr(&mut laptop, &mut phone).await;
    let seen = wait_for(&mut laptop, "the silenced call", call_of(phone_id)).await;
    assert!(seen.silenced && seen.state == "ringing");
    with_timeout("answer", laptop.node.call_command(phone_id, "c1".into(), CallCommand::Answer))
        .await
        .unwrap();
    // Use the next ordered state as a barrier instead of waiting for a timeout.
    phone.node.call_changed(CallState { state: "active".into(), ..ringing }).await.unwrap();
    wait_for(&mut legacy, "active without another ring", |e| {
        let call = call_of(phone_id)(e)?;
        assert!(!call.silenced);
        (call.state == "active").then_some(())
    })
    .await;
}

/// Bytes on the control stream between `a` and `peer` so far, both ways.
fn link_bytes(a: &TestDevice, peer: nectarlink_core::DeviceId) -> u64 {
    a.node.link_traffic(&peer).iter().map(|k| k.sent_bytes + k.received_bytes).sum()
}

/// With a phone and two PCs all connected and everything shared (notifications
/// with pictures, players with artwork both ways, quick settings, the
/// wallpaper), nothing streams once they've caught up: a reported steady
/// ~600 kbps at idle stopped the moment one of three devices disconnected.
#[tokio::test(flavor = "multi_thread")]
async fn three_devices_at_rest_send_next_to_nothing() {
    use nectarlink_core::{PhoneToggles, Wallpaper, ringer_modes, wallpaper};
    fn jpeg(fill: u8) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x03, 0x0C, 0x01, 0x68, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(60_000, fill);
        bytes
    }
    let pc_caps = ["media.remote", nectarlink_core::TOGGLES_SHOW, "pc.links"];
    let mut desktop = device_with("Desktop", DeviceKind::Desktop, &pc_caps).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &pc_caps).await;
    let mut phone = device_with(
        "Galaxy",
        DeviceKind::Phone,
        &[
            wallpaper::SEND,
            "notify.mirror",
            "notify.reply",
            nectarlink_core::TOGGLES_READ,
            nectarlink_core::TOGGLES_PC_ACTIVE_OPT_IN,
            "media.remote",
        ],
    )
    .await;
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(1)));
    pair_qr(&mut desktop, &mut phone).await;
    pair_qr(&mut laptop, &mut phone).await;
    pair_qr(&mut desktop, &mut laptop).await;
    let (desktop_id, laptop_id, phone_id) =
        (desktop.node.device_id(), laptop.node.device_id(), phone.node.device_id());

    // Everything a phone and two PCs share at once.
    let mut with_picture = note("k1", "com.chat", "Ana", true);
    with_picture.image = Some(jpeg(3));
    phone.node.notifications_reset(vec![with_picture, note("k2", "com.mail", "Bo", true)]).await;
    phone.node.media_changed(vec![player("com.music", "Song", Some(("a1", jpeg(4))))]).await;
    desktop.node.media_changed(vec![player("spotify", "Track", Some(("d1", jpeg(5))))]).await;
    laptop.node.media_changed(vec![player("vlc", "Film", Some(("l1", jpeg(6))))]).await;
    phone
        .node
        .toggles_changed(PhoneToggles {
            dnd: false,
            ringer: ringer_modes::RING.into(),
            flashlight: None,
            volume: 50,
            brightness: 50,
            wifi: true,
            bluetooth: true,
            location: None,
        })
        .await
        .unwrap();
    for pc in [&desktop, &laptop] {
        with_timeout("watch the wallpaper", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
        pc.node.refresh().await;
    }
    phone.node.refresh().await;
    phone.node.wallpaper_changed().await;

    // Settled, then a few quiet seconds.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let links = [(&phone, desktop_id), (&phone, laptop_id), (&desktop, laptop_id)];
    let before: Vec<u64> = links.iter().map(|(a, peer)| link_bytes(a, *peer)).collect();
    tokio::time::sleep(Duration::from_secs(6)).await;
    for ((a, peer), before) in links.iter().zip(before) {
        let moved = link_bytes(a, *peer) - before;
        assert!(
            moved < 4 * 1024,
            "{} sent and got {moved} bytes in 6 quiet seconds with {peer:?}: {:?}",
            a.name,
            a.node.link_traffic(peer)
        );
    }
}

/// Two devices that kept answering each other with the same state would run
/// at the speed of the link: past a few unchanged copies in a short while, a
/// full-state message is left out, and a real change still goes at once.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_state_sent_over_and_over_is_held_to_a_few_copies() {
    use nectarlink_core::{PhoneToggles, TOGGLES_READ, TOGGLES_SHOW, ringer_modes};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[TOGGLES_SHOW]).await;
    let mut phone = device_with("Galaxy", DeviceKind::Phone, &[TOGGLES_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let state = |volume| PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: None,
        volume,
        brightness: 50,
        wifi: true,
        bluetooth: true,
        location: None,
    };
    for _ in 0..40 {
        phone.node.toggles_changed(state(50)).await.unwrap();
    }
    phone.node.toggles_changed(state(70)).await.unwrap();
    wait_for(&mut pc, "the changed state", |e| match e {
        NodeEvent::PhoneToggles { device, toggles } if *device == phone_id && toggles.volume == 70 => {
            Some(())
        }
        _ => None,
    })
    .await;
    let toggles_sent = |dev: &TestDevice, peer| {
        dev.node
            .link_traffic(&peer)
            .iter()
            .find(|k| k.kind == "phone.toggles")
            .map_or(0, |k| k.sent + k.received)
    };
    // Up to four copies of the unchanged state, the change, and possibly the
    // phone's send of its current state as the new session starts, which can
    // land after the change on a slow runner (and still be in transit when
    // `wait_for` returns on the changed state).
    until("every phone.toggles sent reached the PC", || {
        toggles_sent(&pc, phone_id) == toggles_sent(&phone, pc_id)
    })
    .await;
    let sent = toggles_sent(&phone, pc_id);
    assert!(sent <= 6, "40 unchanged copies and one change went as {sent} messages");
    assert_eq!(toggles_sent(&pc, phone_id), sent, "what went out is what came in");
}
