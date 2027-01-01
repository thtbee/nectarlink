// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Runs `nectarlink-core` beside Qt: a small Tokio runtime owns the [`Node`],
//! core events are folded into the [`Hub`], and Qt objects issue commands
//! through [`spawn`]. The UI starts before the node, which comes up in the
//! background (startup is never blocked on the network).

use crate::i18n::tr;
use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use nectarlink_core::{DeviceInfo, DeviceKind, KeyProtector, LinkState, Node, NodeConfig, Platform};
use nectarlink_protocol::capabilities as cap;
use tokio::{
    runtime::Runtime,
    sync::{Notify, broadcast::error::RecvError},
};

use crate::{
    link_change::{LinkChange, LinkTracker},
    state::{Changes, CoreStatus, Hub},
};

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// The threads the core's tasks run on.
pub const WORKER_THREADS: usize = 2;

#[derive(Debug)]
pub struct CoreHost {
    pub(crate) runtime: Runtime,
    node: OnceLock<Node>,
    /// Signaled once the node is up, or has failed to start.
    started: Notify,
    pub hub: Arc<Hub>,
    pub data_dir: PathBuf,
}

static HOST: OnceLock<CoreHost> = OnceLock::new();
/// When the host started (see [`up_for`]).
static STARTED_AT: OnceLock<std::time::Instant> = OnceLock::new();
/// Wakes [`run`] while it waits with a device key it can't open.
static KEY_WAKE: Notify = Notify::const_new();
/// Wakes background tasks that sleep while no paired device is online.
static ONLINE_WAKE: Notify = Notify::const_new();
/// Wakes [`watch_received_folder`] when the chosen received folder changes.
static RECEIVED_FOLDER_WAKE: Notify = Notify::const_new();
/// Devices whose latest link change kept the connection the app already
/// knew: another path or round-trip time on the same session (see
/// [`link_is_news`]).
static SAME_CONNECTION: Mutex<Vec<nectarlink_core::DeviceId>> = Mutex::new(Vec::new());

/// While a device's `LinkChanged` is handed out: whether it's news, so pages
/// should ask the phone again for what they show. Not when it only moved to
/// another path (Wi-Fi, the relay, a cable) on the same session, which on a
/// flapping link can be every few seconds: the phone still sends what
/// changes. See [`LinkChange::asks_again`].
pub fn link_is_news(device: &nectarlink_core::DeviceId) -> bool {
    !SAME_CONNECTION.lock().unwrap_or_else(|e| e.into_inner()).contains(device)
}

/// Records whether `device`'s link change being handed out is news.
fn set_link_news(device: nectarlink_core::DeviceId, news: bool) {
    let mut same = SAME_CONNECTION.lock().unwrap_or_else(|e| e.into_inner());
    same.retain(|d| *d != device);
    if !news {
        same.push(device);
    }
}

/// Whether at least one paired device is online.
pub fn has_online_device() -> bool {
    HOST.get()
        .is_some_and(|h| h.hub.read(|s| s.devices.iter().any(|d| matches!(d.link, LinkState::Online { .. }))))
}

/// Returns once `ready()` holds, looking again each time `wake` wakes its
/// waiters. The wake-up is registered before each look, so a `notify_waiters`
/// that comes between a look and the wait isn't lost.
pub async fn wait_until(wake: &Notify, ready: impl Fn() -> bool) {
    loop {
        let woken = wake.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        if ready() {
            return;
        }
        woken.await;
    }
}

/// Returns once at least one paired device is online: tasks with nothing to
/// do for an offline phone sleep here instead of waking now and then.
pub async fn wait_for_online_device() {
    wait_until(&ONLINE_WAKE, has_online_device).await;
}

/// Wakes the tasks waiting for a device to come online. Call after the hub
/// has the new link.
fn notify_online_waiters() {
    ONLINE_WAKE.notify_waiters();
}

/// Wakes [`watch_received_folder`]: the received folder setting changed.
pub fn wake_received_folder() {
    RECEIVED_FOLDER_WAKE.notify_one();
}

/// The notice shown while the core waits for the keyring.
pub const KEYRING_TOAST_GROUP: &str = "keyring";

/// How long ago the host started.
pub fn up_for() -> std::time::Duration {
    STARTED_AT.get().map(std::time::Instant::elapsed).unwrap_or_default()
}

/// The running host. Panics if called before [`start`].
pub fn host() -> &'static CoreHost {
    HOST.get().expect("core host is started in main before Qt")
}

/// The running host, if it has been started (unit tests run without one).
pub fn try_host() -> Option<&'static CoreHost> {
    HOST.get()
}

/// The running host's data directory, if the host has been started.
#[allow(dead_code)]
pub fn try_data_dir() -> Option<&'static std::path::Path> {
    HOST.get().map(|h| h.data_dir.as_path())
}

/// Whether phones on a USB cable are looked for through adb: not when the
/// user turned Use USB debugging off (#439). NECTARLINK_NO_ADB=1 keeps a
/// development copy from reaching phones plugged in over USB, unless
/// NECTARLINK_ADB_ONLY_SERIAL explicitly restricts ADB to an Android emulator.
pub fn adb_enabled() -> bool {
    let only_emulator =
        std::env::var("NECTARLINK_ADB_ONLY_SERIAL").is_ok_and(|s| s.trim().starts_with("emulator-"));
    only_emulator
        || (crate::settings::usb_debugging()
            && std::env::var_os("NECTARLINK_NO_ADB").is_none_or(|v| v != "1"))
}

/// The node, once it has started.
pub fn node() -> Option<Node> {
    HOST.get()?.node.get().cloned()
}

/// The node once it has started, or `None` if it couldn't.
pub async fn wait_for_node() -> Option<Node> {
    let host = host();
    loop {
        // Created before checking, so a signal in between isn't missed.
        let started = host.started.notified();
        if let Some(node) = node() {
            return Some(node);
        }
        if host.hub.read(|s| matches!(s.status, Some(CoreStatus::Failed(_) | CoreStatus::Stopped { .. }))) {
            return None;
        }
        started.await;
    }
}

/// What this PC's Bluetooth can do for its beacon: phones are told
/// (`pc.beacon_state`), and Settings says when it can't send one (#862).
pub fn report_beacon(node: &Node, state: nectarlink_core::PcBeacon) {
    host().hub.update(|s| {
        if s.own_beacon == Some(state) {
            return Changes::NONE;
        }
        s.own_beacon = Some(state);
        Changes::STATUS
    });
    let node = node.clone();
    spawn(async move { node.set_beacon_state(state).await });
}

/// Runs a command on the core's runtime.
pub fn spawn(fut: impl Future<Output = ()> + Send + 'static) {
    host().runtime.spawn(fut);
}

/// Creates the runtime and starts the node in the background.
pub fn start(data_dir: PathBuf, platform: Arc<dyn Platform>) -> std::io::Result<&'static CoreHost> {
    let runtime = core_runtime()?;
    let host = set_host(runtime, data_dir.clone(), CoreStatus::Starting);
    host.runtime.spawn(run(data_dir, platform));
    Ok(host)
}

/// The host for a test in a process of its own, with the node it makes in the host's
/// runtime. It never counts as ready, so nothing of the app starts by itself.
#[cfg(all(test, windows))]
pub(crate) fn start_for_test<T>(data_dir: PathBuf, make: impl Future<Output = (Node, T)>) -> T {
    let host = set_host(core_runtime().unwrap(), data_dir, CoreStatus::Starting);
    let (node, made) = host.runtime.block_on(make);
    host.node.set(node).unwrap();
    made
}

fn core_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(WORKER_THREADS)
        .thread_name("nectarlink-core")
        .enable_all()
        .build()
}

/// Whether the system has what the core's runtime takes: makes one and lets go of
/// it. No socket is tried: the copy that's quitting may be what's in the way of one.
pub fn check_runtime() -> std::io::Result<()> {
    core_runtime()?.shutdown_background();
    Ok(())
}

/// The host for an app whose core can't start, so it still opens and says so:
/// [`spawn`] takes what it's given and nothing of it ever runs.
pub fn start_without_core(data_dir: PathBuf, error: String) -> std::io::Result<&'static CoreHost> {
    Ok(set_host(idle_runtime()?, data_dir, CoreStatus::Failed(error)))
}

/// A runtime that takes nothing from the system: no threads, and no I/O driver.
fn idle_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread().build()
}

fn set_host(runtime: Runtime, data_dir: PathBuf, status: CoreStatus) -> &'static CoreHost {
    let host = CoreHost { runtime, node: OnceLock::new(), started: Notify::new(), hub: Hub::new(), data_dir };
    if HOST.set(host).is_err() {
        panic!("core host started twice");
    }
    let _ = STARTED_AT.set(std::time::Instant::now());
    let host = self::host();
    host.hub.update(|s| {
        s.status = Some(status);
        Changes::STATUS
    });
    host
}

// The capabilities below offer the phone's sound as Opus (#1043): the core
// must be built with its decoder (the `opus` feature in Cargo.toml).
const _: () =
    assert!(nectarlink_core::PLAYS_OPUS, "the desktop app offers mirror.audio.opus without the decoder");

/// Appends macOS remote-input capabilities: `mirror.pointer` is always offered
/// so another PC can move its mouse across the screen edge (D432), any of them, while
/// `input.inject` and `input.hold` are offered once `remote_input` is enabled for at least one
/// paired device. Gestures, gamepad, magnifier, Deck actions and reverse screen
/// mirroring stay omitted on macOS.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn append_macos_input_capabilities(caps: &mut Vec<String>, remote_input_enabled: bool) {
    caps.push(cap::MIRROR_POINTER.into());
    caps.push(cap::MIRROR_POINTER_EDGES.into());
    caps.push(cap::MIRROR_POINTER_MOTION.into());
    if remote_input_enabled {
        caps.push(cap::INPUT_INJECT.into());
        caps.push(cap::INPUT_HOLD.into());
    }
}

/// Computes the PC's advertised capabilities, advertising capture (`mirror.capture`)
/// and input injection (`mirror.input`, `input.inject`) only when enabled for at
/// least one paired device (or actively sharing).
pub fn compute_capabilities(node: Option<&Node>) -> Vec<String> {
    let mut caps = vec![
        cap::PC_POWER.into(),
        // Another PC's clipboard lands here (#432); phones already send theirs.
        cap::CLIP_WRITE.into(),
        cap::PHOTOS_SHOW.into(),
        cap::PHOTOS_BACKUP.into(),
        cap::CAMERA_CONTINUITY.into(),
        cap::CALL_SHOW.into(),
        cap::CALL_SILENCED.into(),
        cap::CONTACTS_SHOW.into(),
        cap::SMS_SHOW.into(),
        // Keeps a backup of a phone's texts and calls, once both allow it (#755).
        cap::BACKUP_SHOW.into(),
        // And a file of its contacts, with a switch of its own (#1591).
        cap::BACKUP_CONTACTS_SHOW.into(),
        // Asks here about a Wi-Fi network a phone shares (#1781).
        cap::WIFI_JOIN.into(),
        cap::TOGGLES_SHOW.into(),
        cap::MIRROR_VIEW.into(),
        cap::MIRROR_VIEW_ASK.into(),
        // Names the mirroring it stops, and hears which one a phone or PC means.
        cap::MIRROR_RUN.into(),
        cap::MIRROR_APP_PROFILES.into(),
        cap::MIRROR_LISTEN.into(),
        // The phone's sound may come as Opus, about a tenth of PCM's data (#1043);
        // the core's decoder is built in (PLAYS_OPUS, checked above).
        cap::MIRROR_AUDIO_OPUS.into(),
        cap::MIRROR_LISTEN_ASK.into(),
        cap::MIRROR_VOLUME.into(),
        cap::MIC_LISTEN.into(),
        cap::RECORDER.into(),
    ];
    // Screens off, the rest left running: only where that doesn't also sleep the PC.
    if crate::platform::shell::can_screen_off() {
        caps.push(cap::PC_POWER_SCREEN_OFF.into());
    }
    // Takes an iPhone's notifications over Bluetooth. A Mac doesn't: its system does.
    #[cfg(not(target_os = "macos"))]
    caps.push(cap::BRIDGE_IOS.into());
    // Is an iPhone's hands-free set, with PipeWire.
    #[cfg(target_os = "linux")]
    caps.push(cap::BRIDGE_IOS_CALLS.into());
    // Wakes an iPhone over Bluetooth. Whether this PC's can, it says when asked.
    caps.push(cap::DOORBELL.into());
    // Plays a phone app's voice chat (call.audio.app), as it plays a call's sound.
    #[cfg(any(windows, target_os = "macos"))]
    caps.push(cap::CALL_AUDIO_APP.into());
    #[cfg(target_os = "macos")]
    {
        caps.push(cap::PC_AUDIO.into());
        caps.push(cap::PC_AUDIO_OUTPUTS.into());
        caps.push(cap::STORAGE_MOUNT.into());
        caps.push(cap::STORAGE_READ.into());
        // Its beacon is a rotating service UUID (#862).
        caps.push(cap::BEACON_UUID.into());
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        caps.push(cap::PC_WAKE.into());
        caps.push(cap::MEDIA_CONTROL.into());
        caps.push(cap::STORAGE_MOUNT.into());
        caps.push(cap::STORAGE_READ.into());
        caps.push(cap::DECK_ACTIONS.into());
        caps.push(cap::PC_AUDIO.into());
        caps.push(cap::PC_AUDIO_OUTPUTS.into());
        caps.push(cap::PC_BRIGHTNESS.into());
        // Wi-Fi and Bluetooth for phones, where there are any (#636).
        if crate::platform::radios::available() {
            caps.push(cap::PC_RADIOS.into());
        }
        // Another PC's mouse, over the edge of its screen (D432).
        caps.push(cap::MIRROR_POINTER.into());
        caps.push(cap::MIRROR_POINTER_EDGES.into());
        caps.push(cap::MIRROR_POINTER_MOTION.into());
        caps.push(cap::PC_POWER_SHUTDOWN.into());
        // Restarts the way it shuts down: `shutdown /r`, or `systemctl reboot`.
        caps.push(cap::PC_POWER_RESTART.into());
        // Only while hibernation is on: Windows can turn it off (#355).
        if crate::platform::shell::can_hibernate() {
            caps.push(cap::PC_POWER_HIBERNATE.into());
        }
        // Without Media Foundation (Windows N) no phone's camera can be shown.
        #[cfg(windows)]
        if crate::platform::h264::media_foundation_available() {
            caps.push(cap::CAMERA_VIRTUAL.into());
            caps.push(cap::CAMERA_SCREEN.into());
            if crate::webcam::supports_hevc() {
                caps.push(cap::CAMERA_VIRTUAL_HEVC.into());
                caps.push(cap::MIRROR_DECODE_HEVC.into());
            }
            caps.push(cap::MEDIA_STREAM.into());
        }
        #[cfg(target_os = "linux")]
        {
            // As far as known without opening the GPU here (#1179):
            // `video_probe` adds it once a probe process has answered.
            if crate::platform::video_probe::hevc_decode() {
                caps.push(cap::MIRROR_DECODE_HEVC.into());
            }
            if crate::platform::vcam::dll_path().is_some() || crate::platform::vcam::is_registered() {
                caps.push(cap::CAMERA_VIRTUAL.into());
                caps.push(cap::CAMERA_SCREEN.into());
            }
            if crate::platform::window_capture::is_available() && crate::pc_mirror::is_capture_available() {
                caps.push(cap::MEDIA_STREAM.into());
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if crate::platform::vcam::is_available() {
            caps.push(cap::CAMERA_VIRTUAL.into());
            caps.push(cap::CAMERA_SCREEN.into());
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    // A phone viewing only the webcam doesn't make the screen on offer.
    let mut pc_mirror_enabled = crate::pc_mirror::is_active() && !crate::pc_mirror::is_camera_active();
    #[cfg(windows)]
    let mut answers_prompts = false;
    let mut remote_input_enabled = false;
    if let Some(node) = node
        && let Ok(devices) = node.paired_devices()
    {
        for d in devices {
            if let Ok(toggles) = node.device_toggles(d.id) {
                for (name, on) in toggles {
                    #[cfg(any(windows, target_os = "linux"))]
                    if on && name == node.screen_toggle(d.id) {
                        pc_mirror_enabled = true;
                    }
                    if on && name == "remote_input" {
                        remote_input_enabled = true;
                        #[cfg(windows)]
                        if crate::platform::secure_desktop_service::may_answer(&d.id) {
                            answers_prompts = true;
                        }
                    }
                }
            }
            // Another PC allowed to control this one for this view only.
            remote_input_enabled |= node.control_allowed(d.id);
        }
    }
    #[cfg(target_os = "linux")]
    if remote_input_enabled {
        crate::platform::input::prepare();
    }
    #[cfg(target_os = "macos")]
    append_macos_input_capabilities(&mut caps, remote_input_enabled);
    #[cfg(any(windows, target_os = "linux"))]
    push_switch_capabilities(&mut caps, pc_mirror_enabled, remote_input_enabled, &SystemChecks);
    // Another PC may ask to see this one's screen, allowed yet or not: this
    // PC asks its user then.
    #[cfg(any(windows, target_os = "linux"))]
    if crate::pc_mirror::is_capture_available() {
        caps.push(cap::MIRROR_CAPTURE_PC.into());
        caps.push(cap::MIRROR_MONITOR.into());
        // Windows says only once it's asked whether it has a virtual monitor, which can
        // also come later. Elsewhere it's the desktop that makes one, or never does.
        #[cfg(windows)]
        caps.push(cap::MIRROR_MONITOR_PHONE.into());
        #[cfg(target_os = "linux")]
        if crate::pc_mirror::makes_phone_monitors() {
            caps.push(cap::MIRROR_MONITOR_PHONE.into());
        }
    }
    if crate::platform::vcam::is_registered() {
        caps.push(cap::ADDON_VCAM.into());
    }
    // Administrator prompts on a phone: only while one was let in with the
    // code and may control this PC.
    #[cfg(windows)]
    if answers_prompts {
        caps.push(cap::INPUT_SECURE_DESKTOP.into());
    }
    // Unlock with phone: only once the credential provider is in place.
    #[cfg(windows)]
    if crate::platform::unlock::is_registered() {
        caps.push(cap::UNLOCK_PC.into());
        caps.push(cap::UNLOCK_PC_FROM_PHONE.into());
        crate::platform::unlock::serve();
    }
    // Not in any release until it's proven on real iPhones: only a debug build has it, and
    // only for who asks for it by name.
    #[cfg(debug_assertions)]
    if std::env::var_os("NECTARLINK_SEND_HELPER").is_some_and(|on| on == "1") {
        caps.push(cap::SEND_HELPER.into());
    }
    #[cfg(target_os = "linux")]
    if crate::platform::phone_unlock::available() {
        caps.push(cap::UNLOCK_LINUX_PC.into());
        if crate::platform::phone_unlock::lock_screen_waits() {
            caps.push(cap::UNLOCK_LINUX_FROM_PHONE.into());
        }
    }
    caps
}

/// The checks behind what a device's switches turn on, and the webcam offered
/// between them. `compute_capabilities` asks this PC ([`SystemChecks`]); tests
/// give their own answers.
#[cfg(any(windows, target_os = "linux"))]
trait SwitchChecks {
    /// This PC's screen can be captured.
    fn capture_available(&self) -> bool;
    /// A Wayland session, where the portal picks the monitors to share.
    #[cfg(target_os = "linux")]
    fn wayland_session(&self) -> bool;
    /// This PC has a webcam a phone may view.
    fn camera_available(&self) -> bool;
    /// Input from another device can be injected here.
    fn input_available(&self) -> bool;
    /// A virtual gamepad can be plugged in.
    fn gamepad_supported(&self) -> bool;
    /// A key can be pressed by where it is on the keyboard.
    fn positions_available(&self) -> bool;
    /// The screen magnifier can be driven.
    fn magnifier_available(&self) -> bool;
    /// The phone's stylus can drive a pen tablet here.
    fn pen_available(&self) -> bool;
}

/// The checks as this PC answers them.
#[cfg(any(windows, target_os = "linux"))]
struct SystemChecks;

#[cfg(any(windows, target_os = "linux"))]
impl SwitchChecks for SystemChecks {
    fn capture_available(&self) -> bool {
        crate::pc_mirror::is_capture_available()
    }

    #[cfg(target_os = "linux")]
    fn wayland_session(&self) -> bool {
        crate::pc_mirror::wayland_session()
    }

    fn camera_available(&self) -> bool {
        crate::pc_mirror::is_camera_available()
    }

    #[cfg(windows)]
    fn input_available(&self) -> bool {
        true
    }

    #[cfg(target_os = "linux")]
    fn input_available(&self) -> bool {
        crate::platform::input::is_available()
    }

    fn gamepad_supported(&self) -> bool {
        crate::gamepad::is_supported()
    }

    #[cfg(windows)]
    fn positions_available(&self) -> bool {
        true
    }

    #[cfg(target_os = "linux")]
    fn positions_available(&self) -> bool {
        crate::platform::input::positions_available()
    }

    fn magnifier_available(&self) -> bool {
        crate::magnifier::is_available()
    }

    fn pen_available(&self) -> bool {
        crate::pen_player::is_available()
    }
}

/// Appends what the `pc_mirror` and `remote_input` switches turn on (switched
/// on for any paired device, or a sharing already on for `pc_mirror`), with
/// the webcam in between. Each check is asked only when its answer is needed,
/// in the order the list is built.
#[cfg(any(windows, target_os = "linux"))]
fn push_switch_capabilities(
    caps: &mut Vec<String>,
    pc_mirror_enabled: bool,
    remote_input_enabled: bool,
    checks: &impl SwitchChecks,
) {
    if pc_mirror_enabled && checks.capture_available() {
        caps.push(cap::MIRROR_CAPTURE.into());
        // A phone viewing this PC may have its sound too (Sound on phone).
        caps.push(cap::MIRROR_CAPTURE_SOUND.into());
        // A phone viewing this PC picks which screen (#442).
        #[cfg(windows)]
        {
            caps.push(cap::MIRROR_DISPLAYS.into());
            caps.push(cap::MIRROR_WINDOWS.into());
        }
        // On Wayland, the monitors picked in the portal for this sharing (#885).
        #[cfg(target_os = "linux")]
        if checks.wayland_session() {
            caps.push(cap::MIRROR_DISPLAYS.into());
        }
    }
    // A phone may view this PC's webcam. Offered whether or not a phone may
    // yet: it asks, and this PC asks its user (`pc_camera`).
    if checks.camera_available() {
        caps.push(cap::MIRROR_CAMERA.into());
    }
    // Asked whether or not remote input is on.
    let input_available = checks.input_available();
    if remote_input_enabled && input_available {
        caps.push(cap::MIRROR_INPUT.into());
        caps.push(cap::INPUT_INJECT.into());
        if checks.gamepad_supported() {
            caps.push(cap::INPUT_GAMEPAD.into());
        }
        caps.push(cap::INPUT_GESTURES.into());
        if checks.positions_available() {
            caps.push(cap::INPUT_POSITIONS.into());
            // A key code can go down and up on its own too, which `wtype` can't do.
            caps.push(cap::INPUT_HOLD.into());
        }
        if checks.magnifier_available() {
            caps.push(cap::INPUT_MAGNIFIER.into());
        }
        // The phone's stylus as a pen tablet, while it views this PC's screen.
        if checks.pen_available() {
            caps.push(cap::MIRROR_PEN.into());
        }
    }
}

/// Recomputes and broadcasts this PC's advertised capabilities when feature toggles
/// (`pc_mirror`, `remote_input`) or active sessions change.
pub fn refresh_capabilities() {
    /// One after another, so what was worked out last is also what's announced last.
    static ORDER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Some(node) = node() else { return };
    spawn(async move {
        let _order = ORDER.lock().await;
        let caps = compute_capabilities(Some(&node));
        node.update_power(nectarlink_core::PowerLevel::Basic, caps).await;
    });
}

/// How many times a start that failed on the network is tried again, with
/// the wait before each: at sign-in the network may still be coming up (#466).
const START_RETRIES: [Duration; 3] =
    [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];

/// Tries to open this PC's key again, after [`CoreStatus::KeyLocked`] or while
/// [`CoreStatus::WaitingForKeyring`].
pub fn try_key_again() {
    KEY_WAKE.notify_one();
}

/// Keeps the key that can't be opened under another name and starts with a new
/// one: every phone has to pair again. Only while the core waits for it.
pub fn make_new_key() {
    let host = host();
    let mut waiting = false;
    host.hub.update(|s| {
        waiting = matches!(
            s.status,
            Some(CoreStatus::KeyLocked(_) | CoreStatus::WaitingForKeyring { may_start_over: true, .. })
        );
        if !waiting {
            return Changes::NONE;
        }
        s.status = Some(CoreStatus::Starting);
        Changes::STATUS
    });
    if !waiting {
        return;
    }
    host.runtime.spawn_blocking(|| {
        match nectarlink_core::set_device_key_aside(&self::host().data_dir) {
            Ok(()) => crate::bridge::app::show_message(tr!(
                "CoreHost",
                "This PC has a new key. Pair your phones again."
            )),
            // The start that follows says it's still locked.
            Err(e) => tracing::error!(error = %e, "can't set the device key aside"),
        }
        KEY_WAKE.notify_one();
    });
}

/// Starts the node, trying again while the network comes up.
async fn start_node(
    first: NodeConfig,
    config: &impl Fn() -> NodeConfig,
    platform: &Arc<dyn Platform>,
) -> nectarlink_core::Result<Node> {
    let mut started = Node::start(first, platform.clone()).await;
    for wait in START_RETRIES {
        match &started {
            Err(e @ nectarlink_core::Error::Network(_)) => {
                tracing::warn!(error = %e, retry_in_s = wait.as_secs(), "core couldn't start; trying again");
                tokio::time::sleep(wait).await;
                started = Node::start(config(), platform.clone()).await;
            }
            _ => break,
        }
    }
    started
}

/// What seals this PC's own data, once it's known, and where its key is.
static KEY_STORE: Mutex<Option<(Arc<dyn KeyProtector>, &'static str)>> = Mutex::new(None);

fn use_key_store(protector: Arc<dyn KeyProtector>, place: &'static str) {
    *KEY_STORE.lock().unwrap_or_else(|e| e.into_inner()) = Some((protector, place));
}

/// What seals this PC's own data. `None` until it's known: on Linux a keyring may
/// have to be unlocked first. It is by the time the node runs.
pub fn key_protector() -> Option<Arc<dyn KeyProtector>> {
    let known = KEY_STORE.lock().unwrap_or_else(|e| e.into_inner());
    known.as_ref().map(|(protector, _)| protector.clone())
}

/// Where this PC's key is kept, for the switch in Settings (Linux): `"file"` (off),
/// `"afterRestart"` (on; it moves to the keyring then), `"keyring"` (on) or
/// `"leaving"` (off again; it comes out at the next start). `""` where there's
/// nothing to switch: other systems, or no keyring runs and none was asked for.
pub fn key_place() -> &'static str {
    let known = KEY_STORE.lock().unwrap_or_else(|e| e.into_inner());
    known.as_ref().map_or("", |(_, place)| *place)
}

/// Changes what [`key_place`] says, and tells Settings.
#[cfg(target_os = "linux")]
fn set_key_place(place: &'static str) {
    let mut known = KEY_STORE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, kept)) = known.as_mut().filter(|(_, kept)| *kept != place) else { return };
    *kept = place;
    drop(known);
    host().hub.changed(Changes::STATUS);
}

#[cfg(target_os = "linux")]
fn place_name(place: crate::platform::keyring::Place) -> &'static str {
    use crate::platform::keyring::Place;
    match place {
        Place::Keyring => "keyring",
        Place::AfterRestart => "afterRestart",
        Place::Leaving => "leaving",
        Place::File => "file",
    }
}

/// Offers the switch while it's off only where a keyring runs. Looked at when the
/// app starts and when Settings opens: one can start later.
#[cfg(target_os = "linux")]
pub fn look_for_keyring() {
    spawn(async {
        if matches!(key_place(), "" | "file")
            && let Ok(runs) = tokio::task::spawn_blocking(crate::platform::keyring::runs).await
            // Not turned on meanwhile.
            && matches!(key_place(), "" | "file")
        {
            set_key_place(if runs { "file" } else { "" });
        }
    });
}

/// The switch in Settings: this PC's key goes into the keyring, or comes out.
#[cfg(target_os = "linux")]
pub fn keep_key_in_keyring(on: bool) {
    use crate::platform::keyring::{self, Problem};
    static SWITCH: crate::worker::Worker = crate::worker::Worker::new("keyring-switch");
    SWITCH.run(move || {
        let data_dir = &host().data_dir;
        match if on { keyring::turn_on(data_dir) } else { keyring::turn_off(data_dir) } {
            Ok(place) => {
                tracing::info!(on, place = place_name(place), "the keyring switch");
                set_key_place(place_name(place));
            }
            Err(problem) => {
                tracing::warn!(on, ?problem, "the keyring switch stays as it was");
                crate::bridge::app::show_message(match (on, problem) {
                    (true, Problem::Locked) => {
                        tr!("Keyring", "Your keyring is still locked, so nothing changed.")
                    }
                    (true, Problem::NoStore) => tr!(
                        "Keyring",
                        "You have no wallet or keyring yet. Make one in KWalletManager or Passwords and Keys, then turn this on again."
                    ),
                    (true, _) => tr!("Keyring", "Your keyring didn't keep the key, so nothing changed."),
                    (false, _) => tr!("Keyring", "This couldn't be turned off. Try again."),
                });
            }
        }
        // The switch goes back to what it is.
        host().hub.changed(Changes::STATUS);
    });
}

/// How long the start waits for a keyring this PC's key isn't in yet.
#[cfg(target_os = "linux")]
const KEYRING_LOOK: Duration = Duration::from_secs(5);
/// How often a keyring that's away is looked for again.
#[cfg(target_os = "linux")]
const KEYRING_EVERY: Duration = Duration::from_secs(15);

/// Finds out what seals this PC's data ([`key_protector`]). Asks no keyring unless
/// it was turned on, and doesn't hold up the start unless the device key is already
/// sealed with one; then it waits
/// as long as it takes, saying why and what to do, and asks the user to unlock a
/// locked keyring. Nothing on disk is touched meanwhile, so a keyring that is away
/// for a while costs nothing.
#[cfg(target_os = "linux")]
async fn choose_key_store(data_dir: &Path) {
    use crate::platform::keyring::{self, Place, Problem};

    let mut ask = false;
    let mut asked = false;
    let mut told = false;
    let mut shown = None;
    let chosen = loop {
        // Looked at each time: the user can start over with a new key.
        let wait = keyring::has_to_wait(data_dir);
        let dir = data_dir.to_owned();
        let mut look = tokio::task::spawn_blocking(move || keyring::open(&dir, ask));
        let found = if wait {
            look.await.unwrap_or(Err(Problem::Unreachable))
        } else {
            match tokio::time::timeout(KEYRING_LOOK, &mut look).await {
                Ok(found) => found.unwrap_or(Err(Problem::Unreadable)),
                // One that hangs: this run does without it, unless the key went in just now.
                Err(_) => {
                    let dir = data_dir.to_owned();
                    match tokio::task::spawn_blocking(move || keyring::give_up(&dir)).await {
                        Ok(Some(chosen)) => Ok(chosen),
                        // The same look goes on: a second one beside it could give another answer.
                        Ok(None) => look.await.unwrap_or(Err(Problem::Unreadable)),
                        Err(_) => Err(Problem::Unreadable),
                    }
                }
            }
        };
        let mut problem = match found {
            Ok(chosen) => break chosen,
            Err(problem) => problem,
        };
        // Asking showed it isn't there. A quiet look can't tell that from locked.
        if !ask && problem == Problem::Locked && shown == Some(Problem::Missing) {
            problem = Problem::Missing;
        }
        if shown != Some(problem) {
            shown = Some(problem);
            tracing::info!(?problem, "waiting for the keyring that seals the device key");
        }
        let message = match problem {
            Problem::Locked => {
                tr!("Keyring", "Unlock your keyring to go on. This PC's NectarLink key is in it.")
            }
            Problem::Missing | Problem::NoStore => tr!(
                "Keyring",
                "Your keyring doesn't have this PC's NectarLink key. If you use another keyring app too, open it and try again."
            ),
            Problem::Unreachable => tr!("Keyring", "Your keyring isn't running. Start it, then try again."),
            Problem::Unreadable => {
                tr!("Keyring", "NectarLink can't read this PC's key at the moment. It keeps trying.")
            }
        };
        let status = CoreStatus::WaitingForKeyring {
            message: message.clone(),
            // A locked keyring still has it, so there's no reason to start over.
            may_start_over: matches!(problem, Problem::Missing | Problem::Unreachable),
        };
        host().hub.update(|s| {
            if s.status.as_ref() == Some(&status) {
                return Changes::NONE;
            }
            s.status = Some(status);
            Changes::STATUS
        });
        if !told {
            told = true;
            spawn(tell_of_keyring(message));
        }
        // A locked keyring is asked to unlock right away, once. After that it's
        // asked again on "Try again", and looked at quietly now and then, so one
        // that comes back or is unlocked elsewhere is picked up.
        if problem == Problem::Locked && !asked {
            asked = true;
            ask = true;
            continue;
        }
        ask = tokio::select! {
            () = KEY_WAKE.notified() => true,
            () = tokio::time::sleep(KEYRING_EVERY) => false,
        };
    };
    if shown.is_some() {
        crate::platform::toast::remove(KEYRING_TOAST_GROUP, KEYRING_TOAST_GROUP);
    }
    let place = place_name(chosen.place);
    tracing::info!(place, "where the device key is kept");
    let off = chosen.place == Place::File;
    use_key_store(chosen.protector, if off { "" } else { place });
    if off {
        look_for_keyring();
    }
    host().hub.update(|s| {
        s.status = Some(CoreStatus::Starting);
        Changes::STATUS
    });
}

/// Says with a pop-up that the core waits for the keyring, if it still does in a
/// moment: also when started minimized at login, where the window isn't seen.
#[cfg(target_os = "linux")]
async fn tell_of_keyring(message: String) {
    // Pop-ups start after the core does.
    tokio::time::sleep(Duration::from_secs(3)).await;
    if !host().hub.read(|s| matches!(s.status, Some(CoreStatus::WaitingForKeyring { .. }))) {
        return;
    }
    crate::platform::toast::show(crate::platform::toast::Toast {
        device: KEYRING_TOAST_GROUP.into(),
        key: KEYRING_TOAST_GROUP.into(),
        title: tr!("Keyring", "NectarLink is waiting for your keyring"),
        body: message,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// Finds out what seals this PC's data: always the system's own key store.
#[cfg(not(target_os = "linux"))]
async fn choose_key_store(_data_dir: &Path) {
    use_key_store(nectarlink_core::default_protector(), "");
}

async fn run(data_dir: PathBuf, platform: Arc<dyn Platform>) {
    let host = host();
    // What the video hardware can do, from disk, before the first capability
    // list; it never opens the GPU in this process (#1179).
    #[cfg(target_os = "linux")]
    crate::platform::video_probe::load_cached(&data_dir);
    let wake = crate::platform::wol::query_wake_status();
    choose_key_store(&data_dir).await;
    let protector = key_protector().unwrap_or_else(nectarlink_core::default_protector);
    // Read once, before a window can change it: turned on now, it's for the next start.
    let start_empty = crate::settings::start_empty(&crate::settings::saved(&data_dir).start_empty);
    let config = || {
        let settings = crate::settings::saved(&data_dir);
        // The core can start before the settings are applied: its name is read here.
        crate::settings::set_own_name(settings.own_name.clone());
        crate::settings::set_received_folder(settings.received_folder.clone());
        crate::settings::set_phones_folder(settings.phones_folder.clone());
        use_received_folder();
        let mut config = NodeConfig::new(&data_dir, this_device(), env!("CARGO_PKG_VERSION"));
        config.account = this_account(&data_dir);
        config.computer = crate::platform::computer_id();
        config.key_protector = Some(protector.clone());
        config.downloads_dir = Some(downloads_dir());
        config.adb_server = adb_enabled().then(nectarlink_core::configured_adb_server);
        config.away_mode = settings.away_mode;
        config.start_empty = start_empty;
        #[cfg(target_os = "linux")]
        {
            config.network_interface = Some(settings.network_interface.clone());
            config.first_port = Some(nectarlink_core::DEFAULT_PORT);
        }
        // This PC's own players, for phones (crate::win::media_sessions).
        config.capabilities = compute_capabilities(None);
        config
    };
    let (dir, store) = (data_dir.clone(), protector.clone());
    let _ = tokio::task::spawn_blocking(move || {
        crate::notification_store::open(&dir, store.clone());
        crate::conversation_marks::open(&dir, store, start_empty.chats);
    })
    .await;
    let _ = tokio::task::spawn_blocking(crate::photo_backup::read_files).await;
    let first = config();
    let initial_caps = first.capabilities.clone();
    #[cfg(windows)]
    let hevc_probe = tokio::task::spawn_blocking(crate::webcam::probe_hevc);
    let mut started = start_node(first, &config, &platform).await;
    // Not given up on: what waits for the node goes on waiting, and works once
    // the user has made a new key.
    while let Err(nectarlink_core::Error::DeviceKey(why)) = &started {
        tracing::error!(error = why, "this PC's key can't be opened; asking what to do");
        let why = why.clone();
        host.hub.update(|s| {
            s.status = Some(CoreStatus::KeyLocked(why));
            Changes::STATUS
        });
        crate::updater::core_cant_start();
        KEY_WAKE.notified().await;
        host.hub.update(|s| {
            s.status = Some(CoreStatus::Starting);
            Changes::STATUS
        });
        started = start_node(config(), &config, &platform).await;
    }
    let node = match started {
        Ok(node) => node,
        Err(e) => {
            tracing::error!(error = %e, "core failed to start");
            // Another account on this PC went back to this version, and here there's no copy to go
            // back to. The updater goes on, so the next version brings the devices back.
            let newer = matches!(nectarlink_core::data_fit(&data_dir), Ok(nectarlink_core::DataFit::No));
            let why = if newer { crate::stored_data::tell_its_newer() } else { e.to_string() };
            host.hub.update(|s| {
                s.status = Some(CoreStatus::Failed(why));
                Changes::STATUS
            });
            crate::updater::core_cant_start();
            host.started.notify_waiters();
            return;
        }
    };
    let dir = data_dir.clone();
    host.runtime.spawn_blocking(move || {
        crate::notification_store::key_store_opens(&dir);
        crate::conversation_marks::key_store_opens();
        crate::agents::key_store_opens();
    });
    crate::stored_data::tell_about_database(node.clone());
    if node.take_start_empty_failed() || crate::notification_store::history_left() {
        crate::stored_data::tell_about_start_empty();
    }
    let post_start_caps = compute_capabilities(Some(&node));
    #[cfg(windows)]
    let post_start_has_hevc = post_start_caps.iter().any(|c| c == nectarlink_core::WEBCAM_HEVC);
    if post_start_caps != initial_caps {
        node.update_power(nectarlink_core::PowerLevel::Basic, post_start_caps).await;
    }
    node.set_wake_info(wake.info.clone()).await;
    crate::pc_battery::spawn(node.clone());
    // Subscribe before reading the initial state so no event is missed.
    let mut events = node.events();
    let devices = node.paired_devices().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "can't list paired devices");
        Vec::new()
    });
    // A device that never connected hasn't told us what it can do; its
    // features stay "unknown" (not "locked") until its first hello.
    let matrices: Vec<_> = devices
        .iter()
        .filter(|d| !matches!(d.link, LinkState::Offline { last_seen: None }))
        .filter_map(|d| node.capabilities(d.id).ok())
        .collect();
    let toggles: Vec<_> =
        devices.iter().filter_map(|d| node.phone_toggles(d.id).map(|t| (d.id, t))).collect();
    let send_queue = node.send_queue(None).unwrap_or_default();
    let status = CoreStatus::Ready { device_id: node.device_id(), name: this_device().name };
    crate::clipboard::apply_history_setting(&node);
    let mut walkthrough_reconciled = false;
    let mut timeline_retention_days = 0;
    let mut chat_retention_days = 0;
    let _ = crate::settings::Settings::update(&data_dir, |s| {
        walkthrough_reconciled = s.reconcile_walkthrough_for_paired_devices(devices.len());
        timeline_retention_days = s.timeline_retention_days;
        chat_retention_days = s.chat_retention_days;
    });
    if let Err(e) = node.set_chat_retention_days(chat_retention_days) {
        tracing::warn!(error = %e, "can't apply chat retention");
    }
    let _ = node.set_timeline_retention(nectarlink_core::TimelineRetention {
        max_days: timeline_retention_days,
        max_entries: nectarlink_core::DEFAULT_TIMELINE_MAX_ENTRIES,
    });
    let _ = host.node.set(node);
    host.runtime.spawn_blocking(|| crate::chat_paste::sweep(std::time::Duration::ZERO));
    use_received_folder();
    spawn(watch_received_folder());
    spawn(async {
        loop {
            tokio::time::sleep(Duration::from_secs(60 * 60)).await;
            if let Some(node) = self::node()
                && let Err(e) = node.purge_chat_notes()
            {
                tracing::warn!(error = %e, "can't expire chat notes");
            }
        }
    });
    // Phones judge nearness for this PC's "moves away" rules (#862).
    crate::automations::sync_watch();
    // And they sleep less while something here waits for them to disconnect (#1729).
    crate::automations::sync_disconnect_waits();
    // Existing phone enrollment can only be read after the node is published.
    #[cfg(windows)]
    crate::platform::unlock::serve();
    #[cfg(windows)]
    if !post_start_has_hevc {
        spawn(async move {
            if matches!(hevc_probe.await, Ok(true)) {
                refresh_capabilities();
            }
        });
    }
    // Nothing saved yet (or the drivers changed): a probe process finds it,
    // and phones get the new capabilities when it answers.
    #[cfg(target_os = "linux")]
    crate::platform::video_probe::probe_if_unknown(data_dir.clone(), refresh_capabilities);
    host.hub.update(|s| {
        let mut changes = s.set_devices(devices);
        for m in matrices {
            changes |= s.set_matrix(m);
        }
        for (id, t) in toggles {
            changes |= s.set_toggles(id, Some(t));
        }
        changes |= s.set_send_queue(send_queue);
        s.status = Some(status);
        s.wake = wake;
        changes |= Changes::STATUS | Changes::CAPABILITIES | Changes::CLIPBOARD | Changes::TIMELINE;
        if walkthrough_reconciled {
            changes |= Changes::PREFS;
        }
        changes
    });
    host.started.notify_waiters();
    if has_online_device() {
        notify_online_waiters();
        // One that connected before the events were listened to: nobody else tells the mouse.
        #[cfg(any(windows, target_os = "macos"))]
        crate::pointer_out::look_again();
    }

    host.runtime.spawn(async {
        let mut sent_by_peer: std::collections::HashMap<nectarlink_core::DeviceId, PcActiveSent> =
            std::collections::HashMap::new();
        loop {
            let online_peers: Vec<_> = host.hub.read(|s| {
                s.devices
                    .iter()
                    .filter(|d| matches!(d.link, LinkState::Online { .. }))
                    .map(|d| d.id)
                    .collect()
            });
            if online_peers.is_empty() {
                sent_by_peer.clear();
                wait_for_online_device().await;
                continue;
            }
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            let Some(node) = self::node() else { continue };
            let online_peers: Vec<_> = host.hub.read(|s| {
                s.devices
                    .iter()
                    .filter(|d| matches!(d.link, LinkState::Online { .. }))
                    .map(|d| d.id)
                    .collect()
            });
            if online_peers.is_empty() {
                sent_by_peer.clear();
                continue;
            }
            sent_by_peer.retain(|id, _| online_peers.contains(id));

            // Check whether any online peer actually needs activity sampled:
            // opt-in phones with quiet mode off and no prior `true` need nothing.
            let peer_modes: Vec<_> = online_peers
                .into_iter()
                .map(|peer| {
                    let opt_in = node.peer_offers(peer, nectarlink_core::TOGGLES_PC_ACTIVE_OPT_IN);
                    let want = opt_in && node.peer_offers(peer, nectarlink_core::TOGGLES_PC_ACTIVE_WANT);
                    (peer, opt_in, want)
                })
                .collect();
            let needs_activity_sample = peer_modes.iter().any(|(peer, opt_in, want)| {
                !*opt_in || *want || sent_by_peer.get(peer).is_some_and(|prev| prev.active)
            });
            if !needs_activity_sample {
                continue;
            }

            // Active quiets the phone's own notification sounds, since this PC
            // shows them: not while its pop-ups are paused (#384).
            // Nor where the desktop can't say: the phone rings as it's set to.
            let active = crate::platform::input::user_active_within_ms(30_000) == Some(true)
                && !crate::notifications::paused();
            let now = std::time::Instant::now();
            for (peer, opt_in, want) in peer_modes {
                let Some(next) =
                    next_pc_active_send(active, opt_in, want, sent_by_peer.get(&peer).copied(), now)
                else {
                    continue;
                };
                sent_by_peer.insert(peer, PcActiveSent { active: next, at: now });
                let node = node.clone();
                tokio::spawn(async move {
                    let _ = node
                        .set_phone_toggle(
                            peer,
                            "pc_active".into(),
                            nectarlink_core::PhoneToggleValue::Bool(next),
                        )
                        .await;
                });
            }
        }
    });

    // A phone paired again just before the app last stopped.
    if let Some(node) = host.node.get() {
        crate::replaced::move_kept(node);
    }
    keep_apps_of_paired(host);
    // What the UI was given, so after a lag it gets only what it missed.
    let mut given = nectarlink_core::Resync::new();
    // What the app last saw of each device's link (see `dispatch`).
    let mut links = LinkTracker::default();
    loop {
        match events.recv().await {
            Ok(event) => {
                given.note(&event);
                dispatch(host, &mut links, &event, false);
            }
            Err(RecvError::Lagged(missed)) => {
                // Resynchronize what can be re-read; transient events are lost.
                tracing::warn!(missed, "UI fell behind core events; resyncing");
                if let Some(node) = host.node.get() {
                    crate::replaced::move_kept(node);
                }
                let devices =
                    host.node.get().map(|n| n.paired_devices().unwrap_or_default()).unwrap_or_default();
                let toggles: Vec<_> = host
                    .node
                    .get()
                    .map(|n| {
                        devices.iter().filter_map(|d| n.phone_toggles(d.id).map(|t| (d.id, t))).collect()
                    })
                    .unwrap_or_default();
                let send_queue =
                    host.node.get().map(|n| n.send_queue(None).unwrap_or_default()).unwrap_or_default();
                // A device's coming online may be among what was lost: the
                // links are given again, so pages refresh and a real connect
                // still counts as one.
                let links_missed = links.missed(&devices);
                host.hub.update(|s| {
                    let mut changes = s.set_devices(devices);
                    for (id, t) in toggles {
                        changes |= s.set_toggles(id, Some(t));
                    }
                    changes |= s.set_send_queue(send_queue);
                    changes
                });
                // One of them may have been unpaired.
                keep_apps_of_paired(host);
                for event in links_missed {
                    dispatch(host, &mut links, &event, true);
                }
                // Transfers, rings and pairing only ever come as events.
                if let Some(node) = host.node.get() {
                    for event in given.missed(node.latest_state()) {
                        dispatch(host, &mut links, &event, true);
                    }
                }
            }
            Err(RecvError::Closed) => return,
        }
    }
}

/// Apps of devices that aren't paired any more leave the notification settings. Not when the
/// devices can't be read, which looks like there are none.
fn keep_apps_of_paired(host: &CoreHost) {
    if let Some(Ok(devices)) = host.node.get().map(|node| node.paired_devices()) {
        let paired: Vec<_> = devices.iter().map(|d| d.id).collect();
        host.hub.update(|s| s.keep_apps_of(&paired));
    }
}

/// A part of the app that follows the core's events, by the name the log gives it.
type Follower = (&'static str, fn(&nectarlink_core::NodeEvent));

/// Everything that follows the core's events, in the order it's told, up to
/// what also hears how a link changed (see [`dispatch`]).
const FOLLOWERS: &[Follower] = &[
    ("media", crate::media::on_event),
    ("toasts", crate::notifications::update_toasts),
    ("clipboard", crate::clipboard::on_event),
    ("photos", crate::photos::on_event),
    ("photo_backup", crate::photo_backup::on_event),
    ("texts_backup", crate::texts_backup::on_event),
    ("contacts_backup", crate::contacts_backup::on_event),
    ("folder_sync", crate::folder_sync::on_event),
    ("continuity_camera", crate::continuity_camera::on_event),
    ("calls", crate::calls::on_event),
    ("messages", crate::messages::on_event),
    ("phone_picker", crate::phone_picker::on_event),
    ("phone_picture", crate::phone_picture::on_event),
    ("phone_files", crate::phone_files::on_event),
    ("chat", crate::chat::on_event),
    ("badges", crate::badges::on_event),
    ("mirror", crate::mirror::on_event),
    ("mirror_drag", crate::mirror_drag::on_event),
    ("pc_mirror", crate::pc_mirror::on_event),
    ("remote", crate::remote::on_event),
    ("transfers", crate::transfers::on_event),
    ("send_to", crate::send_to::on_event),
    ("battery", crate::battery::on_event),
    ("disconnect_alerts", crate::disconnect_alerts::on_event),
    ("sleepers", crate::sleepers::on_event),
    ("iphone_bridge", crate::iphone_bridge::on_event),
    ("doorbell", crate::doorbell::on_event),
    ("update_relay", crate::update_relay::on_event),
    ("storage", crate::storage::on_event),
    ("pc_storage", crate::pc_storage::on_event),
    ("pc_viewers", crate::pc_viewers::on_event),
    ("webcam", crate::webcam::on_event),
    ("phone_mic", crate::phone_mic::on_event),
    ("report_requests", crate::report_requests::on_event),
    ("wifi_share", crate::wifi_share::on_event),
    ("automations", crate::automations::on_event),
    ("adb_commands", crate::adb_commands::on_event),
];

/// Told after the link changes.
const LATE_FOLLOWERS: &[Follower] = &[
    ("agents", crate::agents::on_event),
    #[cfg(any(windows, target_os = "macos"))]
    ("pointer_out", crate::pointer_out::on_event),
    #[cfg(windows)]
    ("edge_drop", crate::platform::edge_drop::on_event),
    ("home", crate::bridge::home_discovery::on_home_event),
];

/// Tells each of `followers`. One that fails is logged and left out for this
/// event only: the others, and the next events, go on.
fn hand_out(followers: &[Follower], event: &nectarlink_core::NodeEvent) {
    for (name, follow) in followers {
        crate::worker::guard(name, || follow(event));
    }
}

/// Hands one core event to everything in the app that follows it. A
/// `LinkChanged` that only brings a new round-trip time goes to the hub and
/// nowhere else: to every module, `LinkChanged` online means the phone came
/// online or moved. Those that ask it for what they show (texts, calls,
/// Home) check [`link_is_news`] first, so a move to another path on the same
/// session asks nothing. `replayed` events are given again after the app
/// fell behind. A part that fails doesn't stop the rest ([`hand_out`]).
fn dispatch(host: &CoreHost, links: &mut LinkTracker, event: &nectarlink_core::NodeEvent, replayed: bool) {
    let change = match event {
        nectarlink_core::NodeEvent::LinkChanged { device, link } => {
            let session = host.node.get().and_then(|n| n.session_epoch(device));
            let session_before = links.session(device);
            let change = links.observe(*device, link, session, replayed);
            let new_session = matches!((session_before, session), (Some(a), Some(b)) if a != b);
            let same_connection = matches!(change, LinkChange::Moved | LinkChange::RoundTrip)
                && !change.asks_again(new_session, replayed);
            set_link_news(*device, !same_connection);
            Some(change)
        }
        nectarlink_core::NodeEvent::DeviceRemoved(device) => {
            // Gone because it was paired again as a new device: what's kept
            // for it moves there before anything below lets go of it.
            if let Some(node) = host.node.get() {
                crate::replaced::move_kept(node);
            }
            links.forget(device);
            set_link_news(*device, true);
            // An unpaired device leaves the sidebar (#873). Preferences shows
            // and saves that on the UI thread: no file work on this one.
            let id = device.to_string();
            let unpinned = crate::settings::unpin_rail_device(&id);
            // This PC's sound stops waiting for it, and goes to no other phone.
            let was_speaker = crate::pc_audio_stream::speaker_phone() == Some(*device);
            if was_speaker {
                crate::settings::set_stream_pc_audio_to_phone(false);
            }
            if crate::settings::forget_pc_audio_phone(&id) || unpinned || was_speaker {
                host.hub.changed(crate::state::Changes::PREFS);
            }
            None
        }
        _ => None,
    };
    if matches!(
        event,
        nectarlink_core::NodeEvent::QueueChanged
            | nectarlink_core::NodeEvent::QueueDropped { .. }
            | nectarlink_core::NodeEvent::QueueDroppedOnUnpair { .. }
    ) && let Some(node) = self::node()
    {
        let items = node.send_queue(None).unwrap_or_default();
        host.hub.update(|s| s.set_send_queue(items));
    }
    if let nectarlink_core::NodeEvent::Transfer(t) = event
        && t.direction == nectarlink_core::Direction::Incoming
        && matches!(t.state, nectarlink_core::TransferState::Failed(_))
    {
        // The folder may have gone, or stopped taking files.
        RECEIVE_FAILED.store(true, Ordering::Release);
        wake_received_folder();
    }
    if let nectarlink_core::NodeEvent::QueueDroppedOnUnpair { peer_name, dropped_count, .. } = event
        && *dropped_count > 0
    {
        crate::bridge::app::show_message(tr!(
            "CoreHost",
            "%2 is unpaired. Removed from what was waiting to send: %1.",
            dropped_count,
            peer_name
        ));
    }
    // The hub keeps the new number for Devices and the Doctor.
    crate::worker::guard("hub", || crate::notifications::apply(event));
    if change == Some(LinkChange::RoundTrip) {
        return;
    }
    if matches!(event, nectarlink_core::NodeEvent::LinkChanged { link: LinkState::Online { .. }, .. }) {
        notify_online_waiters();
    }
    if matches!(
        event,
        nectarlink_core::NodeEvent::LinkChanged { .. }
            | nectarlink_core::NodeEvent::DeviceAdded(_)
            | nectarlink_core::NodeEvent::DeviceRemoved(_)
            | nectarlink_core::NodeEvent::Capabilities(_)
            | nectarlink_core::NodeEvent::PeerPowerChanged { .. }
            | nectarlink_core::NodeEvent::Proximity { .. }
    ) {
        crate::platform::ble_beacon::wake();
    }
    hand_out(FOLLOWERS, event);
    if let Some(change) = change
        && let nectarlink_core::NodeEvent::LinkChanged { device, .. } = event
    {
        crate::worker::guard("automations", || crate::automations::on_link_change(device, change));
        crate::worker::guard("disconnect_alerts", || {
            crate::disconnect_alerts::on_link_change(*device, change)
        });
    }
    hand_out(LATE_FOLLOWERS, event);
}

/// Where received files go unless the user chose a folder: `Downloads\Nectarlink`.
pub fn default_downloads_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(|| try_host().map(|host| host.data_dir.join("received")))
        // No host yet (unit tests) and no Downloads folder (a bare Linux).
        .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
        .unwrap_or_else(|| std::env::temp_dir().join("received"))
        .join("Nectarlink")
}

/// Where received files go now, and whether the folder the user chose was
/// passed over because it can't take files.
static DOWNLOADS: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);
/// The user was told files go to the default because their folder can't take them.
static TOLD_PASSED_OVER: AtomicBool = AtomicBool::new(false);

/// Where files received from devices go: the folder chosen in Settings, or
/// `Downloads\Nectarlink`. Every receive path asks here.
pub fn downloads_dir() -> PathBuf {
    let known = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(dir, _)| dir.clone());
    known.unwrap_or_else(|| crate::settings::received_folder().unwrap_or_else(default_downloads_dir))
}

/// Use the saved or newly validated choice without probing a network drive
/// on the caller's thread. The watcher checks it as soon as the node starts.
pub fn use_received_folder() {
    publish_folder(crate::settings::received_folder(), false);
}

fn publish_folder(chosen: Option<PathBuf>, passed_over: bool) {
    let mut current = DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner());
    if chosen != crate::settings::received_folder() {
        return;
    }
    let dir = received_destination(chosen, passed_over);
    if passed_over {
        tracing::warn!("the folder chosen for received files can't take files; using the default");
    } else {
        TOLD_PASSED_OVER.store(false, Ordering::Relaxed);
    }
    if let Some(node) = node() {
        node.set_downloads_dir(dir.clone());
    }
    *current = Some((dir, passed_over));
}

fn received_destination(chosen: Option<PathBuf>, passed_over: bool) -> PathBuf {
    chosen.filter(|_| !passed_over).unwrap_or_else(default_downloads_dir)
}

#[test]
fn a_saved_folder_is_used_until_the_watcher_reports_it_unavailable() {
    let missing = tempfile::tempdir().unwrap().path().join("received");
    assert_eq!(received_destination(Some(missing.clone()), false), missing);
    assert_eq!(received_destination(Some(missing), true), default_downloads_dir());
    assert_eq!(received_destination(None, false), default_downloads_dir());
}

/// How often the folder chosen for received files is looked at again.
const RECEIVED_FOLDER_CHECK: Duration = Duration::from_secs(15);

/// Something couldn't be received since the folder was last looked at.
static RECEIVE_FAILED: AtomicBool = AtomicBool::new(false);

/// Whether this look at the chosen folder also tries writing to it: when it's
/// new or just came back, and when something couldn't be received (`failed`).
/// Not now and then: that would keep a disk or a network drive awake.
fn check_writing(failed: bool, last: Option<(&Path, bool)>, chosen: &Path, there: bool) -> bool {
    there && (failed || last.is_none_or(|(dir, was)| dir != chosen || !was))
}

/// Notices the chosen folder going away (a drive unplugged), coming back, or
/// no longer taking files (made read-only), and sends files where they can
/// go. It's looked at while a device is connected, and as soon as one connects
/// or something couldn't be received ([`check_writing`]).
async fn watch_received_folder() {
    // The folder last looked at, whether it was there, and whether it takes files.
    let mut last: Option<(PathBuf, bool, bool)> = None;
    loop {
        // A change of folder wakes the wait below; it keeps the wake-up for a
        // change made while this looks.
        let changed = RECEIVED_FOLDER_WAKE.notified();
        let Some(chosen) = crate::settings::received_folder() else {
            // No folder chosen: nothing to watch until one is.
            last = None;
            changed.await;
            continue;
        };
        // The first look is at once (at startup, or when a folder is chosen).
        // Passed over, it may take files again: that only shows by trying.
        let failed = RECEIVE_FAILED.swap(false, Ordering::AcqRel) || downloads_dir_passed_over();
        look_at_received_folder(chosen, failed, &mut last).await;
        let next = async {
            tokio::time::sleep(RECEIVED_FOLDER_CHECK).await;
            wait_for_online_device().await;
        };
        tokio::select! {
            () = next => {}
            () = changed => {}
        }
    }
}

/// One look at the chosen folder for [`watch_received_folder`].
async fn look_at_received_folder(chosen: PathBuf, failed: bool, last: &mut Option<(PathBuf, bool, bool)>) {
    // A network folder can take a while to answer: not on the runtime's threads.
    let probe = chosen.clone();
    let Ok(there) = tokio::task::spawn_blocking(move || probe.is_dir()).await else { return };
    let usable = if check_writing(failed, last.as_ref().map(|(d, t, _)| (d.as_path(), *t)), &chosen, there) {
        let probe = chosen.clone();
        tokio::task::spawn_blocking(move || crate::settings::folder_is_writable(&probe))
            .await
            .unwrap_or(false)
    } else {
        there && last.as_ref().is_some_and(|(_, _, usable)| *usable)
    };
    *last = Some((chosen.clone(), there, usable));
    // Something to do only when it no longer matches where files go now.
    if usable == downloads_dir_passed_over() {
        publish_folder(Some(chosen), !usable);
        host().hub.changed(Changes::PREFS);
    }
}

/// Whether the folder chosen for received files was passed over.
pub fn downloads_dir_passed_over() -> bool {
    DOWNLOADS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(_, passed_over)| *passed_over)
}

/// True once while the chosen folder is passed over: the user hears it then.
pub fn take_passed_over_notice() -> bool {
    downloads_dir_passed_over() && !TOLD_PASSED_OVER.swap(true, Ordering::Relaxed)
}

/// A folder as the user knows it: from their home folder when it's in it
/// (`Downloads\Nectarlink`), else the whole path.
pub fn folder_label(dir: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rel) = dir.strip_prefix(&home)
        && !rel.as_os_str().is_empty()
    {
        return rel.to_string_lossy().into_owned();
    }
    dir.to_string_lossy().into_owned()
}

/// This PC's hostname, its name unless the user gave it another (#648).
pub fn host_name() -> String {
    hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "PC".into())
}

/// The name this PC goes by: the one the user gave it, or its hostname.
pub fn own_name() -> String {
    let given = crate::settings::own_name();
    let given = given.trim();
    if given.is_empty() { host_name() } else { given.to_owned() }
}

/// Tells connected devices this PC's name now, and shows it here (#648).
pub fn rename_this_pc() {
    let name = this_device().name;
    host().hub.update(|s| match &mut s.status {
        Some(CoreStatus::Ready { name: shown, .. }) if *shown != name => {
            *shown = name.clone();
            Changes::STATUS
        }
        _ => Changes::NONE,
    });
    let Some(node) = node() else { return };
    spawn(async move { node.update_device_info(this_device()).await });
}

/// How this PC presents itself to phones.
fn this_device() -> DeviceInfo {
    let name = own_name();
    DeviceInfo {
        name,
        kind: if crate::platform::is_laptop() { DeviceKind::Laptop } else { DeviceKind::Desktop },
        os: std::env::consts::OS.into(),
        os_ver: crate::platform::os_version(),
        model: None,
        accent: None,
        screen: None,
        install_id: crate::platform::machine_guid().as_deref().and_then(nectarlink_core::install_id_from),
        app: None,
    }
}

/// What tells this NectarLink from another one on this PC: the account it runs in, and
/// the folder it keeps its data in when that isn't the usual one. A reinstall has the
/// same; a second account doesn't, though its install ID is this PC's too.
fn this_account(data_dir: &Path) -> Option<String> {
    let usual = crate::bootstrap::default_data_dir();
    crate::platform::account_id().map(|user| account_name(&user, data_dir, &usual))
}

fn account_name(user: &str, data_dir: &Path, usual: &Path) -> String {
    let full = |dir: &Path| {
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
        // Without a trailing separator; Windows doesn't tell capitals apart.
        let dir = dir.components().collect::<PathBuf>().to_string_lossy().into_owned();
        if cfg!(windows) { dir.to_lowercase() } else { dir }
    };
    let dir = full(data_dir);
    if dir == full(usual) { user.to_owned() } else { format!("{user}\n{dir}") }
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn an_account_is_the_user_and_an_unusual_data_folder() {
        let base = std::env::temp_dir();
        let (usual, other) = (base.join("Nectarlink"), base.join("Another"));
        let name = |user: &str, dir: &Path| account_name(user, dir, &usual);
        // A reinstall: the same user in the usual folder, however it's written.
        assert_eq!(name("1000", &usual), "1000");
        assert_eq!(name("1000", &usual.join("")), "1000");
        // Another user, or this one with another folder, is another account.
        assert_ne!(name("1001", &usual), name("1000", &usual));
        assert_ne!(name("1000", &other), name("1000", &usual));
        assert_eq!(name("1000", &other), name("1000", &other));
        #[cfg(windows)]
        assert_eq!(name("1000", Path::new(&usual.to_string_lossy().to_uppercase())), "1000");
    }

    #[test]
    fn this_account_has_a_name() {
        assert!(this_account(&crate::bootstrap::default_data_dir()).is_some_and(|name| !name.contains('\n')));
    }
}

/// Re-reads physical network adapters and their Wake-on-LAN settings, updates
/// the UI state, and sends updated `pc.wake_info` to connected phones if changed.
pub async fn refresh_wake() {
    // Asks the system about each adapter: not on a thread the connections need (#1803).
    let Ok(wake) = tokio::task::spawn_blocking(crate::platform::wol::query_wake_status).await else { return };
    let info = wake.info.clone();
    // With no adapter up (Wi-Fi dropping as the PC goes to sleep, a network
    // change in progress) there's nothing to read, not a PC that can't be
    // woken: phones keep the addresses they have, which they need most then.
    let any_up = !wake.adapters.is_empty();
    host().hub.update(|s| s.set_wake(wake));
    if any_up && let Some(node) = node() {
        node.set_wake_info(info).await;
    }
}

/// Last `pc_active` toggle value sent to one peer and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PcActiveSent {
    active: bool,
    at: std::time::Instant,
}

const PC_ACTIVE_LEGACY_REFRESH: Duration = Duration::from_secs(30);

/// Decides what `pc_active` value (if any) to send to one online peer.
///
/// - Phones advertising `toggles.pc_active.opt_in` receive nothing while
///   `toggles.pc_active.want` is absent (or a single `false` if `true` was
///   previously sent), and transition-only updates while `want` is present.
/// - Older phones without `opt_in` keep the legacy 30 s lease refresh so their
///   65 s expiry timer does not lapse while the user is at the PC.
fn next_pc_active_send(
    active: bool,
    opt_in: bool,
    want: bool,
    last: Option<PcActiveSent>,
    now: std::time::Instant,
) -> Option<bool> {
    if opt_in {
        if !want {
            return matches!(last, Some(prev) if prev.active).then_some(false);
        }
        return match last {
            None => active.then_some(true),
            Some(prev) if prev.active != active => Some(active),
            Some(_) => None,
        };
    }
    match last {
        None => active.then_some(true),
        Some(prev) if prev.active != active => Some(active),
        Some(prev) if active && now.saturating_duration_since(prev.at) >= PC_ACTIVE_LEGACY_REFRESH => {
            Some(true)
        }
        _ => None,
    }
}

/// Stops the node (telling connected devices) and the runtime.
pub fn shutdown() {
    let Some(host) = HOST.get() else { return };
    // Its timers stopped too, so the limit below would never pass.
    if crate::core_stop::stopped() {
        tracing::info!("the core had stopped; nothing to shut down");
        return;
    }
    if let Some(node) = host.node.get().cloned() {
        let done =
            host.runtime.block_on(async { tokio::time::timeout(SHUTDOWN_TIMEOUT, node.shutdown()).await });
        if done.is_err() {
            tracing::warn!("core shutdown timed out");
        }
    }
}

#[cfg(test)]
mod idle_runtime_tests {
    #[test]
    fn the_core_s_runtime_can_be_tried_first() {
        super::check_runtime().unwrap();
    }

    #[test]
    fn what_an_idle_runtime_is_given_waits_and_never_runs() {
        let runtime = super::idle_runtime().unwrap();
        let task = runtime.spawn(async { tokio::time::sleep(std::time::Duration::from_secs(1)).await });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!task.is_finished(), "no timer, so running it would have failed");
    }
}

#[cfg(test)]
mod received_folder_tests {
    use super::check_writing;

    #[test]
    fn the_received_folder_is_written_to_only_when_there_is_a_reason() {
        let d = std::path::Path::new("D:/Received");
        let other = std::path::Path::new("E:/Elsewhere");
        // Not there: nothing to write to.
        assert!(!check_writing(true, Some((d, true)), d, false));
        // New, or just back: checked at once.
        assert!(check_writing(false, None, d, true));
        assert!(check_writing(false, Some((d, false)), d, true));
        assert!(check_writing(false, Some((other, true)), d, true));
        // Otherwise only after something couldn't be received.
        assert!(!check_writing(false, Some((d, true)), d, true));
        assert!(check_writing(true, Some((d, true)), d, true));
    }
}

#[cfg(test)]
mod follower_tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use nectarlink_core::NodeEvent;

    #[test]
    fn a_part_that_fails_doesnt_keep_events_from_the_others() {
        static HEARD: AtomicUsize = AtomicUsize::new(0);
        fn fails(_: &NodeEvent) {
            panic!("on purpose");
        }
        fn hears(_: &NodeEvent) {
            HEARD.fetch_add(1, Ordering::SeqCst);
        }
        for _ in 0..2 {
            super::hand_out(
                &[("first", hears), ("broken", fails), ("last", hears)],
                &NodeEvent::QueueChanged,
            );
        }
        assert_eq!(HEARD.load(Ordering::SeqCst), 4);
    }
}

#[cfg(test)]
mod link_news_tests {
    use super::*;

    #[test]
    fn a_move_on_the_same_connection_is_not_news_until_something_new_comes() {
        // Its own device, so other tests sharing the list don't interfere.
        let phone = nectarlink_core::DeviceId([0xB4; 32]);
        assert!(link_is_news(&phone), "a phone never seen is news");
        set_link_news(phone, false);
        assert!(!link_is_news(&phone));
        set_link_news(phone, false);
        set_link_news(phone, true);
        assert!(link_is_news(&phone), "listed once however often it moved");
    }
}

#[cfg(test)]
mod wake_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    #[tokio::test]
    async fn a_wake_between_the_look_and_the_wait_is_not_lost() {
        let wake = Notify::new();
        let looks = AtomicUsize::new(0);
        // The state changes and wakes its waiters right after the first look,
        // before the wait: a wake-up registered only after the look would miss
        // it, and with `notify_waiters` nothing is kept for later.
        let waited = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            wait_until(&wake, || {
                if looks.fetch_add(1, Ordering::SeqCst) == 0 {
                    wake.notify_waiters();
                    false
                } else {
                    true
                }
            }),
        )
        .await;
        assert!(waited.is_ok(), "the wake-up was lost");
        assert_eq!(looks.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn waiting_ends_at_once_when_ready_and_on_a_later_wake() {
        let wake = std::sync::Arc::new(Notify::new());
        wait_until(&wake, || true).await;

        let ready = std::sync::Arc::new(AtomicBool::new(false));
        let (w, r) = (wake.clone(), ready.clone());
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            r.store(true, Ordering::SeqCst);
            w.notify_waiters();
        });
        let waited = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            wait_until(&wake, || ready.load(Ordering::SeqCst)),
        )
        .await;
        assert!(waited.is_ok());
    }
}

#[cfg(test)]
mod pc_active_tests {
    use super::*;

    #[test]
    fn opt_in_phone_with_quiet_off_gets_no_heartbeats() {
        let t0 = std::time::Instant::now();
        assert_eq!(next_pc_active_send(true, true, false, None, t0), None);
        assert_eq!(next_pc_active_send(false, true, false, None, t0), None);
        // Turning quiet off after `true` was sent sends one `false`, then stops.
        let prev = Some(PcActiveSent { active: true, at: t0 });
        assert_eq!(next_pc_active_send(true, true, false, prev, t0 + Duration::from_secs(60)), Some(false));
        let cleared = Some(PcActiveSent { active: false, at: t0 + Duration::from_secs(60) });
        assert_eq!(next_pc_active_send(true, true, false, cleared, t0 + Duration::from_secs(120)), None);
    }

    #[test]
    fn opt_in_phone_with_quiet_on_gets_transitions_only() {
        let t0 = std::time::Instant::now();
        assert_eq!(next_pc_active_send(false, true, true, None, t0), None);
        assert_eq!(next_pc_active_send(true, true, true, None, t0), Some(true));
        let sent_true = Some(PcActiveSent { active: true, at: t0 });
        // Still active an hour later: no 30 s wakeups.
        assert_eq!(next_pc_active_send(true, true, true, sent_true, t0 + Duration::from_secs(3600)), None);
        // Going idle sends `false` once.
        assert_eq!(
            next_pc_active_send(false, true, true, sent_true, t0 + Duration::from_secs(3600)),
            Some(false)
        );
        let sent_false = Some(PcActiveSent { active: false, at: t0 + Duration::from_secs(3600) });
        assert_eq!(next_pc_active_send(false, true, true, sent_false, t0 + Duration::from_secs(7200)), None);
        assert_eq!(
            next_pc_active_send(true, true, true, sent_false, t0 + Duration::from_secs(7200)),
            Some(true)
        );
    }

    #[test]
    fn legacy_phone_keeps_30s_lease_refresh() {
        let t0 = std::time::Instant::now();
        assert_eq!(next_pc_active_send(false, false, false, None, t0), None);
        assert_eq!(next_pc_active_send(true, false, false, None, t0), Some(true));
        let sent_true = Some(PcActiveSent { active: true, at: t0 });
        assert_eq!(next_pc_active_send(true, false, false, sent_true, t0 + Duration::from_secs(15)), None);
        assert_eq!(
            next_pc_active_send(true, false, false, sent_true, t0 + Duration::from_secs(30)),
            Some(true)
        );
        assert_eq!(
            next_pc_active_send(false, false, false, sent_true, t0 + Duration::from_secs(15)),
            Some(false)
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn macos_advertises_only_supported_capabilities() {
        let caps = compute_capabilities(None);
        // Ensure unsupported features on macOS are never advertised
        assert!(caps.contains(&nectarlink_core::MIRROR_VIEW.into()), "macOS must advertise mirror.view");
        assert!(caps.contains(&nectarlink_core::MIRROR_LISTEN.into()), "macOS must advertise mirror.listen");
        assert!(
            caps.contains(&nectarlink_core::MIRROR_AUDIO_OPUS.into()),
            "macOS plays the phone's sound as Opus too"
        );
        assert!(!caps.contains(&"media.control".into()), "macOS must not advertise media.control");
        assert_eq!(
            caps.contains(&nectarlink_core::WEBCAM_VIRTUAL.into()),
            crate::platform::vcam::is_available(),
            "macOS must advertise camera.virtual only when the virtual camera extension is available"
        );
        assert_eq!(
            caps.contains(&nectarlink_core::WEBCAM_SCREEN.into()),
            crate::platform::vcam::is_available(),
            "macOS must advertise camera.screen whenever camera.virtual is available"
        );
        assert!(caps.contains(&nectarlink_core::RECORDER.into()), "macOS must advertise recorder");
        assert!(
            !caps.contains(&nectarlink_core::DECK_ACTIONS.into()),
            "macOS must not advertise deck.actions"
        );
        assert!(
            !caps.contains(&nectarlink_core::MEDIA_STREAM.into()),
            "macOS must not advertise media.stream"
        );
        assert!(caps.contains(&nectarlink_core::MIC_LISTEN.into()), "macOS must advertise mic.listen");
        assert!(
            caps.contains(&nectarlink_core::PC_SCREEN_OFF.into()),
            "macOS must advertise pc.power.screen-off (pmset displaysleepnow)"
        );
        assert!(
            !caps.contains(&nectarlink_core::PC_RESTART.into()),
            "macOS must not advertise pc.power.restart"
        );
        assert!(!caps.contains(&nectarlink_core::PC_WAKE.into()), "macOS must not advertise pc.wake");

        // Ensure supported features on macOS are advertised
        assert!(caps.contains(&"pc.power".into()));
        assert!(caps.contains(&nectarlink_core::PHOTOS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::CAMERA_CONTINUITY.into()));
        assert!(caps.contains(&nectarlink_core::CALLS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::CALLS_SILENCED.into()));
        assert!(caps.contains(&nectarlink_core::CONTACTS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::SMS_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::TOGGLES_SHOW.into()));
        assert!(caps.contains(&nectarlink_core::PC_AUDIO.into()));
        assert!(caps.contains(&nectarlink_core::STORAGE_MOUNT.into()));
        assert!(caps.contains(&nectarlink_core::STORAGE_READ.into()));
        assert!(!caps.contains(&nectarlink_core::STORAGE_WRITE.into()), "a PC's folders are read only");
        assert!(
            caps.contains(&nectarlink_core::MIRROR_POINTER.into()),
            "macOS must advertise mirror.pointer"
        );
        assert!(
            !caps.contains(&nectarlink_core::INPUT_INJECT.into()),
            "macOS must not advertise input.inject until remote_input is enabled for a device"
        );
        assert!(
            !caps.contains(&nectarlink_core::INPUT_GESTURES.into()),
            "macOS must not advertise input.gestures"
        );
    }
}

/// The capability IDs this PC advertises, pinned as the strings phones and
/// other PCs see. Each OS's list is checked on that OS.
#[cfg(test)]
mod capability_tests {
    use super::*;

    /// Advertised first, in this order, on every OS.
    const EVERY_OS: [&str; 23] = [
        "pc.power",
        "clip.write",
        "photos.show",
        "photos.backup",
        "camera.continuity",
        "call.show",
        "call.silenced",
        "contacts.show",
        "sms.show",
        "backup.show",
        "backup.contacts.show",
        "wifi.join",
        "toggles.show",
        "mirror.view",
        "mirror.view.ask",
        "mirror.run",
        "mirror.app_profiles",
        "mirror.listen",
        "mirror.audio.opus",
        "mirror.listen.ask",
        "mirror.volume",
        "mic.listen",
        "recorder",
    ];

    /// What `compute_capabilities` advertises before any device's switches
    /// are read (at start, with no node), built step by step from the same
    /// probes: each ID, its place and what it is offered under.
    fn expected_without_node() -> Vec<String> {
        let mut caps: Vec<&str> = EVERY_OS.to_vec();
        if crate::platform::shell::can_screen_off() {
            caps.push("pc.power.screen-off");
        }
        #[cfg(not(target_os = "macos"))]
        caps.push("bridge.ios");
        #[cfg(target_os = "linux")]
        caps.push("bridge.ios.calls");
        caps.push("doorbell");
        #[cfg(any(windows, target_os = "macos"))]
        caps.push("call.audio.app");
        #[cfg(target_os = "macos")]
        {
            caps.extend(["pc.audio", "pc.audio.outputs", "storage.mount", "storage.read", "beacon.uuid"]);
            if crate::platform::vcam::is_available() {
                caps.extend(["camera.virtual", "camera.screen"]);
            }
            // No device has remote input on yet, so no input.inject.
            caps.extend(["mirror.pointer", "mirror.pointer.edges", "mirror.pointer.motion"]);
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            caps.extend([
                "pc.wake",
                "media.control",
                "storage.mount",
                "storage.read",
                "deck.actions",
                "pc.audio",
                "pc.audio.outputs",
                "pc.brightness",
            ]);
            if crate::platform::radios::available() {
                caps.push("pc.radios");
            }
            caps.extend([
                "mirror.pointer",
                "mirror.pointer.edges",
                "mirror.pointer.motion",
                "pc.power.shutdown",
                "pc.power.restart",
            ]);
            if crate::platform::shell::can_hibernate() {
                caps.push("pc.power.hibernate");
            }
            #[cfg(windows)]
            {
                caps.extend(["camera.virtual", "camera.screen"]);
                // The startup HEVC probe's answer, once it has run.
                if crate::webcam::supports_hevc() {
                    caps.extend(["camera.virtual.hevc", "mirror.decode.hevc"]);
                }
                caps.push("media.stream");
            }
            #[cfg(target_os = "linux")]
            {
                if crate::platform::video_probe::hevc_decode() {
                    caps.push("mirror.decode.hevc");
                }
                if crate::platform::vcam::dll_path().is_some() || crate::platform::vcam::is_registered() {
                    caps.extend(["camera.virtual", "camera.screen"]);
                }
                if crate::platform::window_capture::is_available() && crate::pc_mirror::is_capture_available()
                {
                    caps.push("media.stream");
                }
            }
            // No device's switches are read, so only a sharing already on
            // offers the screen.
            if crate::pc_mirror::is_active()
                && !crate::pc_mirror::is_camera_active()
                && crate::pc_mirror::is_capture_available()
            {
                caps.extend(["mirror.capture", "mirror.capture.sound"]);
                #[cfg(windows)]
                caps.extend(["mirror.displays", "mirror.windows"]);
                #[cfg(target_os = "linux")]
                if crate::pc_mirror::wayland_session() {
                    caps.push("mirror.displays");
                }
            }
            if crate::pc_mirror::is_camera_available() {
                caps.push("mirror.camera");
            }
            // No device has remote input on yet, so no mirror.input and the rest.
            if crate::pc_mirror::is_capture_available() {
                caps.extend(["mirror.capture.pc", "mirror.monitor"]);
                #[cfg(windows)]
                caps.push("mirror.monitor.phone");
                #[cfg(target_os = "linux")]
                if crate::pc_mirror::makes_phone_monitors() {
                    caps.push("mirror.monitor.phone");
                }
            }
        }
        if crate::platform::vcam::is_registered() {
            caps.push("addon.vcam");
        }
        #[cfg(windows)]
        if crate::platform::unlock::is_registered() {
            caps.extend(["unlock.pc", "unlock.pc.from-phone"]);
        }
        #[cfg(target_os = "linux")]
        if crate::platform::phone_unlock::available() {
            caps.push("unlock.linux.pc");
            if crate::platform::phone_unlock::lock_screen_waits() {
                caps.push("unlock.linux.from-phone");
            }
        }
        caps.into_iter().map(str::to_owned).collect()
    }

    #[test]
    fn the_capabilities_advertised_at_start_are_pinned() {
        // With unlock with phone set up, working out the list also starts
        // its pipe, which a test leaves to the app.
        #[cfg(windows)]
        if crate::platform::unlock::is_registered() {
            eprintln!("skipped: unlock with phone is set up on this PC");
            return;
        }
        let caps = compute_capabilities(None);
        assert_eq!(caps[..EVERY_OS.len()], EVERY_OS);
        assert_eq!(caps, expected_without_node());
        let unique: std::collections::BTreeSet<&String> = caps.iter().collect();
        assert_eq!(unique.len(), caps.len(), "an ID is offered twice: {caps:?}");

        // Windows probes for an HEVC decoder once the core is up; when it
        // finds one, the camera and the mirror offer HEVC from then on.
        #[cfg(windows)]
        {
            let hevc = crate::webcam::probe_hevc();
            let caps = compute_capabilities(None);
            assert_eq!(caps.iter().any(|c| c == "camera.virtual.hevc"), hevc);
            assert_eq!(caps.iter().any(|c| c == "mirror.decode.hevc"), hevc);
            assert_eq!(caps, expected_without_node());
        }
    }

    #[test]
    fn the_macos_input_capabilities_are_pinned() {
        let mut off = Vec::new();
        append_macos_input_capabilities(&mut off, false);
        assert_eq!(off, ["mirror.pointer", "mirror.pointer.edges", "mirror.pointer.motion"]);
        let mut on = Vec::new();
        append_macos_input_capabilities(&mut on, true);
        assert_eq!(
            on,
            ["mirror.pointer", "mirror.pointer.edges", "mirror.pointer.motion", "input.inject", "input.hold"]
        );
    }

    /// Offered only once a device's switch allows it, which takes a running
    /// node: the switch and the IDs, as phones see them.
    #[test]
    fn the_capabilities_a_device_switch_turns_on_keep_their_ids() {
        let ids = [
            (nectarlink_core::PC_MIRROR_TOGGLE, "pc_mirror"),
            (nectarlink_core::MIRROR_CAPTURE, "mirror.capture"),
            (nectarlink_core::MIRROR_CAPTURE_SOUND, "mirror.capture.sound"),
            (nectarlink_core::MIRROR_DISPLAYS, "mirror.displays"),
            (nectarlink_core::MIRROR_WINDOWS, "mirror.windows"),
            (nectarlink_core::MIRROR_INPUT, "mirror.input"),
            (nectarlink_core::INPUT_INJECT, "input.inject"),
            (nectarlink_core::INPUT_GAMEPAD, "input.gamepad"),
            (nectarlink_core::INPUT_GESTURES, "input.gestures"),
            (nectarlink_core::INPUT_POSITIONS, "input.positions"),
            (nectarlink_core::INPUT_HOLD, "input.hold"),
            (nectarlink_core::INPUT_MAGNIFIER, "input.magnifier"),
            (nectarlink_core::MIRROR_PEN, "mirror.pen"),
            // Windows, once a phone was let in with the code.
            (nectarlink_core::INPUT_SECURE_DESKTOP, "input.secure_desktop"),
        ];
        for (id, pinned) in ids {
            assert_eq!(id, pinned);
        }
    }

    /// A check `push_switch_capabilities` asked, in the order it asked.
    #[cfg(any(windows, target_os = "linux"))]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Asked {
        Capture,
        #[cfg(target_os = "linux")]
        Wayland,
        Camera,
        Input,
        Gamepad,
        Positions,
        Magnifier,
        Pen,
    }

    /// Answers given in place of this PC's probes, noting what was asked.
    #[cfg(any(windows, target_os = "linux"))]
    #[derive(Default)]
    struct Answers {
        capture: bool,
        #[cfg(target_os = "linux")]
        wayland: bool,
        camera: bool,
        input: bool,
        gamepad: bool,
        positions: bool,
        magnifier: bool,
        pen: bool,
        asked: std::cell::RefCell<Vec<Asked>>,
    }

    #[cfg(any(windows, target_os = "linux"))]
    impl Answers {
        fn all(answer: bool) -> Self {
            Self {
                capture: answer,
                #[cfg(target_os = "linux")]
                wayland: answer,
                camera: answer,
                input: answer,
                gamepad: answer,
                positions: answer,
                magnifier: answer,
                pen: answer,
                asked: Default::default(),
            }
        }

        fn ask(&self, check: Asked, answer: bool) -> bool {
            self.asked.borrow_mut().push(check);
            answer
        }

        fn asked(&self) -> Vec<Asked> {
            self.asked.borrow().clone()
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    impl SwitchChecks for Answers {
        fn capture_available(&self) -> bool {
            self.ask(Asked::Capture, self.capture)
        }

        #[cfg(target_os = "linux")]
        fn wayland_session(&self) -> bool {
            self.ask(Asked::Wayland, self.wayland)
        }

        fn camera_available(&self) -> bool {
            self.ask(Asked::Camera, self.camera)
        }

        fn input_available(&self) -> bool {
            self.ask(Asked::Input, self.input)
        }

        fn gamepad_supported(&self) -> bool {
            self.ask(Asked::Gamepad, self.gamepad)
        }

        fn positions_available(&self) -> bool {
            self.ask(Asked::Positions, self.positions)
        }

        fn magnifier_available(&self) -> bool {
            self.ask(Asked::Magnifier, self.magnifier)
        }

        fn pen_available(&self) -> bool {
            self.ask(Asked::Pen, self.pen)
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn switched(pc_mirror: bool, remote_input: bool, answers: &Answers) -> Vec<String> {
        let mut caps = Vec::new();
        push_switch_capabilities(&mut caps, pc_mirror, remote_input, answers);
        caps
    }

    /// With both switches off, only the webcam may be offered, and only the
    /// webcam and input checks are asked.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn with_no_switch_on_only_the_webcam_is_offered() {
        let answers = Answers::all(true);
        assert_eq!(switched(false, false, &answers), ["mirror.camera"]);
        assert_eq!(answers.asked(), [Asked::Camera, Asked::Input]);

        let answers = Answers::all(false);
        assert!(switched(false, false, &answers).is_empty());
        assert_eq!(answers.asked(), [Asked::Camera, Asked::Input]);
    }

    #[cfg(windows)]
    #[test]
    fn the_pc_mirror_switch_offers_the_screen_where_it_can_be_captured() {
        let answers = Answers { capture: true, ..Answers::default() };
        assert_eq!(
            switched(true, false, &answers),
            ["mirror.capture", "mirror.capture.sound", "mirror.displays", "mirror.windows"]
        );
        assert_eq!(answers.asked(), [Asked::Capture, Asked::Camera, Asked::Input]);

        let answers = Answers { capture: false, ..Answers::default() };
        assert!(switched(true, false, &answers).is_empty());
        assert_eq!(answers.asked(), [Asked::Capture, Asked::Camera, Asked::Input]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_pc_mirror_switch_offers_the_screen_where_it_can_be_captured() {
        // On Wayland the portal picks the monitors, so the phone may pick too.
        let answers = Answers { capture: true, wayland: true, ..Answers::default() };
        assert_eq!(
            switched(true, false, &answers),
            ["mirror.capture", "mirror.capture.sound", "mirror.displays"]
        );
        assert_eq!(answers.asked(), [Asked::Capture, Asked::Wayland, Asked::Camera, Asked::Input]);

        let answers = Answers { capture: true, wayland: false, ..Answers::default() };
        assert_eq!(switched(true, false, &answers), ["mirror.capture", "mirror.capture.sound"]);

        // Nothing to capture: the Wayland session isn't asked.
        let answers = Answers { capture: false, wayland: true, ..Answers::default() };
        assert!(switched(true, false, &answers).is_empty());
        assert_eq!(answers.asked(), [Asked::Capture, Asked::Camera, Asked::Input]);
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn the_remote_input_switch_offers_input_where_it_can_be_injected() {
        let answers = Answers {
            input: true,
            gamepad: true,
            positions: true,
            magnifier: true,
            pen: true,
            ..Answers::default()
        };
        assert_eq!(
            switched(false, true, &answers),
            [
                "mirror.input",
                "input.inject",
                "input.gamepad",
                "input.gestures",
                "input.positions",
                "input.hold",
                "input.magnifier",
                "mirror.pen"
            ]
        );
        assert_eq!(
            answers.asked(),
            [Asked::Camera, Asked::Input, Asked::Gamepad, Asked::Positions, Asked::Magnifier, Asked::Pen]
        );

        // Gestures come with input; the gamepad, keys by position, magnifier and pen
        // only where they work.
        let answers = Answers { input: true, ..Answers::default() };
        assert_eq!(switched(false, true, &answers), ["mirror.input", "input.inject", "input.gestures"]);

        // No way to inject input: nothing, and the extras aren't asked.
        let answers =
            Answers { input: false, gamepad: true, magnifier: true, pen: true, ..Answers::default() };
        assert!(switched(false, true, &answers).is_empty());
        assert_eq!(answers.asked(), [Asked::Camera, Asked::Input]);
    }

    /// Everything on: the screen, then the webcam, then input, in that order.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn everything_switched_on_keeps_its_order() {
        let answers = Answers::all(true);
        let mut expected = vec!["mirror.capture", "mirror.capture.sound", "mirror.displays"];
        #[cfg(windows)]
        expected.push("mirror.windows");
        expected.extend([
            "mirror.camera",
            "mirror.input",
            "input.inject",
            "input.gamepad",
            "input.gestures",
            "input.positions",
            "input.hold",
            "input.magnifier",
            "mirror.pen",
        ]);
        assert_eq!(switched(true, true, &answers), expected);
        let mut asked = vec![Asked::Capture];
        #[cfg(target_os = "linux")]
        asked.push(Asked::Wayland);
        asked.extend([
            Asked::Camera,
            Asked::Input,
            Asked::Gamepad,
            Asked::Positions,
            Asked::Magnifier,
            Asked::Pen,
        ]);
        assert_eq!(answers.asked(), asked);
    }

    /// This PC's own answers, with both switches off and no sharing on, give
    /// what `compute_capabilities` offers at start between the probes before
    /// and the add-on after: at most the webcam.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn this_pcs_answers_with_no_switch_on_offer_at_most_the_webcam() {
        let mut caps = Vec::new();
        push_switch_capabilities(&mut caps, false, false, &SystemChecks);
        let webcam = crate::pc_mirror::is_camera_available();
        assert_eq!(caps, if webcam { vec!["mirror.camera".to_owned()] } else { Vec::new() });
    }
}
