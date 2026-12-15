// SPDX-License-Identifier: GPL-3.0-or-later
//! A phone's screen on this PC (docs/protocol/mirror.md): asks the phone,
//! decodes its video on a thread of its own and hands each picture to the
//! mirror window's `VideoView`. Only the newest picture is shown; when the
//! decoder falls behind or loses its place, the phone is asked for a
//! keyframe. The phone's sound, when it sends it, plays on the PC's
//! speakers.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};

use cxx_qt_lib::{QList, QString, QStringList, QUrl};
use nectarlink_core::{
    DeviceId, Error, LinkState, MIRROR_SCREEN, MirrorAudioConfig, MirrorConfig, MirrorSink, MirrorStart,
    NodeEvent,
};

use crate::{
    bridge::{
        app::{describe, show_message},
        native::ffi,
    },
    core_host,
    platform::{
        audio_out::Player,
        h264::{Decoder, to_bgrx},
        image::{Bitmap, encode_png},
        mp4::{MirrorRecorder, VideoCodec, can_record, local_timestamp_filename, merge_sps_pps},
        toast::{self, Toast},
    },
    state::Changes,
    transfers::{ACTION_OPEN, ACTION_SHOW, TOAST_GROUP},
};

/// How sharp the screen and app windows are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Balanced,
    Sharper,
    Smoother,
    /// Balanced, stepped down (1, 2) while this PC can't keep up and back up
    /// once it does (#464, #523).
    Adaptive(u8),
}

impl Quality {
    pub fn parse(name: &str) -> Quality {
        match name {
            "sharper" => Quality::Sharper,
            "smoother" => Quality::Smoother,
            "adaptive" => Quality::Adaptive(0),
            _ => Quality::Balanced,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Quality::Balanced => "balanced",
            Quality::Sharper => "sharper",
            Quality::Smoother => "smoother",
            Quality::Adaptive(_) => "adaptive",
        }
    }

    /// The quality to ask `device` for now: Adaptive at the step it's on.
    fn for_device(self, device: &DeviceId) -> Quality {
        match self {
            Quality::Adaptive(_) => Quality::Adaptive(adaptive::level(device)),
            other => other,
        }
    }
}

/// The whole screen's size and bitrate. The frame rate stays, as recording relies
/// on it. Over the relay it's always Balanced, which may be the phone's mobile data.
fn screen_options(quality: Quality, on_relay: bool) -> MirrorStart {
    match (quality, on_relay) {
        (Quality::Sharper, false) => MirrorStart { max_size: 4096, bitrate: 20_000_000, ..OPTIONS },
        (Quality::Smoother | Quality::Adaptive(1), false) => {
            MirrorStart { max_size: 1280, bitrate: 4_000_000, ..OPTIONS }
        }
        (Quality::Adaptive(2..), false) => MirrorStart { max_size: 960, bitrate: 2_000_000, ..OPTIONS },
        _ => OPTIONS,
    }
}

fn app_options(quality: Quality, on_relay: bool) -> MirrorStart {
    let options = screen_options(quality, on_relay);
    // App displays are limited to 1920 pixels by Android's app-window path.
    MirrorStart { max_size: options.max_size.min(OPTIONS.max_size), ..options }
}

/// The frame rate chosen in Settings (#442). Over the relay it stays at
/// most 60: more frames there only queue up behind each other.
fn with_frame_rate(options: MirrorStart, on_relay: bool) -> MirrorStart {
    let fps = crate::settings::mirror_fps();
    MirrorStart { fps: if on_relay { fps.min(OPTIONS.fps) } else { fps }, ..options }
}

fn on_relay(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.devices.iter().any(|d| {
            d.id == *device
                && matches!(
                    d.link,
                    nectarlink_core::LinkState::Online { path: nectarlink_core::ConnectionPath::Relay, .. }
                )
        })
    })
}

/// Whether a stream that ended should be asked for again at Balanced: Sharper or
/// Smoother was asked for, the phone started, and no picture ever came, which is
/// how a phone's encoder refusing that size looks from here.
fn retry_at_balanced(unproven: bool, showing: bool) -> bool {
    unproven && showing
}

/// Phones asked for a quality other than Balanced that haven't sent a picture yet.
static UNPROVEN_QUALITY: Mutex<Option<std::collections::HashSet<DeviceId>>> = Mutex::new(None);

fn set_unproven(device: DeviceId, unproven: bool) -> bool {
    let mut set = UNPROVEN_QUALITY.lock().unwrap_or_else(|e| e.into_inner());
    let set = set.get_or_insert_with(Default::default);
    if unproven { !set.insert(device) } else { set.remove(&device) }
}

/// What the PC asks for: the phone scales its screen to fit.
const OPTIONS: MirrorStart = MirrorStart {
    max_size: 1920,
    fps: 60,
    bitrate: 8_000_000,
    audio: true,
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
/// A short burst, rather than seconds of old frames behind the user's input.
const BACKLOG: usize = 8;
/// How often decode times are logged.
const STATS_EVERY: Duration = Duration::from_secs(10);
/// Even while it's behind, the decoder shows a picture at least this often:
/// skipping every one froze the window on its last picture (#125).
const SHOW_AT_LEAST_EVERY: Duration = Duration::from_millis(200);
/// How long an in-window status notice stays visible.
const NOTICE_DURATION: Duration = Duration::from_secs(3);
/// How long guidance shown after clicking "Notify phone" stays visible.
const CONTROL_NOTICE_DURATION: Duration = Duration::from_secs(8);
/// `perm.ask` target sent by "Notify phone" so Android posts a high-priority
/// notification that opens Settings > System & power (`PermissionAsks.kt`).
const CONTROL_ASK_WHAT: &str = "power";
/// "Notify phone" also runs on every click and wheel tick over a picture the
/// phone won't let us control, so the phone is asked at most this often.
const CONTROL_ASK_EVERY: Duration = Duration::from_secs(30);
/// When each phone was last asked to turn on control (#1312).
static LAST_CONTROL_ASK: Mutex<Option<HashMap<DeviceId, Instant>>> = Mutex::new(None);

/// Whether `device` may be asked again now, noting the ask if so.
fn control_ask_due(device: DeviceId, now: Instant) -> bool {
    let mut last = LAST_CONTROL_ASK.lock().unwrap_or_else(|e| e.into_inner());
    let map = last.get_or_insert_with(HashMap::new);
    if map.get(&device).is_some_and(|at| now.duration_since(*at) < CONTROL_ASK_EVERY) {
        return false;
    }
    map.insert(device, now);
    true
}

const _: () = assert!(CONTROL_NOTICE_DURATION.as_secs() > NOTICE_DURATION.as_secs());
/// How long the notice that says why the phone's screen is off, and how to
/// get it back, stays up (#1424).
const SCREEN_OFF_NOTICE_DURATION: Duration = Duration::from_secs(8);

/// A mirroring on this PC: a phone and the session, 0 for its screen,
/// others for its apps in windows of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Window {
    pub device: DeviceId,
    pub session: u32,
}

impl Window {
    pub fn screen(device: DeviceId) -> Window {
        Window { device, session: MIRROR_SCREEN }
    }

    /// Its name for QML and for `VideoView`'s stream: `<device>/<session>`.
    pub fn key(&self) -> String {
        format!("{}/{}", self.device, self.session)
    }

    pub fn parse(key: &str) -> Option<Window> {
        let (device, session) = key.split_once('/')?;
        Some(Window { device: device.parse().ok()?, session: session.parse().ok()? })
    }
}

/// Where a mirroring stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for the phone (its user agreeing to share the screen, or the
    /// app starting).
    Asking,
    Showing,
    /// It ended; the reason for the window, if any.
    Ended(Option<String>),
}

/// A mirroring the PC asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub phase: Phase,
    /// For an app window: the app's name, and its package.
    pub app: Option<String>,
    pub pkg: Option<String>,
    /// Stopped to start again (flexible display turned off): its stream's
    /// end starts it again instead of ending the window.
    pub restarting: bool,
    /// The newest notification (its key) clicked while the app window was
    /// starting, to open in it once it shows (#879).
    pending_notification: Option<String>,
}

/// A phone's apps that open in windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Apps {
    Loading,
    Ready(Vec<App>),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub pkg: String,
    pub label: String,
    /// The icon, saved for QML.
    pub icon: Option<PathBuf>,
    /// Secondary Android user profile (`None` for the main user `0`).
    pub user_id: Option<u32>,
    /// Secondary profile kind (`"work"` or `"clone"`), or `None` for main user.
    pub profile_kind: Option<String>,
    /// Turned off on the phone: it only turns on again (#762). Never saved,
    /// and never offered to open.
    pub off: bool,
}

/// Every app of a phone's main user, for System apps on the Apps page
/// (#762). Kept in memory only, never saved: the whole list says a lot about
/// the phone's user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllApps {
    Loading,
    Ready(Vec<ListedApp>),
    Failed(String),
}

/// One app of a phone's full list (`mirror.apps.all`), with what the
/// phone says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedApp {
    /// The app, with the icon saved for it by the usual list, if any.
    pub app: App,
    /// Came with the phone: removed for the user and restored, never uninstalled.
    pub system: bool,
    /// Removed for the phone's user: a preinstalled app the phone keeps a
    /// copy of, or an app uninstalled with its data kept.
    pub removed: bool,
    /// No icon on the phone's home screen: it doesn't open in a window.
    pub no_launcher: bool,
}

impl App {
    /// Canonical key identifying this app (and profile when cloned).
    pub fn key(&self) -> String {
        nectarlink_core::app_key(&self.pkg, self.user_id)
    }
}

/// Remembered window position and size on this PC for an app window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WindowGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct SavedWindows {
    /// Keyed by `<device>/<pkg>`.
    #[serde(default)]
    geometry: HashMap<String, WindowGeometry>,
    /// Keyed by `<device>`, most recently opened `pkg` first.
    #[serde(default)]
    recent: HashMap<String, Vec<String>>,
    /// `<device>/<pkg>` of app windows kept at the phone's resolution (flexible
    /// display off): their display doesn't follow the window's size.
    #[serde(default)]
    fixed: HashSet<String>,
    /// `<device>/<pkg>` to how big the app draws in its window, in percent
    /// (Ctrl + mouse wheel); missing is 100.
    #[serde(default)]
    zoom: HashMap<String, u32>,
    /// `<device>/<pkg>` (or `<device>/#screen`) shown with light and dark
    /// swapped, for apps with no dark mode of their own.
    #[serde(default)]
    dark: HashSet<String>,
}

impl SavedWindows {
    fn path() -> PathBuf {
        core_host::host().data_dir.join("app-windows.json")
    }

    fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let path = Self::path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }
}

/// Per-device app list cache paired with a monotonic version counter bumped on
/// every insert or removal so the Qt bridge skips cloning and re-serializing
/// unchanged app lists.
#[derive(Debug)]
struct AppCache<T> {
    by_device: HashMap<DeviceId, T>,
    version: u64,
}

impl<T> Default for AppCache<T> {
    fn default() -> Self {
        Self { by_device: HashMap::new(), version: 0 }
    }
}

impl<T> AppCache<T> {
    fn get(&self, device: &DeviceId) -> Option<&T> {
        self.by_device.get(device)
    }

    fn contains_key(&self, device: &DeviceId) -> bool {
        self.by_device.contains_key(device)
    }

    fn insert(&mut self, device: DeviceId, value: T) {
        self.by_device.insert(device, value);
        self.version = self.version.wrapping_add(1);
    }

    fn remove(&mut self, device: &DeviceId) {
        if self.by_device.remove(device).is_some() {
            self.version = self.version.wrapping_add(1);
        }
    }

    fn version(&self) -> u64 {
        self.version
    }
}

#[derive(Debug)]
struct State {
    windows: HashMap<Window, Shown>,
    /// See [`take_focus_request`].
    focus_requested: Option<Window>,
    /// Most recently focused or interacted-with mirror window.
    active_window: Option<Window>,
    /// Last clipboard text synced on window focus so unchanged text isn't resent.
    last_focus_clip: Option<String>,
    /// Phones whose sound is coming in.
    sound: HashSet<DeviceId>,
    /// Phones kept awake while mirroring (their screen or app windows).
    stay_awake: HashSet<DeviceId>,
    /// Phones whose physical screen is turned off while mirroring (their
    /// screen or app windows); cleared when the last window closes.
    screen_off: HashSet<DeviceId>,
    /// Phones whose screen started off this mirroring because Keep phone
    /// screen off is on for them, not yet told in a window (#1424): the first
    /// window that shows says so, once.
    kept_off_unsaid: HashSet<DeviceId>,
    /// Phone currently receiving PC keyboard input without screen mirroring.
    keyboard_device: Option<DeviceId>,
    /// Short transient feedback notices per mirror window: `(text, shown_until, token)`.
    notices: HashMap<Window, (String, Instant, u64)>,
    /// Why the phone ended a window (`NodeEvent::MirrorEnded`), shown once it ends.
    end_reasons: HashMap<Window, String>,
    apps: AppCache<Apps>,
    /// Every app of a phone, once System apps was turned on for it (#762).
    all_apps: AppCache<AllApps>,
    saved: SavedWindows,
}

impl State {
    /// Sets what `device`'s screen starts as, unless a window is already open.
    fn reset_screen_off(&mut self, device: &DeviceId) {
        let kept = crate::settings::keep_screen_off_phones().contains(&device.to_string());
        self.start_screen_off(device, kept);
    }

    /// [`reset_screen_off`](Self::reset_screen_off) for a phone whose screen
    /// is `kept` off in Settings or not. Only a new mirroring starts from the
    /// setting: one already going keeps what it has, so a screen lit on the
    /// phone stays lit when another window of that phone opens (#1424).
    fn start_screen_off(&mut self, device: &DeviceId, kept: bool) {
        if self.mirroring(device) {
            return;
        }
        if kept {
            self.screen_off.insert(*device);
            self.kept_off_unsaid.insert(*device);
        } else {
            self.screen_off.remove(device);
            self.kept_off_unsaid.remove(device);
        }
    }

    /// The phone's last window closed, or the phone went: its mirroring's
    /// screen setting goes with it.
    fn end_screen_off(&mut self, device: &DeviceId) {
        self.screen_off.remove(device);
        self.kept_off_unsaid.remove(device);
    }

    /// A window of `device` ended: its mirroring's screen setting goes once
    /// none is left open or opening.
    fn window_ended(&mut self, device: &DeviceId) {
        if !self.mirroring(device) {
            self.end_screen_off(device);
        }
    }

    /// Whether a window of `device` that just showed says its screen is off
    /// because Settings keeps it off: the first one of this mirroring only,
    /// and only while it still is.
    fn take_kept_off_notice(&mut self, device: &DeviceId) -> bool {
        self.kept_off_unsaid.remove(device) && self.screen_off.contains(device)
    }

    /// The phone lit its own screen (#1424): it stays on for the rest of this
    /// mirroring, whatever Settings keeps. True when it was off here.
    fn lit_on_phone(&mut self, device: &DeviceId) -> bool {
        self.kept_off_unsaid.remove(device);
        self.screen_off.remove(device)
    }

    /// Whether `device` has a window open or opening (the screen or an app).
    fn mirroring(&self, device: &DeviceId) -> bool {
        self.windows
            .iter()
            .any(|(w, shown)| w.device == *device && matches!(shown.phase, Phase::Asking | Phase::Showing))
    }

    /// Whether `device` has an app window open (asked for or showing), or
    /// its screen's window when `screen`.
    fn has_window(&self, device: &DeviceId, screen: bool) -> bool {
        self.windows.iter().any(|(w, shown)| {
            w.device == *device
                && (w.session == MIRROR_SCREEN) == screen
                && matches!(shown.phase, Phase::Asking | Phase::Showing)
        })
    }
}

/// The phone's sound comes with its app windows (#121): it starts with the
/// first one and stops with the last, unless the screen's window has it.
fn follow_app_windows(device: DeviceId) {
    let (apps, screen) = state(|s| (s.has_window(&device, false), s.has_window(&device, true)));
    crate::phone_sound::for_app_windows(device, apps && !screen);
}

impl Default for State {
    fn default() -> Self {
        Self {
            windows: HashMap::new(),
            focus_requested: None,
            active_window: None,
            last_focus_clip: None,
            sound: HashSet::new(),
            stay_awake: HashSet::new(),
            screen_off: HashSet::new(),
            kept_off_unsaid: HashSet::new(),
            keyboard_device: None,
            notices: HashMap::new(),
            end_reasons: HashMap::new(),
            apps: AppCache::default(),
            all_apps: AppCache::default(),
            saved: SavedWindows::load(),
        }
    }
}

/// The user turned the phones' sound off on this PC (until turned on).
static MUTED: AtomicBool = AtomicBool::new(false);
/// The next app window's session.
static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);
/// Monotonic token for auto-clearing window notices.
static NOTICE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
enum LatestFrame {
    Cpu {
        width: u32,
        height: u32,
        bgrx: Arc<Vec<u8>>,
    },
    #[cfg(windows)]
    Gpu(crate::platform::gpu_video::GpuScreenshotTarget),
}

impl LatestFrame {
    fn dimensions(&self) -> (u32, u32) {
        match self {
            LatestFrame::Cpu { width, height, .. } => (*width, *height),
            #[cfg(windows)]
            LatestFrame::Gpu(target) => (target.width, target.height),
        }
    }
}

type FrameMap = HashMap<Window, LatestFrame>;

/// Latest displayed frame per window, for instant screenshots.
static FRAMES: Mutex<Option<FrameMap>> = Mutex::new(None);
/// Active MP4 recorders per window.
static RECORDERS: Mutex<Option<HashMap<Window, MirrorRecorder>>> = Mutex::new(None);
/// Fast atomic count of active recorders to skip locking RECORDERS on the 60fps packet/audio hot path.
static ACTIVE_RECORDERS: AtomicUsize = AtomicUsize::new(0);
/// Latest video stream dimensions per window.
static LAST_CONFIG: Mutex<Option<HashMap<Window, (u32, u32)>>> = Mutex::new(None);
/// Latest audio stream format `(rate, channels)` per device.
static LAST_AUDIO_CONFIG: Mutex<Option<HashMap<DeviceId, (u32, u8)>>> = Mutex::new(None);
/// Latest Annex-B SPS/PPS bytes per window so mid-stream recordings have parameter sets immediately.
static LAST_SPS_PPS: Mutex<Option<HashMap<Window, Vec<u8>>>> = Mutex::new(None);
/// Each window's video codec (H.264 unless its config says H.265), for recordings (#393).
static LAST_CODEC: Mutex<Option<HashMap<Window, VideoCodec>>> = Mutex::new(None);

fn codec_of(window: &Window) -> VideoCodec {
    LAST_CODEC
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(window).copied())
        .unwrap_or_default()
}

pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
    core_host::host().hub.changed(Changes::MIRROR);
    // Muted here, it plays on the phone instead (#178).
    let Some(node) = core_host::node() else { return };
    let phones: HashSet<DeviceId> = windows()
        .into_iter()
        .filter(|(window, _)| window.session == MIRROR_SCREEN)
        .map(|(window, _)| window.device)
        .collect();
    core_host::spawn(async move {
        for phone in phones {
            if let Err(e) = node.mirror_sound(phone, !muted).await {
                tracing::debug!(device = %phone.short(), error = %e, "can't move the phone's sound");
            }
        }
    });
}

/// Whether `device`'s sound is coming in.
pub fn has_sound(device: &DeviceId) -> bool {
    state(|s| s.sound.contains(device))
}

/// A phone whose sound is coming in with its screen, if any.
pub fn sound_device() -> Option<DeviceId> {
    state(|s| s.sound.iter().next().copied())
}

fn set_sound(device: DeviceId, on: bool) {
    state(|s| if on { s.sound.insert(device) } else { s.sound.remove(&device) });
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Whether `device` is set to stay awake while mirroring.
pub fn stay_awake(device: &DeviceId) -> bool {
    state(|s| s.stay_awake.contains(device))
}

/// Whether `device`'s physical screen is turned off while mirroring.
pub fn screen_off(device: &DeviceId) -> bool {
    state(|s| s.screen_off.contains(device))
}

/// Toggles keeping the phone awake while mirroring (its screen or app windows).
pub fn set_stay_awake(window: Window, on: bool) {
    let screen_off = state(|s| {
        if on {
            s.stay_awake.insert(window.device);
        } else {
            s.stay_awake.remove(&window.device);
        }
        s.screen_off.contains(&window.device)
    });
    set_notice(
        window,
        if on {
            tr!("Mirror", "Keeping phone awake while mirroring")
        } else {
            tr!("Mirror", "Phone sleep timeout restored")
        },
    );
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_power(window.device, on, screen_off).await {
            tracing::debug!(error = %e, "mirror.power didn't reach the phone");
        }
    });
}

/// Toggles turning the phone's physical screen off while mirroring (its
/// screen or app windows), for this mirroring only: until the phone's last
/// window closes. Only Keep phone screen off in Settings is remembered
/// (#1424): a stray click once kept a phone dark for every mirroring after.
pub fn set_screen_off(window: Window, on: bool) {
    let stay_awake = state(|s| {
        if on {
            s.screen_off.insert(window.device);
        } else {
            s.screen_off.remove(&window.device);
        }
        // Chosen here: nothing left to explain.
        s.kept_off_unsaid.remove(&window.device);
        s.stay_awake.contains(&window.device)
    });
    let kept = crate::settings::keep_screen_off_phones().contains(&window.device.to_string());
    if on && !kept {
        set_notice_for(
            window,
            tr!(
                "Mirror",
                "Phone screen off while this mirror is open. To keep it off every time, turn on Keep phone screen off in this phone's settings."
            ),
            SCREEN_OFF_NOTICE_DURATION,
        );
    } else {
        set_notice(
            window,
            if on {
                tr!("Mirror", "Phone screen turned off")
            } else {
                tr!("Mirror", "Phone screen turned back on")
            },
        );
    }
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_power(window.device, stay_awake, on).await {
            tracing::debug!(error = %e, "mirror.power didn't reach the phone");
        }
    });
}

/// Turns the mirrored phone's screen to landscape or portrait (#473). The
/// phone does it with Elevated and puts its own rotation back afterwards.
pub fn rotate(window: Window, landscape: bool) {
    set_notice(
        window,
        if landscape {
            crate::i18n::tr!("Mirror", "Turning the phone to landscape")
        } else {
            crate::i18n::tr!("Mirror", "Turning the phone to portrait")
        },
    );
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_rotate(window.device, landscape).await {
            tracing::debug!(error = %e, "mirror.rotate didn't reach the phone");
        }
    });
}

/// Saves whether `device`'s screen stays off from the start of each mirroring
/// or app window: Keep phone screen off in Settings > Devices. The toolbar
/// button doesn't set it (#1424).
pub fn remember_screen_off(device: DeviceId, on: bool) {
    let phones = crate::settings::with_keep_screen_off(
        crate::settings::keep_screen_off_phones(),
        &device.to_string(),
        on,
    );
    crate::settings::set_keep_screen_off_phones(phones.clone());
    let saved =
        crate::settings::Settings::update(&core_host::host().data_dir, |s| s.keep_screen_off = phones);
    if let Err(e) = saved {
        tracing::warn!(error = %e, "can't save settings");
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

/// The status banner for `window`, while it's up.
pub fn last_notice(window: &Window) -> String {
    state(|s| {
        s.notices
            .get(window)
            .filter(|(_, until, _)| Instant::now() < *until)
            .map(|(text, _, _)| text.clone())
            .unwrap_or_default()
    })
}

pub(crate) fn set_notice(window: Window, text: impl Into<String>) {
    set_notice_for(window, text, NOTICE_DURATION);
}

fn set_notice_for(window: Window, text: impl Into<String>, duration: Duration) {
    let token = NOTICE_SEQ.fetch_add(1, Ordering::Relaxed);
    state(|s| {
        s.notices.insert(window, (text.into(), Instant::now() + duration, token));
    });
    core_host::host().hub.changed(Changes::MIRROR);
    core_host::spawn(async move {
        tokio::time::sleep(duration).await;
        let cleared = state(|s| {
            if s.notices.get(&window).is_some_and(|(_, _, t)| *t == token) {
                s.notices.remove(&window);
                true
            } else {
                false
            }
        });
        if cleared {
            core_host::host().hub.changed(Changes::MIRROR);
        }
    });
}

fn save_latest_frame(window: Window, width: u32, height: u32, bgrx: Vec<u8>) {
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(window, LatestFrame::Cpu { width, height, bgrx: Arc::new(bgrx) });
}

#[cfg(windows)]
fn save_latest_gpu_frame(window: Window, target: crate::platform::gpu_video::GpuScreenshotTarget) {
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(window, LatestFrame::Gpu(target));
}

fn clear_window_buffers(window: &Window) {
    if let Some(frames) = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        frames.remove(window);
    }
    if let Some(cfg) = LAST_CONFIG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        cfg.remove(window);
    }
    if let Some(sps) = LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        sps.remove(window);
    }
    if let Some(codecs) = LAST_CODEC.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        codecs.remove(window);
    }
}

fn latest_bitmap(window: &Window) -> Option<Bitmap> {
    let frame =
        FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(window).cloned())?;
    match frame {
        LatestFrame::Cpu { width, height, bgrx } => {
            if width == 0 || height == 0 {
                return None;
            }
            let mut bgra = (*bgrx).clone();
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 0xFF;
            }
            Some(Bitmap { width, height, bgra })
        }
        #[cfg(windows)]
        LatestFrame::Gpu(target) => {
            if target.width == 0 || target.height == 0 {
                return None;
            }
            match target.read_bgra() {
                Ok(bgra) => Some(Bitmap { width: target.width, height: target.height, bgra }),
                Err(error) => {
                    tracing::debug!(%error, "GPU screenshot readback failed");
                    None
                }
            }
        }
    }
}

/// Copies the current mirror frame for `window` to the PC clipboard as PNG.
pub fn screenshot_clipboard(window: Window) {
    let Some(bitmap) = latest_bitmap(&window) else {
        set_notice(window, tr!("Mirror", "Wait for the screen to appear first"));
        show_message(tr!("Mirror", "Wait for the screen to appear first."));
        return;
    };
    let copied = encode_png(&bitmap)
        .map_err(|e| e.to_string())
        .and_then(|png| crate::platform::clipboard::write_image("image/png", &png));
    match copied {
        Ok(()) => {
            set_notice(window, tr!("Mirror", "Screenshot copied to clipboard"));
            show_message(tr!("Mirror", "Screenshot copied to clipboard."));
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't copy mirror screenshot");
            set_notice(window, tr!("Mirror", "Couldn't copy screenshot"));
            show_message(tr!("Mirror", "The screenshot couldn't be copied to the clipboard."));
        }
    }
}

/// Saves the current mirror frame for `window` to `Downloads\Nectarlink` as a PNG file.
pub fn screenshot_file(window: Window) {
    let Some(bitmap) = latest_bitmap(&window) else {
        set_notice(window, tr!("Mirror", "Wait for the screen to appear first"));
        show_message(tr!("Mirror", "Wait for the screen to appear first."));
        return;
    };
    let png = match encode_png(&bitmap) {
        Ok(png) => png,
        Err(e) => {
            tracing::warn!(error = %e, "can't encode mirror screenshot");
            set_notice(window, tr!("Mirror", "Couldn't save screenshot"));
            show_message(tr!("Mirror", "The screenshot couldn't be saved."));
            return;
        }
    };
    let base_name = local_timestamp_filename("Screenshot", "png");
    // Not a received file: it stays where its messages say.
    let dir = core_host::default_downloads_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        let subdir = if cfg!(windows) { "Downloads\\Nectarlink" } else { "Downloads/Nectarlink" };
        tracing::warn!(error = %e, path = %subdir, "can't create the folder");
        set_notice(window, tr!("Mirror", "Couldn't save screenshot"));
        show_message(tr!("Mirror", "The screenshot couldn't be saved."));
        return;
    }
    let path = crate::photos::free_path(&dir, &base_name);
    if let Err(e) = std::fs::write(&path, &png) {
        tracing::warn!(error = %e, "can't write mirror screenshot");
        set_notice(window, tr!("Mirror", "Couldn't save screenshot"));
        show_message(tr!("Mirror", "The screenshot couldn't be saved."));
        return;
    }
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or(&base_name).to_owned();
    if let Some(node) = core_host::node() {
        node.record_timeline(
            nectarlink_core::TimelineKind::Photo,
            window.device,
            true,
            file_name.clone(),
            tr!("Mirror", "Mirror screenshot"),
            path.to_string_lossy().into_owned(),
            png.len() as u64,
            0,
            None,
        );
    }
    let device_name =
        core_host::host().hub.read(|s| s.name_of(&window.device)).unwrap_or_else(|| tr!("App", "your phone"));
    let toast_body = if cfg!(windows) {
        tr!("Mirror", "Screenshot from %1, saved in Downloads\\Nectarlink", device_name)
    } else {
        tr!("Mirror", "Screenshot from %1, saved in Downloads/Nectarlink", device_name)
    };
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: path.to_string_lossy().into_owned(),
        title: file_name.clone(),
        body: toast_body,
        attribution: "NectarLink".into(),
        icon: None,
        image: Some(path),
        actions: vec![
            (ACTION_OPEN.into(), tr!("Mirror", "Open")),
            (ACTION_SHOW.into(), tr!("Mirror", "Show in folder")),
        ],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
    set_notice(window, tr!("Mirror", "Saved %1", file_name));
    let saved_msg = if cfg!(windows) {
        tr!("Mirror", "Saved %1 to Downloads\\Nectarlink.", file_name)
    } else {
        tr!("Mirror", "Saved %1 to Downloads/Nectarlink.", file_name)
    };
    show_message(saved_msg);
}

/// Whether `window` is currently recording to an MP4 file.
pub fn is_recording(window: &Window) -> bool {
    ACTIVE_RECORDERS.load(Ordering::Relaxed) > 0
        && RECORDERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|m| m.contains_key(window))
}

/// Unix epoch milliseconds when the active recording for `window` started (`0` if not recording).
pub fn recording_started_ms(window: &Window) -> i64 {
    if ACTIVE_RECORDERS.load(Ordering::Relaxed) == 0 {
        return 0;
    }
    RECORDERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(window))
        .map_or(0, MirrorRecorder::started_epoch_ms)
}

/// Starts or stops MP4 recording for `window`.
pub fn toggle_recording(window: Window) {
    if is_recording(&window) {
        stop_recording(window);
        return;
    }
    if !matches!(phase(&window), Some(Phase::Showing)) {
        set_notice(window, tr!("Mirror", "Wait for the screen to appear first"));
        show_message(tr!("Mirror", "Wait for the screen to appear first."));
        return;
    }
    let base_name = local_timestamp_filename("Mirror", "mp4");
    // Not a received file: it stays where its messages say.
    let dir = core_host::default_downloads_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        let subdir = if cfg!(windows) { "Downloads\\Nectarlink" } else { "Downloads/Nectarlink" };
        tracing::warn!(error = %e, path = %subdir, "can't create the folder");
        set_notice(window, tr!("Mirror", "Couldn't start recording"));
        show_message(tr!("Mirror", "Couldn't start recording."));
        return;
    }
    let path = crate::photos::free_path(&dir, &base_name);
    let (width, height) = LAST_CONFIG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&window).copied())
        .or_else(|| {
            FRAMES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .and_then(|m| m.get(&window).map(LatestFrame::dimensions))
        })
        .unwrap_or((0, 0));

    let audio_cfg = if window.session == MIRROR_SCREEN && has_sound(&window.device) {
        LAST_AUDIO_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|m| m.get(&window.device).copied())
            .or(Some((48_000, 2)))
    } else {
        None
    };

    let codec = codec_of(&window);
    if !can_record(codec) {
        tracing::info!(?codec, "this stream's codec can't be recorded here");
        set_notice(window, tr!("Mirror", "Couldn't start recording"));
        show_message(tr!("Mirror", "Couldn't start recording."));
        return;
    }
    let fps = with_frame_rate(OPTIONS, on_relay(&window.device)).fps;
    let mut recorder = MirrorRecorder::new(path, width, height, fps, audio_cfg);
    recorder.set_codec(codec);
    if let Some(sps_pps) =
        LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&window))
    {
        recorder.set_sps_pps(sps_pps);
    }

    {
        let mut guard = RECORDERS.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(window, recorder);
        ACTIVE_RECORDERS.store(map.len(), Ordering::Release);
    }

    set_notice(window, tr!("Mirror", "Recording started"));
    core_host::host().hub.changed(Changes::MIRROR);
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.mirror_keyframe(window.device, window.session).await });
    }
}

/// Stops and finalizes any active MP4 recording for `window`.
pub fn stop_recording(window: Window) {
    let recorder = {
        let mut guard = RECORDERS.lock().unwrap_or_else(|e| e.into_inner());
        let rec = guard.as_mut().and_then(|m| m.remove(&window));
        ACTIVE_RECORDERS.store(guard.as_ref().map_or(0, HashMap::len), Ordering::Release);
        rec
    };
    let Some(recorder) = recorder else { return };
    core_host::host().hub.changed(Changes::MIRROR);
    let duration_secs = recorder.started_at().elapsed().as_secs().max(1);

    core_host::spawn(async move {
        let res = tokio::task::spawn_blocking(move || recorder.finish()).await;
        match res {
            Ok(Ok(path)) => {
                let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("Mirror.mp4").to_owned();
                let size_bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                if let Some(node) = core_host::node() {
                    node.record_timeline(
                        nectarlink_core::TimelineKind::Recording,
                        window.device,
                        true,
                        file_name.clone(),
                        tr!("Mirror", "Mirror recording"),
                        path.to_string_lossy().into_owned(),
                        size_bytes,
                        duration_secs,
                        None,
                    );
                }
                let device_name = core_host::host()
                    .hub
                    .read(|s| s.name_of(&window.device))
                    .unwrap_or_else(|| tr!("App", "your phone"));
                let toast_body = if cfg!(windows) {
                    tr!("Mirror", "Recording from %1, saved in Downloads\\Nectarlink", device_name)
                } else {
                    tr!("Mirror", "Recording from %1, saved in Downloads/Nectarlink", device_name)
                };
                toast::show(Toast {
                    device: TOAST_GROUP.into(),
                    key: path.to_string_lossy().into_owned(),
                    title: file_name.clone(),
                    body: toast_body,
                    attribution: "NectarLink".into(),
                    icon: None,
                    image: None,
                    actions: vec![
                        (ACTION_OPEN.into(), tr!("Mirror", "Open")),
                        (ACTION_SHOW.into(), tr!("Mirror", "Show in folder")),
                    ],
                    reply: None,
                    silent: false,
                    progress: None,
                    call: false,
                    persistent: false,
                });
                set_notice(window, tr!("Mirror", "Saved %1", file_name));
                let saved_msg = if cfg!(windows) {
                    tr!("Mirror", "Saved %1 to Downloads\\Nectarlink.", file_name)
                } else {
                    tr!("Mirror", "Saved %1 to Downloads/Nectarlink.", file_name)
                };
                show_message(saved_msg);
            }
            Ok(Err(msg)) => {
                set_notice(window, msg.clone());
                show_message(msg);
            }
            Err(e) => {
                tracing::warn!(error = %e, "mirror recording finalize panicked");
            }
        }
    });
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn set_phase(window: Window, phase: Phase) {
    let showing = matches!(phase, Phase::Showing);
    let (showing, pending_notification) = state(|s| {
        // A share with no window here (the phone's sound on its own, or the
        // webcam's) never becomes the active window.
        let showing = showing && s.windows.contains_key(&window);
        if showing && s.active_window.is_none() {
            s.active_window = Some(window);
        } else if !showing && s.active_window == Some(window) {
            s.active_window = s
                .windows
                .iter()
                .find(|(w, shown)| **w != window && matches!(shown.phase, Phase::Showing))
                .map(|(w, _)| *w);
        }
        let pending = s.windows.get_mut(&window).and_then(|shown| {
            shown.phase = phase;
            shown.pending_notification.take()
        });
        (showing, pending)
    });
    if showing {
        if let Some(key) = pending_notification {
            open_notification_in_window(window, key);
        }
        ensure_gamepad_loop();
        if crate::hdc::controls(&window) {
            crate::hdc::showing(window);
        }
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Where a mirroring stands (`None`: not asked, or closed).
pub fn phase(window: &Window) -> Option<Phase> {
    state(|s| s.windows.get(window).map(|w| w.phase.clone()))
}

/// The app window to bring to the front, once: a notification of its app
/// was clicked while it was open (#879).
pub fn take_focus_request() -> Option<Window> {
    state(|s| s.focus_requested.take())
}

/// Every mirroring the PC asked for, oldest first.
pub fn windows() -> Vec<(Window, Shown)> {
    let mut all: Vec<_> = state(|s| s.windows.iter().map(|(w, s)| (*w, s.clone())).collect());
    all.sort_by_key(|(w, _)| (w.device.to_string(), w.session));
    all
}

/// Where the phone's own screen keeps its window's place and size, beside its
/// apps': not a package name, so no app can have it.
pub const SCREEN_GEOMETRY: &str = "#screen";

/// Remembered window position and size for `(device, pkg)` (or the phone's
/// screen, [`SCREEN_GEOMETRY`]).
pub fn geometry(device: &DeviceId, pkg: &str) -> Option<WindowGeometry> {
    state(|s| s.saved.geometry.get(&format!("{device}/{pkg}")).copied())
}

/// Whether an app window's display follows the window's size (on unless
/// turned off for its app).
pub fn flexible(window: &Window) -> bool {
    window.session != MIRROR_SCREEN
        && state(|s| {
            let pkg = s.windows.get(window).and_then(|w| w.pkg.clone());
            pkg.is_none_or(|pkg| !s.saved.fixed.contains(&format!("{}/{pkg}", window.device)))
        })
}

/// What a window's saved choices are kept under: its app, or the screen.
fn saved_key(s: &State, window: &Window) -> Option<String> {
    if window.session == MIRROR_SCREEN {
        return Some(format!("{}/{SCREEN_GEOMETRY}", window.device));
    }
    let pkg = s.windows.get(window).and_then(|w| w.pkg.as_deref())?;
    Some(format!("{}/{pkg}", window.device))
}

/// Whether a window shows its picture with light and dark swapped.
pub fn dark(window: &Window) -> bool {
    state(|s| saved_key(s, window).is_some_and(|key| s.saved.dark.contains(&key)))
}

/// Swaps light and dark in a window's picture, or stops, for its app (or
/// the phone's screen) from now on. For apps with no dark mode, like a map
/// that stays white.
pub fn set_dark(window: Window, on: bool) {
    let changed = state(|s| {
        let Some(key) = saved_key(s, &window) else { return false };
        let changed = if on { s.saved.dark.insert(key) } else { s.saved.dark.remove(&key) };
        if changed {
            s.saved.save();
        }
        changed
    });
    if changed {
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

/// Turns an app window's flexible display on or off, for its app. Off, the
/// app starts again on a display of the phone's resolution; on, the window's
/// next resize (which the window sends) gives the display its size.
pub fn set_flexible(window: Window, on: bool) {
    if window.session == MIRROR_SCREEN || flexible(&window) == on {
        return;
    }
    state(|s| {
        let Some(pkg) = s.windows.get(&window).and_then(|w| w.pkg.clone()) else { return };
        let key = format!("{}/{pkg}", window.device);
        if on {
            s.saved.fixed.remove(&key);
        } else {
            s.saved.fixed.insert(key);
        }
        s.saved.save();
    });
    core_host::host().hub.changed(Changes::MIRROR);
    if !on {
        restart(window);
    }
}

/// Starts an app window's app again on a new display. The phone takes the
/// same session for the new one, so the old one is stopped first and the
/// new asked for once it has ended (or after a while, if no end arrives):
/// otherwise the old stream's end ended the new window.
fn restart(window: Window) {
    let started = state(|s| {
        let shown = s.windows.get_mut(&window)?;
        shown.restarting = true;
        shown.phase = Phase::Asking;
        Some(())
    });
    if started.is_none() {
        return;
    }
    stop_recording(window);
    clear_window_buffers(&window);
    ffi::video_clear(&window.key());
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        node.mirror_stop(window.device, window.session).await;
        tokio::time::sleep(RESTART_FALLBACK).await;
        finish_restart(window);
    });
}

/// How long a restart waits for the old stream's end before asking anyway.
const RESTART_FALLBACK: std::time::Duration = std::time::Duration::from_secs(2);

/// Asks for a restarting window again, once (its old stream ended, or the
/// fallback ran out); false if it isn't restarting.
fn finish_restart(window: Window) -> bool {
    let was =
        state(|s| s.windows.get_mut(&window).is_some_and(|w| std::mem::replace(&mut w.restarting, false)));
    if was {
        reopen(window);
    }
    was
}

/// How big an app window's app draws, in percent (100 unless changed).
pub fn zoom(window: &Window) -> u32 {
    state(|s| {
        let pkg = s.windows.get(window).and_then(|w| w.pkg.as_deref())?;
        s.saved.zoom.get(&format!("{}/{pkg}", window.device)).copied()
    })
    .unwrap_or(100)
}

/// One step of zoom.
const ZOOM_STEP: u32 = 10;

/// `zoom` moved by `steps` of the mouse wheel, within what the phone takes.
fn zoomed(zoom: u32, steps: i32) -> u32 {
    let range = nectarlink_core::MirrorResize::ZOOM;
    zoom.saturating_add_signed(steps.saturating_mul(ZOOM_STEP as i32)).clamp(*range.start(), *range.end())
}

/// Makes an app window's app draw bigger or smaller, for its app, by `steps`
/// of the mouse wheel; the window then applies it (`resize`, or
/// `zoom_display` when it isn't flexible). False when nothing changed (it's
/// at its limit already).
pub fn change_zoom(window: Window, steps: i32) -> bool {
    let old = zoom(&window);
    let new = zoomed(old, steps);
    if new == old {
        return false;
    }
    let saved = state(|s| {
        let pkg = s.windows.get(&window).and_then(|w| w.pkg.clone())?;
        let key = format!("{}/{pkg}", window.device);
        if new == 100 {
            s.saved.zoom.remove(&key);
        } else {
            s.saved.zoom.insert(key, new);
        }
        s.saved.save();
        Some(())
    });
    if saved.is_some() {
        set_notice(window, format!("{new}%"));
    }
    saved.is_some()
}

/// Saves a window's position and size on this PC: an app's, or the phone
/// screen's (#358), which the next one opens at.
pub fn save_geometry(window: Window, x: i32, y: i32, width: u32, height: u32) {
    if width < 200 || height < 200 {
        return;
    }
    state(|s| {
        let pkg = if window.session == MIRROR_SCREEN {
            Some(SCREEN_GEOMETRY.to_owned())
        } else {
            s.windows.get(&window).and_then(|w| w.pkg.clone())
        };
        let Some(pkg) = pkg else { return };
        let key = format!("{}/{pkg}", window.device);
        let geom = WindowGeometry { x, y, width, height };
        if s.saved.geometry.insert(key, geom) != Some(geom) {
            s.saved.save();
        }
    });
}

/// Package names of recent apps on `device` (apps opened from this PC first,
/// followed by apps with active or recent notifications), most recent first.
pub fn recent_apps(device: &DeviceId) -> Vec<String> {
    let saved = state(|s| s.saved.recent.get(&device.to_string()).cloned().unwrap_or_default());
    let (notif_pkgs, hist_pkgs) = core_host::host().hub.read(|s| {
        let active: Vec<String> = s
            .notifications
            .iter()
            .filter(|n| &n.device == device && !n.notification.app.is_empty())
            .map(|n| n.notification.app.clone())
            .collect();
        let history: Vec<String> = s
            .history
            .iter()
            .filter(|h| &h.device == device && !h.notification.app.is_empty())
            .map(|h| h.notification.app.clone())
            .collect();
        (active, history)
    });
    merge_recent_apps(&saved, notif_pkgs, hist_pkgs)
}

pub(crate) fn merge_recent_apps(
    saved: &[String],
    active_notif_pkgs: impl IntoIterator<Item = String>,
    history_pkgs: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut out = Vec::with_capacity(12);
    for pkg in saved.iter().cloned().chain(active_notif_pkgs).chain(history_pkgs) {
        if !pkg.is_empty() && !out.contains(&pkg) {
            out.push(pkg);
            if out.len() >= 12 {
                break;
            }
        }
    }
    out
}

fn record_recent(s: &mut State, device: &DeviceId, pkg: &str) {
    let list = s.saved.recent.entry(device.to_string()).or_default();
    list.retain(|p| p != pkg);
    list.insert(0, pkg.to_owned());
    list.truncate(12);
    s.saved.save();
}

/// What `device` is set to while mirroring: `(stay_awake, screen_off)`.
fn power(s: &State, device: &DeviceId) -> (bool, bool) {
    (s.stay_awake.contains(device), s.screen_off.contains(device))
}

/// The Android release in a phone's OS version (`"17.1"` → 17).
fn android_release(os_ver: &str) -> Option<u32> {
    os_ver.split('.').next()?.trim().parse().ok()
}

/// Whether keeping the phone awake does anything for a window in `session`
/// on a phone with Android `android`: always for its screen, and for an app
/// window only before Android 14. From 14 an app window keeps running while
/// the phone sleeps (its display is in a power group of its own, the helper's
/// `VirtualDevice`). Unknown versions count as older. Turning the screen off
/// applies to every window.
fn shows_stay_awake(session: u32, android: Option<u32>) -> bool {
    session == MIRROR_SCREEN || android.is_none_or(|v| v < 14)
}

/// [`shows_stay_awake`] for `window`: whether it has a stay awake button.
pub fn can_stay_awake(window: &Window) -> bool {
    let android = core_host::host()
        .hub
        .read(|s| s.device(&window.device).and_then(|d| android_release(&d.info.os_ver)));
    shows_stay_awake(window.session, android)
}

/// Whether `device`'s phone screen is currently being mirrored (or asked for) in a mirror window.
pub fn is_showing_screen(device: DeviceId) -> bool {
    matches!(phase(&Window::screen(device)), Some(Phase::Asking | Phase::Showing))
}

/// Latest decoded frame of `device`'s mirrored screen, as tightly packed BGRX,
/// for immediately seeding the webcam when tapping an open mirror window.
pub fn latest_screen_frame(device: DeviceId) -> Option<(u32, u32, Vec<u8>)> {
    latest_bitmap(&Window::screen(device)).map(|b| (b.width, b.height, b.bgra))
}

/// Asks the phone for its screen.
pub fn start(device: DeviceId) {
    // The webcam was sharing this screen itself (#1351): that share ends
    // first and the window asks once it has, as a restart does, or the old
    // stream's end would end the new window. The webcam then shows the
    // window's pictures.
    if crate::webcam::release_screen(device) {
        let window = Window::screen(device);
        ffi::video_clear(&window.key());
        state(|s| {
            // As below: the restart's start then finds the window opening and keeps it.
            s.reset_screen_off(&device);
            s.windows.insert(
                window,
                Shown {
                    phase: Phase::Asking,
                    app: None,
                    pkg: None,
                    restarting: true,
                    pending_notification: None,
                },
            );
        });
        core_host::host().hub.changed(Changes::MIRROR);
        let Some(node) = core_host::node() else { return };
        core_host::spawn(async move {
            node.mirror_stop(device, MIRROR_SCREEN).await;
            tokio::time::sleep(RESTART_FALLBACK).await;
            finish_restart(window);
        });
        return;
    }
    if keyboard_device() == Some(device) {
        set_remote_keyboard(None);
    }
    let window = Window::screen(device);
    ffi::video_clear(&window.key());
    let (stay_awake, screen_off) = state(|s| {
        // The phone's screen starts as it's set to, unless app windows already turned it off.
        s.reset_screen_off(&device);
        s.windows.insert(
            window,
            Shown {
                phase: Phase::Asking,
                app: None,
                pkg: None,
                restarting: false,
                pending_notification: None,
            },
        );
        power(s, &device)
    });
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(screen_options(quality, relayed), relayed);
    set_unproven(device, options.max_size != OPTIONS.max_size);
    request(window, MirrorStart { stay_awake, screen_off, ..options });
}

/// Phone currently receiving PC keyboard input without screen mirroring.
pub fn keyboard_device() -> Option<DeviceId> {
    state(|s| s.keyboard_device)
}

/// Starts or stops remote keyboard typing on `device` without screen mirroring.
pub fn set_remote_keyboard(device: Option<DeviceId>) {
    let prev = state(|s| {
        let prev = s.keyboard_device;
        s.keyboard_device = device;
        prev
    });
    if prev == device {
        return;
    }
    if let Some(old) = prev {
        input(Window::screen(old), nectarlink_core::MirrorInput::Key { key: "keyboard_off".into() });
    }
    if let Some(new) = device {
        input(Window::screen(new), nectarlink_core::MirrorInput::Key { key: "keyboard_on".into() });
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Toggles remote keyboard typing on `device` without screen mirroring.
pub fn toggle_remote_keyboard(device: DeviceId) {
    if keyboard_device() == Some(device) {
        set_remote_keyboard(None);
    } else {
        set_remote_keyboard(Some(device));
    }
}

/// Sends a special key (`"enter"`, `"backspace"`, `"delete"`, `"left"`, `"right"`, `"up"`, `"down"`, `"tab"`, `"back"`, `"home"`)
/// to `device` while remote keyboard mode is active.
pub fn keyboard_press(device: DeviceId, key_name: String) {
    if keyboard_device() == Some(device) {
        input(Window::screen(device), nectarlink_core::MirrorInput::Key { key: key_name });
    }
}

/// Sends typed text to `device` while remote keyboard mode is active, splitting into protocol-sized chunks.
pub fn keyboard_text(device: DeviceId, text: String) {
    if keyboard_device() != Some(device) || text.is_empty() {
        return;
    }
    let window = Window::screen(device);
    let mut piece = String::new();
    for c in text.chars() {
        if piece.len() + c.len_utf8() > nectarlink_core::MIRROR_MAX_TEXT_BYTES {
            input(window, nectarlink_core::MirrorInput::Text { text: std::mem::take(&mut piece) });
        }
        piece.push(c);
    }
    if !piece.is_empty() {
        input(window, nectarlink_core::MirrorInput::Text { text: piece });
    }
}

/// Pastes the PC's current clipboard text onto `device` while remote keyboard mode is active.
pub fn keyboard_paste(device: DeviceId) {
    if keyboard_device() != Some(device) {
        return;
    }
    if let crate::platform::clipboard::Clip::Text { text, .. } = crate::platform::clipboard::read_for_paste()
    {
        keyboard_text(device, text);
    }
}

/// Opens one of the phone's apps in a window of its own (or does nothing
/// when it's already open; reuses an ended window for that app).
pub fn start_app(device: DeviceId, app_key: String, label: String) {
    start_app_with_notification(device, app_key, label, None);
}

/// Opens one of the phone's apps in a window of its own from one of its
/// notifications (`notification_key`): on that notification's screen where
/// the phone can, and in the app's window if it's open already, which comes
/// to the front (#879).
pub fn start_app_from_notification(
    device: DeviceId,
    app_key: String,
    label: String,
    notification_key: String,
) {
    let key = (!notification_key.is_empty()).then_some(notification_key);
    start_app_with_notification(device, app_key, label, key);
}

fn start_app_with_notification(
    device: DeviceId,
    app_key: String,
    label: String,
    notification_key: Option<String>,
) {
    let Some((raw_pkg, app_user)) = nectarlink_core::parse_app_key(&app_key) else { return };
    let pkg = raw_pkg.to_owned();
    let key = nectarlink_core::app_key(&pkg, app_user);
    let from_notification = notification_key.is_some();
    let opened = state(|s| {
        if let Some(open) = open_app_window(&mut s.windows, &device, &key, notification_key.clone()) {
            // From a notification: the window comes to the front too.
            if from_notification {
                s.focus_requested = Some(open.0);
            }
            return Err(open);
        }
        record_recent(s, &device, &key);
        let ended = s
            .windows
            .iter()
            .find(|(w, shown)| w.device == device && shown.pkg.as_deref() == Some(key.as_str()))
            .map(|(w, _)| *w);
        let window =
            ended.unwrap_or_else(|| Window { device, session: NEXT_SESSION.fetch_add(1, Ordering::Relaxed) });
        s.reset_screen_off(&device);
        s.windows.insert(
            window,
            Shown {
                phase: Phase::Asking,
                app: Some(label),
                pkg: Some(key),
                restarting: false,
                pending_notification: None,
            },
        );
        Ok(window)
    });
    let window = match opened {
        Ok(window) => window,
        Err((window, now)) => {
            if let Some(notification) = now {
                open_notification_in_window(window, notification);
            }
            if from_notification {
                core_host::host().hub.changed(Changes::MIRROR);
            }
            return;
        }
    };
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(app_options(quality, relayed), relayed);
    ffi::video_clear(&window.key());
    request(
        window,
        MirrorStart {
            audio: false,
            session: window.session,
            app: Some(pkg),
            app_user,
            notification_key,
            ..options
        },
    );
}

/// The window of `key` on `device` that's open or opening, for a click that
/// would open another. Clicked from a `notification` (#879), that opens in
/// it: given back to send now when the window shows, or kept until it does
/// while it's starting (the newest click wins).
fn open_app_window(
    windows: &mut HashMap<Window, Shown>,
    device: &DeviceId,
    key: &str,
    notification: Option<String>,
) -> Option<(Window, Option<String>)> {
    let (&window, shown) = windows.iter_mut().find(|(w, shown)| {
        w.device == *device
            && shown.pkg.as_deref() == Some(key)
            && matches!(shown.phase, Phase::Asking | Phase::Showing)
    })?;
    if shown.phase == Phase::Asking && notification.is_some() {
        shown.pending_notification = notification;
        return Some((window, None));
    }
    Some((window, notification))
}

/// Opens a clicked notification's screen (`key`) in its app's open window.
fn open_notification_in_window(window: Window, key: String) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(error) = node.mirror_open_notification(window.device, window.session, key).await {
            tracing::debug!(%error, "couldn't open a notification in the app window");
        }
    });
}

/// Reopens a mirroring window that ended (the screen or an app window).
pub fn reopen(window: Window) {
    if window.session == MIRROR_SCREEN {
        start(window.device);
        return;
    }
    let app_key = state(|s| {
        s.reset_screen_off(&window.device);
        let shown = s.windows.get_mut(&window)?;
        let app_key = shown.pkg.clone()?;
        shown.phase = Phase::Asking;
        record_recent(s, &window.device, &app_key);
        Some(app_key)
    });
    let Some(app_key) = app_key else { return };
    let Some((raw_pkg, app_user)) = nectarlink_core::parse_app_key(&app_key) else { return };
    let relayed = on_relay(&window.device);
    let quality = crate::settings::mirror_quality().for_device(&window.device);
    let options = with_frame_rate(app_options(quality, relayed), relayed);
    ffi::video_clear(&window.key());
    request(
        window,
        MirrorStart {
            audio: false,
            session: window.session,
            app: Some(raw_pkg.to_owned()),
            app_user,
            ..options
        },
    );
}

/// Resizes an app window's display on the phone (`width` and `height` are the
/// window's logical dimensions on the PC).
pub fn resize(window: Window, width: u32, height: u32) {
    if window.session == MIRROR_SCREEN || width < 120 || height < 120 || !flexible(&window) {
        return;
    }
    let (mut w, mut h) = (width.saturating_mul(2), height.saturating_mul(2));
    let longest = w.max(h);
    if longest > OPTIONS.max_size {
        w = (u64::from(w) * u64::from(OPTIONS.max_size) / u64::from(longest)) as u32;
        h = (u64::from(h) * u64::from(OPTIONS.max_size) / u64::from(longest)) as u32;
    }
    let w = (w & !1).clamp(240, 4096);
    let h = (h & !1).clamp(240, 4096);
    let zoom = zoom(&window);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_resize(window.device, window.session, w, h, zoom).await {
            tracing::debug!(error = %e, "resize didn't reach the phone");
        }
    });
}

/// Applies an app window's zoom to a display that keeps its size (flexible
/// display off): `width` x `height` are the picture's own pixels, so the
/// phone changes nothing but how big the app draws.
pub fn zoom_display(window: Window, width: u32, height: u32) {
    if window.session == MIRROR_SCREEN || flexible(&window) {
        return;
    }
    let zoom = zoom(&window);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_resize(window.device, window.session, width, height, zoom).await {
            tracing::debug!(error = %e, "zoom didn't reach the phone");
        }
    });
}

/// Each request's number per window, so an earlier request's timer can't
/// end a retry of the same window.
static ATTEMPTS: Mutex<Option<HashMap<Window, u64>>> = Mutex::new(None);

fn next_attempt(window: Window) -> u64 {
    let mut attempts = ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner());
    let n = attempts.get_or_insert_with(HashMap::new).entry(window).or_default();
    *n += 1;
    *n
}

fn is_latest_attempt(window: Window, attempt: u64) -> bool {
    ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|a| a.get(&window)) == Some(&attempt)
}

fn request(window: Window, mut options: MirrorStart) {
    // An app window's start can't carry these (`MirrorStart::is_valid`), so
    // asking with them failed every app window after one was turned on
    // (#124). The phone takes them with `mirror.power` once the window shows
    // (see `on_event`).
    if options.app.is_some() {
        options.stay_awake = false;
        options.screen_off = false;
    }
    if muted() {
        options.audio = false;
    }
    let attempt = next_attempt(window);
    let sound_stop = if window.session == MIRROR_SCREEN {
        crate::phone_sound::stop_before_screen(window.device)
    } else {
        None
    };
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    let app = options.app.is_some();
    core_host::spawn(async move {
        // The phone's sound session ends before its screen is asked for (#893).
        if let Some(stop) = sound_stop {
            stop.await;
        }
        if let Err(e) = node.mirror_start(window.device, options).await {
            let reason = match e {
                Error::Denied => tr!("Mirror", "Mirroring is turned off for this phone."),
                Error::PhoneAway => tr!(
                    "Mirror",
                    "%1 is away from this PC. Bring it closer to mirror its screen.",
                    phone_name(window.device)
                ),
                Error::Unsupported if crate::bridge::app::on_bluetooth(window.device) => {
                    crate::bridge::app::needs_network()
                }
                Error::Unsupported if app => tr!(
                    "Mirror",
                    "Set up Wireless debugging in NectarLink on the phone to open its apps here."
                ),
                Error::Unsupported => {
                    tr!(
                        "Mirror",
                        "This phone's app doesn't share its screen yet. Update NectarLink on the phone."
                    )
                }
                Error::Offline | Error::NotPaired => tr!("Mirror", "The phone isn't connected."),
                e => describe(&e),
            };
            set_phase(window, Phase::Ended(Some(reason)));
            state(|s| s.window_ended(&window.device));
            return;
        }
        // An app window has no prompt to wait for on the phone: its first frame comes within
        // seconds, or the phone couldn't start it (its stream then ends with no picture).
        if app {
            tokio::time::sleep(APP_START_TIMEOUT).await;
            let stuck = is_latest_attempt(window, attempt)
                && state(|s| s.windows.get(&window).is_some_and(|w| w.phase == Phase::Asking));
            if stuck {
                tracing::warn!(session = window.session, "an app window never started on the phone");
                node.mirror_stop(window.device, window.session).await;
                set_phase(
                    window,
                    Phase::Ended(Some(tr!(
                        "Mirror",
                        "The app didn't open on the phone. Try again, or open NectarLink on the phone to check Wireless debugging."
                    ))),
                );
                state(|s| s.window_ended(&window.device));
            }
        }
    });
}

#[cfg(test)]
mod screen_off_tests {
    use super::*;

    /// A state with no windows, made without the app's data directory.
    fn empty() -> State {
        State {
            windows: HashMap::new(),
            focus_requested: None,
            active_window: None,
            last_focus_clip: None,
            sound: HashSet::new(),
            stay_awake: HashSet::new(),
            screen_off: HashSet::new(),
            kept_off_unsaid: HashSet::new(),
            keyboard_device: None,
            notices: HashMap::new(),
            end_reasons: HashMap::new(),
            apps: AppCache::default(),
            all_apps: AppCache::default(),
            saved: SavedWindows::default(),
        }
    }

    fn open(s: &mut State, window: Window, phase: Phase) {
        let shown = Shown { phase, app: None, pkg: None, restarting: false, pending_notification: None };
        s.windows.insert(window, shown);
    }

    #[test]
    fn a_screen_lit_on_the_phone_stays_lit_for_the_rest_of_the_mirroring() {
        let phone = DeviceId([7; 32]);
        let mut s = empty();
        // Keep phone screen off is on: the mirroring starts dark.
        s.start_screen_off(&phone, true);
        open(&mut s, Window::screen(phone), Phase::Showing);
        assert!(s.screen_off.contains(&phone));

        // Picked up (#1424): on now, and another window of the phone in the
        // same mirroring doesn't turn it off again.
        assert!(s.lit_on_phone(&phone));
        assert!(!s.screen_off.contains(&phone));
        s.start_screen_off(&phone, true);
        open(&mut s, Window { device: phone, session: 4 }, Phase::Asking);
        assert!(!s.screen_off.contains(&phone), "the setting is only read when a mirroring starts");
        assert!(!s.lit_on_phone(&phone), "already on: nothing to say");

        // The last window closed: the next mirroring starts from the setting again.
        s.windows.clear();
        s.end_screen_off(&phone);
        s.start_screen_off(&phone, true);
        assert!(s.screen_off.contains(&phone));
    }

    #[test]
    fn why_the_screen_is_dark_is_said_once_a_mirroring() {
        let phone = DeviceId([8; 32]);
        let mut s = empty();
        s.start_screen_off(&phone, true);
        open(&mut s, Window::screen(phone), Phase::Showing);
        assert!(s.take_kept_off_notice(&phone), "the first window says it");
        open(&mut s, Window { device: phone, session: 5 }, Phase::Showing);
        assert!(!s.take_kept_off_notice(&phone), "not every window of the phone");

        // A new mirroring says it again.
        s.windows.clear();
        s.end_screen_off(&phone);
        s.start_screen_off(&phone, true);
        assert!(s.take_kept_off_notice(&phone));

        // Not when Settings doesn't keep it off, nor once it was lit before any window showed.
        s.end_screen_off(&phone);
        s.start_screen_off(&phone, false);
        assert!(!s.take_kept_off_notice(&phone));
        s.start_screen_off(&phone, true);
        s.lit_on_phone(&phone);
        assert!(!s.take_kept_off_notice(&phone));
    }

    #[test]
    fn the_screen_setting_ends_with_the_phones_last_window() {
        let phone = DeviceId([9; 32]);
        let mut s = empty();
        s.start_screen_off(&phone, true);
        open(&mut s, Window::screen(phone), Phase::Showing);
        open(&mut s, Window { device: phone, session: 6 }, Phase::Asking);

        // An app window that couldn't start: the screen's window still holds it.
        s.windows.insert(
            Window { device: phone, session: 6 },
            Shown {
                phase: Phase::Ended(None),
                app: None,
                pkg: None,
                restarting: false,
                pending_notification: None,
            },
        );
        s.window_ended(&phone);
        assert!(s.screen_off.contains(&phone));

        // The last one gone: the next mirroring starts from Settings, and says so again.
        s.windows.remove(&Window::screen(phone));
        s.window_ended(&phone);
        assert!(!s.screen_off.contains(&phone));
        assert!(!s.take_kept_off_notice(&phone));
    }

    #[test]
    fn a_restart_keeps_the_screen_as_it_was() {
        // The webcam handed the screen back (#1351): the window waits, opening,
        // for its restart, which then finds a mirroring going and keeps it.
        let phone = DeviceId([10; 32]);
        let mut s = empty();
        s.start_screen_off(&phone, true);
        open(&mut s, Window::screen(phone), Phase::Asking);
        s.lit_on_phone(&phone);
        s.start_screen_off(&phone, true);
        assert!(!s.screen_off.contains(&phone), "lit on the phone, and still the same mirroring");
    }

    #[test]
    fn only_the_screen_lit_notices_turn_the_screen_on() {
        for code in
            [nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_HERE, nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_ALERT]
        {
            assert!(screen_lit_notice(code).is_some_and(|t| !t.is_empty()), "{code}");
        }
        for code in
            [nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED, nectarlink_core::proximity::NOTICE_PHONE_AWAY, "x"]
        {
            assert!(screen_lit_notice(code).is_none(), "{code}");
        }
        assert_ne!(kept_off_notice(true), kept_off_notice(false));
    }
}

#[cfg(test)]
mod quality_tests {
    use super::*;

    #[test]
    fn stay_awake_is_shown_for_full_screen_and_app_windows_that_need_it() {
        assert!(shows_stay_awake(MIRROR_SCREEN, android_release("14")));
        assert!(!shows_stay_awake(1, android_release("17.1")));
        assert!(!shows_stay_awake(1, android_release("14")));
        assert!(shows_stay_awake(1, android_release("13")));
        assert!(shows_stay_awake(1, android_release("")));
    }

    #[test]
    fn zoom_moves_in_steps_and_stops_at_what_the_phone_takes() {
        assert_eq!(zoomed(100, 1), 110);
        assert_eq!(zoomed(100, -2), 80);
        assert_eq!(zoomed(190, 3), 200);
        assert_eq!(zoomed(60, -5), 50);
    }

    #[test]
    fn app_windows_apply_smoother_and_keep_android_size_limits() {
        let smoother = app_options(Quality::Smoother, false);
        assert_eq!((smoother.max_size, smoother.bitrate, smoother.fps), (1280, 4_000_000, 60));
        let sharper = app_options(Quality::Sharper, false);
        assert_eq!((sharper.max_size, sharper.bitrate), (1920, 20_000_000));
        assert_eq!(app_options(Quality::Smoother, true).max_size, OPTIONS.max_size);
    }

    #[test]
    fn balanced_is_exactly_what_mirroring_always_asked_for() {
        assert_eq!(OPTIONS.max_size, 1920);
        assert_eq!(OPTIONS.fps, 60);
        assert_eq!(OPTIONS.bitrate, 8_000_000);
        let balanced = screen_options(Quality::Balanced, false);
        assert_eq!((balanced.max_size, balanced.fps, balanced.bitrate), (1920, 60, 8_000_000));
    }

    #[test]
    fn adaptive_steps_down_when_behind_and_back_up_slowly() {
        use adaptive::{Verdict, judge, next_level};
        let ms = Duration::from_millis;
        let s = Duration::from_secs;
        // #464's log: decode 14-38 ms, most frames skipped.
        assert_eq!(judge(40, 472, ms(40 * 45)), Verdict::Behind);
        assert_eq!(judge(0, 12, Duration::ZERO), Verdict::Behind);
        assert_eq!(judge(240, 2, ms(240 * 5)), Verdict::Easy);
        assert_eq!(judge(240, 30, ms(240 * 5)), Verdict::Fine);
        assert_eq!(judge(240, 0, ms(240 * 12)), Verdict::Fine);
        // A static screen sends little and drops nothing: not behind.
        assert_eq!(judge(3, 0, ms(3 * 5)), Verdict::Easy);

        assert_eq!(next_level(0, Verdict::Behind, s(0), s(0)), Some(1));
        assert_eq!(next_level(1, Verdict::Behind, s(0), s(5)), Some(2));
        assert_eq!(next_level(2, Verdict::Behind, s(0), s(5)), None, "the lowest step stays");
        assert_eq!(next_level(1, Verdict::Easy, s(30), s(200)), None, "not easy for long enough");
        assert_eq!(next_level(1, Verdict::Easy, s(120), s(30)), None, "changed too recently");
        assert_eq!(next_level(1, Verdict::Easy, s(120), s(120)), Some(0));
        assert_eq!(next_level(0, Verdict::Easy, s(500), s(500)), None);
        assert_eq!(next_level(1, Verdict::Fine, s(0), s(500)), None);

        let step = |q| screen_options(q, false);
        assert_eq!(step(Quality::Adaptive(0)).max_size, 1920);
        assert_eq!(
            (step(Quality::Adaptive(1)).max_size, step(Quality::Adaptive(1)).bitrate),
            (1280, 4_000_000)
        );
        assert_eq!(
            (step(Quality::Adaptive(2)).max_size, step(Quality::Adaptive(2)).bitrate),
            (960, 2_000_000)
        );
        assert_eq!(screen_options(Quality::Adaptive(2), true).max_size, 1920, "the relay stays Balanced");
    }

    #[test]
    fn a_settings_file_without_a_quality_or_with_an_unknown_one_is_balanced() {
        assert_eq!(Quality::parse(""), Quality::Balanced);
        assert_eq!(Quality::parse("ultra"), Quality::Balanced);
        for quality in [Quality::Balanced, Quality::Sharper, Quality::Smoother, Quality::Adaptive(0)] {
            assert_eq!(Quality::parse(quality.name()), quality);
        }
    }

    #[test]
    fn the_relay_always_gets_balanced_and_every_option_keeps_the_frame_rate() {
        for quality in [Quality::Sharper, Quality::Smoother] {
            let relayed = screen_options(quality, true);
            assert_eq!((relayed.max_size, relayed.bitrate), (OPTIONS.max_size, OPTIONS.bitrate));
            assert_eq!(screen_options(quality, false).fps, OPTIONS.fps);
            assert!(screen_options(quality, false).is_valid());
        }
        assert!(screen_options(Quality::Sharper, false).max_size > OPTIONS.max_size);
        assert!(screen_options(Quality::Smoother, false).bitrate < OPTIONS.bitrate);
    }

    #[test]
    fn the_frame_rate_follows_settings_but_not_past_60_over_the_relay() {
        crate::settings::set_mirror_fps(120);
        assert_eq!(with_frame_rate(OPTIONS, false).fps, 120);
        assert_eq!(with_frame_rate(OPTIONS, true).fps, 60);
        crate::settings::set_mirror_fps(30);
        assert_eq!(with_frame_rate(OPTIONS, true).fps, 30);
        crate::settings::set_mirror_fps(45);
        assert_eq!(crate::settings::mirror_fps(), 60, "only 30, 60, 90 or 120");
        assert!(with_frame_rate(app_options(Quality::Smoother, false), false).is_valid());
    }

    #[test]
    fn only_a_started_stream_with_no_picture_asks_again() {
        assert!(retry_at_balanced(true, true));
        assert!(!retry_at_balanced(false, true), "it showed a picture, or asked for Balanced");
        assert!(!retry_at_balanced(true, false), "declined on the phone, or closed here");
    }
}

/// How long an app window may take to show its first frame.
const APP_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Stops a mirroring (its window closed).
pub fn stop(window: Window) {
    if window.session == MIRROR_SCREEN {
        crate::hdc::window_closed(window.device);
    }
    stop_recording(window);
    clear_window_buffers(&window);
    state(|s| {
        s.windows.remove(&window);
        s.notices.remove(&window);
        s.window_ended(&window.device);
    });
    ffi::video_clear(&window.key());
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        node.mirror_stop(window.device, window.session).await;
        // After the stop, so a screen window's sound is gone before the app
        // windows ask for it again.
        follow_app_windows(window.device);
    });
}

/// A phone's reason for ending a window, as one plain line: `am start`'s own
/// words, which can run over several lines and must never read as markup.
fn end_reason(reason: &str) -> String {
    let line: String = reason
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control() && *c != '<' && *c != '>')
        .collect();
    match line.char_indices().nth(END_REASON_CHARS) {
        Some((cut, _)) => format!("{}…", line[..cut].trim_end()),
        None => line,
    }
}

/// A phone's name as the app shows it.
fn phone_name(device: DeviceId) -> String {
    core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| device.short())
}

/// The longest reason shown, in characters.
const END_REASON_CHARS: usize = 160;

/// Whether this PC can turn `device`'s screen off while mirroring it: the
/// toolbar's button shows then.
fn can_screen_off(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.matrices.get(device).and_then(|m| m.state("mirroring.app_windows"))
            == Some(nectarlink_core::FeatureState::Available)
    })
}

/// Whether `device` lights its screen, turned off for mirroring, when it's
/// picked up (#1424). Phones from before it don't.
fn phone_lights_when_picked_up(device: &DeviceId) -> bool {
    core_host::node().is_some_and(|node| node.peer_offers(*device, nectarlink_core::MIRROR_SCREEN_PICKUP))
}

/// What a window says when the phone's screen starts off because Keep phone
/// screen off is on for it: why, and how to get the phone back, which a
/// phone that lights when it's `picked_up` makes easy.
fn kept_off_notice(picked_up: bool) -> String {
    if picked_up {
        tr!(
            "Mirror",
            "Phone screen off, as set for this phone in Settings. Touch the phone or press a volume key to light it."
        )
    } else {
        tr!(
            "Mirror",
            "Phone screen off, as set for this phone in Settings. The phone screen button in the toolbar turns it back on."
        )
    }
}

/// What a window says when the phone lit its own screen (#1424), by the
/// notice's `code`; None for other notices.
fn screen_lit_notice(code: &str) -> Option<String> {
    Some(match code {
        nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_HERE => tr!("Mirror", "Phone screen on: it was picked up."),
        nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_ALERT => {
            tr!("Mirror", "Phone screen on for a call or an alarm.")
        }
        _ => return None,
    })
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::MirrorNotice { device, session, code } => {
            // The phone moved away (#862); its stop, with no reason, follows.
            if code == nectarlink_core::proximity::NOTICE_PHONE_AWAY {
                let window = Window { device: *device, session: *session };
                let reason = tr!("Mirror", "Mirroring stopped because %1 moved away.", phone_name(*device));
                state(|s| s.end_reasons.insert(window, reason));
            } else if code == nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED {
                let window = Window { device: *device, session: *session };
                set_notice_for(
                    window,
                    tr!(
                        "Mirror",
                        "The phone ignores taps from this PC. In its Developer options, turn on USB debugging (Security settings)."
                    ),
                    Duration::from_secs(12),
                );
            } else if let Some(text) = screen_lit_notice(code) {
                // The phone lit its own screen (#1424): on for the rest of this
                // mirroring, in every window of it. Keep phone screen off stays
                // as it's set; the next mirroring starts from it again.
                let (was_off, open, stay_awake) = state(|s| {
                    let open: Vec<Window> = s
                        .windows
                        .iter()
                        .filter(|(w, shown)| {
                            w.device == *device && matches!(shown.phase, Phase::Asking | Phase::Showing)
                        })
                        .map(|(w, _)| *w)
                        .collect();
                    (s.lit_on_phone(device), open, s.stay_awake.contains(device))
                });
                if was_off {
                    for window in open {
                        set_notice_for(window, text.clone(), SCREEN_OFF_NOTICE_DURATION);
                    }
                    // A new app window's `mirror.power` asking for it off may
                    // have crossed this notice on the way, and turned the
                    // screen off again after the phone lit it: the phone hears
                    // what this PC holds now after it, and lights it again.
                    // Already on, it changes nothing there.
                    if let Some(node) = core_host::node() {
                        let device = *device;
                        core_host::spawn(async move {
                            if let Err(e) = node.mirror_power(device, stay_awake, false).await {
                                tracing::debug!(error = %e, "mirror.power didn't reach the phone");
                            }
                        });
                    }
                }
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        NodeEvent::MirrorEnded { device, session, reason } => {
            let window = Window { device: *device, session: *session };
            let reason = tr!("Mirror", "The phone couldn't start the app: %1", end_reason(reason));
            state(|s| s.end_reasons.insert(window, reason));
        }
        NodeEvent::Mirroring { device, session, on: true } => {
            let window = Window { device: *device, session: *session };
            state(|s| s.end_reasons.remove(&window));
            set_phase(window, Phase::Showing);
            // Why the phone's screen is dark, and how to get it back: once a
            // mirroring, when it started off from Settings (#1424).
            // A share with no window here (the phone's sound alone, the webcam's) says nothing.
            if state(|s| s.windows.contains_key(&window) && s.take_kept_off_notice(device))
                && can_screen_off(device)
            {
                let text = kept_off_notice(phone_lights_when_picked_up(device));
                set_notice_for(window, text, SCREEN_OFF_NOTICE_DURATION);
            }
            if *session != MIRROR_SCREEN {
                follow_app_windows(*device);
                // The phone-wide settings. Stay awake only where it does
                // something: an older phone would keep its screen lit for it,
                // which app windows from Android 14 don't need, unless the
                // phone's screen is mirrored too. Screen off always.
                let screen = Window { device: *device, session: MIRROR_SCREEN };
                let (stay_awake, screen_off, mirroring_screen) = state(|s| {
                    let (stay_awake, screen_off) = power(s, device);
                    (stay_awake, screen_off, s.windows.contains_key(&screen))
                });
                let stay_awake = stay_awake && (mirroring_screen || can_stay_awake(&window));
                if (stay_awake || screen_off)
                    && let Some(node) = core_host::node()
                {
                    let device = *device;
                    core_host::spawn(async move {
                        if let Err(e) = node.mirror_power(device, stay_awake, screen_off).await {
                            tracing::debug!(error = %e, "mirror.power didn't reach the phone");
                        }
                    });
                }
                let saved = state(|s| {
                    let pkg = s.windows.get(&window).and_then(|w| w.pkg.as_deref())?;
                    s.saved.geometry.get(&format!("{device}/{pkg}")).copied()
                });
                if let Some(geom) = saved {
                    resize(window, geom.width, geom.height);
                }
            }
        }
        // Closed here: nothing to say. Stopped on the phone: say so.
        NodeEvent::Mirroring { device, session, on: false } => {
            let window = Window { device: *device, session: *session };
            stop_recording(window);
            clear_window_buffers(&window);
            if *session == MIRROR_SCREEN {
                let cleared_kb = state(|s| {
                    if s.keyboard_device == Some(*device) {
                        s.keyboard_device = None;
                        true
                    } else {
                        false
                    }
                });
                if cleared_kb {
                    core_host::host().hub.changed(Changes::MIRROR);
                }
            }
            if finish_restart(window) {
                return;
            }
            let showing = matches!(phase(&window), Some(Phase::Showing));
            let unproven = *session == MIRROR_SCREEN && set_unproven(*device, false);
            if retry_at_balanced(unproven, showing) {
                tracing::warn!("the phone couldn't mirror at this quality; asking for Balanced");
                let (stay_awake, screen_off) = state(|s| power(s, device));
                set_phase(window, Phase::Asking);
                set_notice(
                    window,
                    tr!("Mirror", "This phone can't mirror at that quality, so it's using Balanced"),
                );
                let relayed = on_relay(device);
                request(window, MirrorStart { stay_awake, screen_off, ..with_frame_rate(OPTIONS, relayed) });
                return;
            }
            let reason = state(|s| s.end_reasons.remove(&window));
            if phase(&window).is_some() {
                set_phase(window, Phase::Ended(reason));
            }
            state(|s| s.window_ended(device));
            // The phone's sound plays here alone with session 0 too: its own
            // ending must not ask for it again.
            if *session != MIRROR_SCREEN {
                follow_app_windows(*device);
            }
        }
        // A phone that went away takes its app list with it.
        NodeEvent::LinkChanged { device, link: nectarlink_core::LinkState::Offline { .. } } => {
            let cleared_kb = state(|s| {
                s.apps.remove(device);
                s.all_apps.remove(device);
                s.end_screen_off(device);
                if s.keyboard_device == Some(*device) {
                    s.keyboard_device = None;
                    true
                } else {
                    false
                }
            });
            if cleared_kb {
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        NodeEvent::DeviceRemoved(id) => {
            crate::hdc::forget(*id);
            let cleared_kb = state(|s| {
                s.apps.remove(id);
                s.all_apps.remove(id);
                s.end_screen_off(id);
                if s.keyboard_device == Some(*id) {
                    s.keyboard_device = None;
                    true
                } else {
                    false
                }
            });
            if cleared_kb {
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        _ => {}
    }
}

/// A phone's apps that open in windows, as last loaded.
pub fn apps(device: &DeviceId) -> Option<Apps> {
    state(|s| s.apps.get(device).cloned())
}

/// Monotonic version of the cached per-phone app lists.
pub fn apps_version() -> u64 {
    state(|s| s.apps.version())
}

/// Returns `(apps_version, apps(device))` atomically under the mirror state lock.
pub fn apps_with_version(device: &DeviceId) -> (u64, Option<Apps>) {
    state(|s| (s.apps.version(), s.apps.get(device).cloned()))
}

/// Up to 6 enabled apps matching `recent_pkgs` in order from `device`'s
/// cached app list, without cloning the full list.
pub fn recent_app_entries(device: &DeviceId, recent_pkgs: &[String]) -> Vec<App> {
    if recent_pkgs.is_empty() {
        return Vec::new();
    }
    state(|s| match s.apps.get(device) {
        Some(Apps::Ready(apps)) => recent_pkgs
            .iter()
            .filter_map(|key| apps.iter().find(|a| !a.off && a.key() == *key))
            .take(6)
            .cloned()
            .collect(),
        _ => Vec::new(),
    })
}

/// Loads (or reloads) a phone's apps, with their icons. A list already
/// loaded (this run, or saved by an earlier one) shows at once and stays up
/// while the phone sends a fresh one: only the first load ever waits.
pub fn load_apps(device: DeviceId) {
    let data_dir = core_host::host().data_dir.clone();
    let shown = state(|s| match s.apps.get(&device) {
        Some(Apps::Ready(_)) => true,
        _ => match saved_apps(&data_dir, &device) {
            Some(mut saved) => {
                // Saved by a version that kept the phone's order.
                sort_apps(&mut saved);
                s.apps.insert(device, Apps::Ready(saved));
                true
            }
            None => {
                s.apps.insert(device, Apps::Loading);
                false
            }
        },
    });
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    // Turned-off apps too where the PC may turn them on again (#762).
    let with_off = core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("mirroring.app_manage"))
            == Some(nectarlink_core::FeatureState::Available)
    });
    core_host::spawn(async move {
        let started = Instant::now();
        let listed =
            if with_off { node.mirror_apps_with_off(device).await } else { node.mirror_apps(device).await };
        let loaded = match listed {
            Ok(apps) => {
                let apps = tokio::task::spawn_blocking(move || {
                    let mut apps: Vec<App> = apps
                        .into_iter()
                        .map(|a| {
                            let user_id = a.user_id.filter(|&u| u > 0);
                            let profile_kind = user_id.and(a.profile_kind);
                            let key = nectarlink_core::app_key(&a.pkg, user_id);
                            App {
                                icon: a.icon.and_then(|png| crate::icons::save(&data_dir, &key, &png).ok()),
                                pkg: a.pkg,
                                label: a.label,
                                off: a.off && user_id.is_none(),
                                user_id,
                                profile_kind,
                            }
                        })
                        .collect();
                    sort_apps(&mut apps);
                    save_apps(&data_dir, &device, &apps);
                    apps
                })
                .await
                .unwrap_or_default();
                // Counts only: which apps a phone has is its user's business.
                tracing::info!(
                    apps = apps.len(),
                    off = apps.iter().filter(|a| a.off).count(),
                    ms = started.elapsed().as_millis() as u64,
                    "loaded a phone's apps"
                );
                Apps::Ready(apps)
            }
            // A list on screen stays: it is a moment old, not wrong.
            Err(e) if shown => {
                tracing::info!(error = %e, "can't refresh a phone's apps; keeping the last list");
                return;
            }
            Err(Error::Unsupported) => Apps::Failed(tr!(
                "Mirror",
                "Set up Wireless debugging in NectarLink on the phone to open its apps here."
            )),
            Err(e) => Apps::Failed(describe(&e)),
        };
        state(|s| s.apps.insert(device, loaded));
        core_host::host().hub.changed(Changes::MIRROR);
    });
}

/// Monotonic version of the cached per-phone full app lists.
pub fn all_apps_version() -> u64 {
    state(|s| s.all_apps.version())
}

/// Every app of a phone's main user, as last loaded (#762), with
/// `all_apps_version()`, read atomically under the mirror state lock.
pub fn all_apps_with_version(device: &DeviceId) -> (u64, Option<AllApps>) {
    state(|s| (s.all_apps.version(), s.all_apps.get(device).cloned()))
}

/// Loads (or reloads) every app of a phone's main user, for System apps
/// (#762): preinstalled ones and ones without an icon too, turned off and
/// removed ones. Icons come from the usual list, saved already; the rest
/// show their initial. A list on screen stays while a fresh one comes.
pub fn load_all_apps(device: DeviceId) {
    let shown = state(|s| match s.all_apps.get(&device) {
        Some(AllApps::Ready(_)) => true,
        _ => {
            s.all_apps.insert(device, AllApps::Loading);
            false
        }
    });
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    let data_dir = core_host::host().data_dir.clone();
    core_host::spawn(async move {
        let started = Instant::now();
        let loaded = match node.mirror_all_apps(device).await {
            Ok(apps) => {
                let apps = tokio::task::spawn_blocking(move || listed_apps(&data_dir, apps))
                    .await
                    .unwrap_or_default();
                // Counts only: which apps a phone has is its user's business.
                tracing::info!(
                    apps = apps.len(),
                    system = apps.iter().filter(|a| a.system).count(),
                    removed = apps.iter().filter(|a| a.removed).count(),
                    ms = started.elapsed().as_millis() as u64,
                    "loaded every app of a phone"
                );
                AllApps::Ready(apps)
            }
            Err(e) if shown => {
                tracing::info!(error = %e, "can't refresh a phone's full app list; keeping the last one");
                return;
            }
            Err(Error::Unsupported) => AllApps::Failed(tr!(
                "Apps",
                "The phone lists all its apps here while Elevated runs on it, with NectarLink up to date."
            )),
            Err(e) => AllApps::Failed(describe(&e)),
        };
        state(|s| s.all_apps.insert(device, loaded));
        core_host::host().hub.changed(Changes::MIRROR);
    });
}

/// Reloads what shows of a phone's apps after one of them changed (turned
/// off or on, removed, restored, uninstalled): the usual list, and the full
/// one where System apps loaded it.
pub fn reload_apps_after_change(device: DeviceId) {
    load_apps(device);
    if state(|s| s.all_apps.contains_key(&device)) {
        load_all_apps(device);
    }
}

/// A phone's full list as the Apps page shows it: main-user apps, by name,
/// each with the icon the usual list saved for it.
fn listed_apps(data_dir: &Path, apps: Vec<nectarlink_core::PhoneApp>) -> Vec<ListedApp> {
    let mut listed: Vec<ListedApp> = apps
        .into_iter()
        .filter(|a| a.user_id.is_none_or(|u| u == 0) && nectarlink_core::is_package_name(&a.pkg))
        .map(|a| ListedApp {
            app: App {
                icon: crate::icons::existing(data_dir, &nectarlink_core::app_key(&a.pkg, None)),
                label: if a.label.trim().is_empty() { a.pkg.clone() } else { a.label },
                pkg: a.pkg,
                user_id: None,
                profile_kind: None,
                // A removed app is neither on nor off: it isn't there.
                off: a.off && !a.removed,
            },
            system: a.system,
            removed: a.removed,
            no_launcher: a.no_launcher,
        })
        .collect();
    listed.sort_by_cached_key(|a| (crate::search::sort_key(&a.app.label), a.app.pkg.clone()));
    listed
}

/// Puts a phone's apps in name order, Chinese names by their pinyin among
/// the others (微信 under W), the way the phone's launcher lists them; the
/// phone itself sends them in code point order, which leaves Chinese names
/// in no order a reader can follow (#857). An app and its clone keep the
/// main profile first.
fn sort_apps(apps: &mut [App]) {
    apps.sort_by_cached_key(|a| (crate::search::sort_key(&a.label), a.user_id.unwrap_or(0)));
}

fn saved_apps_path(data_dir: &Path, device: &DeviceId) -> PathBuf {
    data_dir.join("cache").join("apps").join(format!("{device}.json"))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedApp {
    pkg: String,
    label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile_kind: Option<String>,
}

/// What a phone calls `app_key`, as its saved app list says.
pub fn saved_label(data_dir: &Path, device: &DeviceId, app_key: &str) -> Option<String> {
    saved_apps(data_dir, device)?.into_iter().find(|a| a.key() == app_key).map(|a| a.label)
}

/// Known secondary profile kind (`"work"` or `"clone"`) for a cached app key.
pub fn app_profile_kind(device: &DeviceId, app_key: &str) -> Option<String> {
    state(|s| match s.apps.get(device) {
        Some(Apps::Ready(list)) => {
            list.iter().find(|a| a.key() == app_key).and_then(|a| a.profile_kind.clone())
        }
        _ => None,
    })
}

/// The phone's apps as an earlier run saved them, with the icons it kept.
fn saved_apps(data_dir: &Path, device: &DeviceId) -> Option<Vec<App>> {
    let bytes = std::fs::read(saved_apps_path(data_dir, device)).ok()?;
    let saved: Vec<SavedApp> = serde_json::from_slice(&bytes).ok()?;
    let apps: Vec<App> = saved
        .into_iter()
        .filter(|a| nectarlink_core::is_package_name(&a.pkg))
        .filter_map(|a| {
            let user_id = match a.user_id {
                None | Some(0) => None,
                Some(u) if u <= nectarlink_core::MIRROR_MAX_APP_USER => Some(u),
                Some(_) => return None,
            };
            let profile_kind = match (user_id, a.profile_kind.as_deref()) {
                (Some(_), Some("work")) => Some("work".to_owned()),
                (Some(_), Some("clone")) => Some("clone".to_owned()),
                _ => None,
            };
            let key = nectarlink_core::app_key(&a.pkg, user_id);
            Some(App {
                icon: crate::icons::existing(data_dir, &key),
                pkg: a.pkg,
                label: a.label,
                user_id,
                profile_kind,
                off: false,
            })
        })
        .collect();
    (!apps.is_empty()).then_some(apps)
}

/// Keeps the apps that open for the next run; turned-off ones live only as
/// long as the list on screen (#762).
fn save_apps(data_dir: &Path, device: &DeviceId, apps: &[App]) {
    let path = saved_apps_path(data_dir, device);
    let saved: Vec<SavedApp> = apps
        .iter()
        .filter(|a| !a.off)
        .map(|a| SavedApp {
            pkg: a.pkg.clone(),
            label: a.label.clone(),
            user_id: a.user_id,
            profile_kind: a.profile_kind.clone(),
        })
        .collect();
    let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&saved).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, &path)
    });
    if let Err(e) = written {
        tracing::warn!(error = %e, "can't save a phone's apps");
    }
}

/// Returns cached `(app_key, label, profile_kind)` tuples for `device`
/// synchronously (0 ms) for the Command Palette, placing recently mirrored apps
/// first and triggering a background app list load if not yet cached.
pub fn palette_apps(device: DeviceId) -> Vec<(String, String, Option<String>)> {
    let recent = recent_apps(&device);
    let current = apps(&device);
    let (app_names, can_load) = core_host::host().hub.read(|s| {
        let online = s
            .devices
            .iter()
            .any(|d| d.id == device && matches!(d.link, nectarlink_core::LinkState::Online { .. }));
        let avail = s.matrices.get(&device).and_then(|m| m.state("mirroring.app_windows"))
            == Some(nectarlink_core::FeatureState::Available);
        (s.app_names.clone(), online && avail)
    });

    if current.is_none() && can_load {
        load_apps(device);
    }

    // Turned-off apps don't open (#762).
    let (ready_list, off_keys): (Vec<App>, std::collections::HashSet<String>) = match current {
        Some(Apps::Ready(list)) => {
            let off = list.iter().filter(|a| a.off).map(App::key).collect();
            (list.into_iter().filter(|a| !a.off).collect(), off)
        }
        _ => (Vec::new(), std::collections::HashSet::new()),
    };

    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();

    for key in &recent {
        let key_trim = key.trim();
        if key_trim.is_empty() || off_keys.contains(key_trim) {
            continue;
        }
        let raw_pkg = nectarlink_core::parse_app_key(key_trim).map_or(key_trim, |(pkg, _)| pkg);
        let matched = ready_list.iter().find(|a| a.key() == key_trim);
        let label = matched
            .map(|a| a.label.clone())
            .or_else(|| app_names.get(raw_pkg).cloned())
            .unwrap_or_else(|| raw_pkg.rsplit('.').next().unwrap_or(raw_pkg).to_owned());
        let profile_kind = matched.and_then(|a| a.profile_kind.clone()).or_else(|| {
            nectarlink_core::parse_app_key(key_trim).and_then(|(_, u)| u.map(|_| "clone".to_owned()))
        });
        if !label.trim().is_empty() && seen.insert(key_trim.to_owned()) {
            out.push((key_trim.to_owned(), label, profile_kind));
        }
    }

    for a in ready_list {
        let key = a.key();
        let label_trim = a.label.trim();
        if !key.trim().is_empty() && !label_trim.is_empty() && seen.insert(key.clone()) {
            out.push((key, label_trim.to_owned(), a.profile_kind));
        }
    }

    for (pkg, label) in app_names {
        let pkg_trim = pkg.trim();
        let label_trim = label.trim();
        if !pkg_trim.is_empty() && !label_trim.is_empty() && seen.insert(pkg_trim.to_owned()) {
            out.push((pkg_trim.to_owned(), label_trim.to_owned(), None));
        }
    }

    out
}

/// The size of `window`'s picture as the phone last sent it, in pixels.
pub(crate) fn stream_size(window: &Window) -> Option<(u32, u32)> {
    LAST_CONFIG.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(window).copied())
}

/// The PC's mouse, keyboard, and gamepad on a mirrored screen or app window,
/// sent in order. A HarmonyOS phone set up for HDC gets it that way (#541).
pub fn input(window: Window, input: nectarlink_core::MirrorInput) {
    if crate::hdc::controls(&window) {
        crate::hdc::input(window, input);
        return;
    }
    static QUEUE: std::sync::OnceLock<
        tokio::sync::mpsc::UnboundedSender<(Window, nectarlink_core::MirrorInput)>,
    > = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (queue, mut inputs) =
            tokio::sync::mpsc::unbounded_channel::<(Window, nectarlink_core::MirrorInput)>();
        core_host::spawn(async move {
            while let Some((window, input)) = inputs.recv().await {
                if let Some(node) = core_host::node()
                    && let Err(e) = node.mirror_input(window.device, window.session, input).await
                {
                    tracing::debug!(error = %e, "input didn't reach the phone");
                }
            }
        });
        queue
    });
    let _ = queue.send((window, input));
}

/// Resolves the currently active or showing mirror window.
fn active_or_showing_window() -> Option<Window> {
    state(|s| {
        if let Some(active) = s.active_window
            && s.windows.get(&active).is_some_and(|w| matches!(w.phase, Phase::Showing))
        {
            return Some(active);
        }
        s.windows.iter().find(|(_, shown)| matches!(shown.phase, Phase::Showing)).map(|(w, _)| *w)
    })
}

fn dropped_paths(urls: &QStringList) -> Vec<PathBuf> {
    QList::<QString>::from(urls)
        .iter()
        .filter_map(|url| QUrl::from(url).to_local_file())
        .map(|path| PathBuf::from(String::from(&path)))
        .filter(|path| path.is_absolute() && (path.is_file() || path.is_dir()))
        .collect()
}

/// The Android apps (.apk files) among dropped or picked files, which a
/// phone offers to install (#442, #762); anything else is left out.
pub fn apk_paths(urls: &QStringList) -> Vec<PathBuf> {
    dropped_paths(urls)
        .into_iter()
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")))
        .collect()
}

/// Sends files to the phone shown in the window that received the drop.
pub fn drop_files(window: Window, urls: &QStringList) -> bool {
    let paths = dropped_paths(urls);
    if paths.is_empty() || !matches!(phase(&window), Some(Phase::Showing)) {
        return false;
    }
    let online = core_host::host()
        .hub
        .read(|s| s.device(&window.device).is_some_and(|d| matches!(d.link, LinkState::Online { .. })));
    if !online {
        return false;
    }
    let notice = if paths.len() == 1 {
        let name = paths[0].file_name().and_then(|n| n.to_str()).unwrap_or("file");
        tr!("Mirror", "Sending %1…", name)
    } else {
        tr!("Mirror", "Sending %1 files…", paths.len())
    };
    set_notice(window, notice);
    crate::transfers::send(window.device, paths);
    true
}

/// Whether the phone said its system won't take this PC's taps and keys
/// (`input.assist_blocked`, HarmonyOS 5 and later, #541), from the state of
/// its `mirroring.control`. Its whole-screen window then shows it view-only,
/// says why, and never asks the phone to turn control on.
pub fn input_blocked(control: Option<nectarlink_core::FeatureState>) -> bool {
    matches!(
        control,
        Some(nectarlink_core::FeatureState::Unsupported {
            reason: nectarlink_core::features::UnsupportedReason::HarmonyOs
        })
    )
}

/// [`input_blocked`] for a paired phone, as this PC last heard from it.
pub(crate) fn phone_input_blocked(device: &DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| input_blocked(s.matrices.get(device).and_then(|m| m.state("mirroring.control"))))
}

/// Requests remote input control from the phone for `key` and shows a guidance banner.
pub fn request_control(key: &str) {
    let Some(window) = Window::parse(key) else { return };
    // The phone can't turn control on (#541): no notice that says it can, and
    // no touch to wake a prompt it never shows.
    if window.session == MIRROR_SCREEN && phone_input_blocked(&window.device) {
        return;
    }
    set_notice_for(
        window,
        tr!("Mirror", "On your phone, tap Allow / turn on Control from your PC in NectarLink"),
        CONTROL_NOTICE_DURATION,
    );
    // Ask through `perm.ask` so Android posts a high-priority notification
    // opening Settings > System & power (#1312); keep the wake touch below
    // for older Android builds and phones with notifications muted.
    if let Some(node) = core_host::node().filter(|_| control_ask_due(window.device, Instant::now())) {
        let device = window.device;
        core_host::spawn(async move {
            if let Err(e) = node.ask_peer(device, CONTROL_ASK_WHAT).await {
                tracing::debug!(peer = %device.short(), error = %e, "perm.ask for control skipped");
            }
        });
    }
    input(
        window,
        nectarlink_core::MirrorInput::Touch {
            action: nectarlink_core::TouchAction::Up,
            x: 0.5,
            y: 0.5,
            pointer: 0,
        },
    );
}

/// Notifies PC-to-phone cursor/keyboard Flow when the mouse enters `key`.
pub fn enter_window(key: &str) {
    if let Some(win) = Window::parse(key) {
        state(|s| {
            s.active_window = Some(win);
        });
        crate::input_share::enter_remote(win.device);
    }
}

/// Notifies PC-to-phone cursor/keyboard Flow when the mouse leaves a mirror window.
pub fn leave_window() {
    let _ = crate::input_share::leave_remote();
}

/// Records text that arrived from a remote device so focus/hover sync never echoes it back.
#[allow(dead_code)]
pub fn note_remote_clipboard(text: &str) {
    let normalized = text.replace("\r\n", "\n");
    state(|s| {
        s.last_focus_clip = Some(normalized);
    });
}

/// Synchronizes the clipboard from PC to `device` only if the clipboard contains new text.
pub fn sync_clipboard_for_device(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let can_send = core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("clipboard.pc_to_phone"))
            == Some(nectarlink_core::FeatureState::Available)
    });
    if !can_send {
        return;
    }

    // A History only app's copy still goes, kept out of history (#1279).
    if let (crate::platform::clipboard::Clip::Text { text, html, rtf }, no_history) =
        crate::platform::clipboard::read_for_sync()
        && !text.is_empty()
    {
        let normalized = text.replace("\r\n", "\n");
        let changed = state(|s| {
            if s.last_focus_clip.as_deref() == Some(normalized.as_str()) {
                false
            } else {
                s.last_focus_clip = Some(normalized);
                true
            }
        });
        if changed {
            core_host::spawn(async move {
                let _ =
                    node.send_clipboard_rich_with_options(device, text, html, rtf, false, no_history).await;
            });
        }
    }
}

/// Sends the PC's clipboard to the phone when `window` gains focus, if
/// "Clipboard follows control" is on.
pub fn sync_clipboard_on_focus(window: Window) {
    state(|s| {
        s.active_window = Some(window);
    });
    if crate::settings::flow_follow_clipboard() {
        sync_clipboard_for_device(window.device);
    }
}

/// Standard XInput / Xbox left thumbstick deadzone.
#[allow(dead_code)]
pub const LEFT_THUMB_DEADZONE: i16 = 7849;
/// Standard XInput / Xbox right thumbstick deadzone.
#[allow(dead_code)]
pub const RIGHT_THUMB_DEADZONE: i16 = 8689;
/// Standard XInput / Xbox trigger threshold.
#[allow(dead_code)]
pub const TRIGGER_THRESHOLD: u8 = 30;

/// Normalized controller snapshot forwarded via [`nectarlink_core::MirrorInput::Gamepad`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GamepadState {
    pub buttons: u16,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub lt: u8,
    pub rt: u8,
}

impl GamepadState {
    /// Converts this controller snapshot into a [`nectarlink_core::MirrorInput::Gamepad`] message.
    pub fn to_mirror_input(self) -> nectarlink_core::MirrorInput {
        nectarlink_core::MirrorInput::Gamepad {
            buttons: self.buttons,
            lx: self.lx,
            ly: self.ly,
            rx: self.rx,
            ry: self.ry,
            lt: self.lt,
            rt: self.rt,
        }
    }
}

#[allow(dead_code)]
fn deadzone_axis(val: i16, deadzone: i16) -> i16 {
    if val.saturating_abs() <= deadzone { 0 } else { val }
}

/// Applies stick deadzones and trigger thresholds so idle controller noise does
/// not generate redundant [`nectarlink_core::MirrorInput::Gamepad`] frames.
#[allow(dead_code)]
pub fn normalize_gamepad_state(raw: GamepadState) -> GamepadState {
    GamepadState {
        buttons: raw.buttons,
        lx: deadzone_axis(raw.lx, LEFT_THUMB_DEADZONE),
        ly: deadzone_axis(raw.ly, LEFT_THUMB_DEADZONE),
        rx: deadzone_axis(raw.rx, RIGHT_THUMB_DEADZONE),
        ry: deadzone_axis(raw.ry, RIGHT_THUMB_DEADZONE),
        lt: if raw.lt <= TRIGGER_THRESHOLD { 0 } else { raw.lt },
        rt: if raw.rt <= TRIGGER_THRESHOLD { 0 } else { raw.rt },
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn poll_xinput_gamepad() -> Option<GamepadState> {
    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    for user_index in 0..4u32 {
        let mut xstate = XINPUT_STATE::default();
        // SAFETY: xstate is a valid stack-allocated XINPUT_STATE for slot 0..3.
        if unsafe { XInputGetState(user_index, &mut xstate) } == 0 {
            let gp = xstate.Gamepad;
            return Some(normalize_gamepad_state(GamepadState {
                buttons: gp.wButtons.0,
                lx: gp.sThumbLX,
                ly: gp.sThumbLY,
                rx: gp.sThumbRX,
                ry: gp.sThumbRY,
                lt: gp.bLeftTrigger,
                rt: gp.bRightTrigger,
            }));
        }
    }
    None
}

#[cfg(windows)]
fn poll_winrt_gamepad() -> Option<GamepadState> {
    use windows::Gaming::Input::{Gamepad, GamepadButtons};
    let gamepads = Gamepad::Gamepads().ok()?;
    if gamepads.Size().ok()? == 0 {
        return None;
    }
    let pad = gamepads.GetAt(0).ok()?;
    let reading = pad.GetCurrentReading().ok()?;
    let b = reading.Buttons;
    let mut buttons = 0u16;
    if (b & GamepadButtons::DPadUp) != GamepadButtons::None {
        buttons |= 0x0001;
    }
    if (b & GamepadButtons::DPadDown) != GamepadButtons::None {
        buttons |= 0x0002;
    }
    if (b & GamepadButtons::DPadLeft) != GamepadButtons::None {
        buttons |= 0x0004;
    }
    if (b & GamepadButtons::DPadRight) != GamepadButtons::None {
        buttons |= 0x0008;
    }
    if (b & GamepadButtons::Menu) != GamepadButtons::None {
        buttons |= 0x0010;
    }
    if (b & GamepadButtons::View) != GamepadButtons::None {
        buttons |= 0x0020;
    }
    if (b & GamepadButtons::LeftThumbstick) != GamepadButtons::None {
        buttons |= 0x0040;
    }
    if (b & GamepadButtons::RightThumbstick) != GamepadButtons::None {
        buttons |= 0x0080;
    }
    if (b & GamepadButtons::LeftShoulder) != GamepadButtons::None {
        buttons |= 0x0100;
    }
    if (b & GamepadButtons::RightShoulder) != GamepadButtons::None {
        buttons |= 0x0200;
    }
    if (b & GamepadButtons::A) != GamepadButtons::None {
        buttons |= 0x1000;
    }
    if (b & GamepadButtons::B) != GamepadButtons::None {
        buttons |= 0x2000;
    }
    if (b & GamepadButtons::X) != GamepadButtons::None {
        buttons |= 0x4000;
    }
    if (b & GamepadButtons::Y) != GamepadButtons::None {
        buttons |= 0x8000;
    }
    let scale_axis = |v: f64| -> i16 { (v.clamp(-1.0, 1.0) * f64::from(i16::MAX)).round() as i16 };
    let scale_trigger = |v: f64| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    Some(normalize_gamepad_state(GamepadState {
        buttons,
        lx: scale_axis(reading.LeftThumbstickX),
        ly: scale_axis(reading.LeftThumbstickY),
        rx: scale_axis(reading.RightThumbstickX),
        ry: scale_axis(reading.RightThumbstickY),
        lt: scale_trigger(reading.LeftTrigger),
        rt: scale_trigger(reading.RightTrigger),
    }))
}

#[cfg(windows)]
fn poll_gamepad() -> Option<GamepadState> {
    poll_xinput_gamepad().or_else(poll_winrt_gamepad)
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct JsEvent {
    time: u32,
    value: i16,
    type_: u8,
    number: u8,
}

#[cfg(target_os = "linux")]
fn apply_js_event(state: &mut GamepadState, ev: JsEvent) {
    let kind = ev.type_ & !0x80; // Mask out JS_EVENT_INIT (0x80).
    match kind {
        0x01 => {
            // JS_EVENT_BUTTON
            let mask: u16 = match ev.number {
                0 => 0x1000,  // A
                1 => 0x2000,  // B
                2 => 0x4000,  // X
                3 => 0x8000,  // Y
                4 => 0x0100,  // LB
                5 => 0x0200,  // RB
                6 => 0x0020,  // View / Back
                7 => 0x0010,  // Menu / Start
                9 => 0x0040,  // LThumb
                10 => 0x0080, // RThumb
                12 => 0x0001, // DPad Up
                13 => 0x0002, // DPad Down
                14 => 0x0004, // DPad Left
                15 => 0x0008, // DPad Right
                _ => 0,
            };
            if mask != 0 {
                if ev.value != 0 {
                    state.buttons |= mask;
                } else {
                    state.buttons &= !mask;
                }
            }
        }
        0x02 => {
            // JS_EVENT_AXIS
            match ev.number {
                0 => state.lx = ev.value,
                1 => state.ly = ev.value.saturating_neg(),
                2 => {
                    state.lt = ((i32::from(ev.value) + 32768) * 255 / 65535).clamp(0, 255) as u8;
                }
                3 => state.rx = ev.value,
                4 => state.ry = ev.value.saturating_neg(),
                5 => {
                    state.rt = ((i32::from(ev.value) + 32768) * 255 / 65535).clamp(0, 255) as u8;
                }
                6 => {
                    state.buttons &= !(0x0004 | 0x0008);
                    if ev.value < 0 {
                        state.buttons |= 0x0004; // DPad Left
                    } else if ev.value > 0 {
                        state.buttons |= 0x0008; // DPad Right
                    }
                }
                7 => {
                    state.buttons &= !(0x0001 | 0x0002);
                    if ev.value < 0 {
                        state.buttons |= 0x0001; // DPad Up
                    } else if ev.value > 0 {
                        state.buttons |= 0x0002; // DPad Down
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// Whether `/dev/input/js{n}` is a game controller: one with the gamepad
/// buttons (`BTN_GAMEPAD`), unlike a sensor or a flight stick.
#[cfg(target_os = "linux")]
fn is_gamepad(n: usize) -> bool {
    std::fs::read_to_string(format!("/sys/class/input/js{n}/device/capabilities/key"))
        .is_ok_and(|caps| has_key(&caps, BTN_GAMEPAD, usize::BITS))
}

/// The first gamepad button (`BTN_SOUTH`).
#[cfg(any(target_os = "linux", test))]
const BTN_GAMEPAD: u32 = 0x130;

/// Whether a sysfs key bitmap (hex words, most significant first, each
/// `word_bits` wide) has `code` set.
#[cfg(any(target_os = "linux", test))]
fn has_key(caps: &str, code: u32, word_bits: u32) -> bool {
    let words: Vec<&str> = caps.split_whitespace().collect();
    let index = (code / word_bits) as usize;
    let Some(word) = words.len().checked_sub(index + 1).and_then(|i| words.get(i)) else { return false };
    u64::from_str_radix(word, 16).is_ok_and(|w| w >> (code % word_bits) & 1 == 1)
}

#[cfg(target_os = "linux")]
struct LinuxGamepadPoller {
    fd: std::ffi::c_int,
    state: GamepadState,
}

#[cfg(target_os = "linux")]
impl Default for LinuxGamepadPoller {
    fn default() -> Self {
        Self { fd: -1, state: GamepadState::default() }
    }
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn poll_gamepad() -> Option<GamepadState> {
    static POLLER: Mutex<LinuxGamepadPoller> = Mutex::new(LinuxGamepadPoller {
        fd: -1,
        state: GamepadState { buttons: 0, lx: 0, ly: 0, rx: 0, ry: 0, lt: 0, rt: 0 },
    });
    let mut poller = POLLER.lock().unwrap_or_else(|e| e.into_inner());
    if poller.fd < 0 {
        let paths = [c"/dev/input/js0", c"/dev/input/js1", c"/dev/input/js2", c"/dev/input/js3"];
        for (n, path) in paths.into_iter().enumerate() {
            // Not every joystick device is a controller: a laptop's accelerometer
            // is one too, and its tilt read as a held stick scrolled the phone (#332).
            if !is_gamepad(n) {
                continue;
            }
            let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK) };
            if fd >= 0 {
                poller.fd = fd;
                poller.state = GamepadState::default();
                break;
            }
        }
    }
    if poller.fd < 0 {
        return None;
    }

    loop {
        let mut ev = JsEvent { time: 0, value: 0, type_: 0, number: 0 };
        let n = unsafe {
            libc::read(poller.fd, (&mut ev as *mut JsEvent).cast(), std::mem::size_of::<JsEvent>())
        };
        if n == std::mem::size_of::<JsEvent>() as isize {
            apply_js_event(&mut poller.state, ev);
        } else if n < 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if err == libc::EAGAIN || err == libc::EWOULDBLOCK {
                break;
            }
            unsafe {
                libc::close(poller.fd);
            }
            poller.fd = -1;
            poller.state = GamepadState::default();
            return None;
        } else {
            unsafe {
                libc::close(poller.fd);
            }
            poller.fd = -1;
            poller.state = GamepadState::default();
            return None;
        }
    }

    Some(normalize_gamepad_state(poller.state))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn poll_gamepad() -> Option<GamepadState> {
    None
}

fn ensure_gamepad_loop() {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    core_host::spawn(async move {
        let mut last_state = GamepadState::default();
        loop {
            let target = active_or_showing_window().filter(|w| matches!(phase(w), Some(Phase::Showing)));
            let Some(window) = target else {
                RUNNING.store(false, Ordering::Release);
                // A window that started showing just now found the loop still
                // running and left it to this one.
                let showing =
                    active_or_showing_window().is_some_and(|w| matches!(phase(&w), Some(Phase::Showing)));
                if showing && !RUNNING.swap(true, Ordering::AcqRel) {
                    continue;
                }
                break;
            };
            match poll_gamepad() {
                Some(current) => {
                    if current != last_state {
                        last_state = current;
                        input(window, current.to_mirror_input());
                    }
                    tokio::time::sleep(Duration::from_millis(16)).await;
                }
                None => {
                    if last_state != GamepadState::default() {
                        last_state = GamepadState::default();
                        input(window, last_state.to_mirror_input());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        }
    });
}

/// Where the core puts a phone's video (or the screen's sound, from a
/// stream of its own): only for mirrorings this PC asked for.
pub fn sink(device: &DeviceId, session: u32) -> Option<Arc<dyn MirrorSink>> {
    let window = Window { device: *device, session };
    matches!(phase(&window), Some(Phase::Asking | Phase::Showing))
        .then(|| Arc::new(Sink::new(window)) as Arc<dyn MirrorSink>)
        // No window: phone screen as webcam, if it was asked for.
        .or_else(|| if session == MIRROR_SCREEN { crate::webcam::mirror_sink(device) } else { None })
        // No window: the phone's sound on its own, if it was asked for.
        .or_else(|| if session == MIRROR_SCREEN { crate::phone_sound::sink(device) } else { None })
}

enum Item {
    Config(MirrorConfig),
    Packet { keyframe: bool, time_us: u64, data: Vec<u8>, sequence: usize, received: Instant },
    Ended,
}

/// Hands the core's packets to the decoder thread, or its sound to the
/// player; each starts with its stream's first packet (the format).
struct Sink {
    window: Window,
    video: OnceLock<Video>,
    sound: Mutex<Option<Player>>,
}

/// Asks the phone for a keyframe, at most every 500 ms per window: a
/// decoder that's behind would otherwise ask on every dropped frame.
fn ask_keyframe(window: Window) {
    static ASKED: Mutex<Option<HashMap<Window, std::time::Instant>>> = Mutex::new(None);
    {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        let asked = asked.get_or_insert_with(HashMap::new);
        if asked.get(&window).is_some_and(|at| at.elapsed() < Duration::from_millis(500)) {
            return;
        }
        asked.insert(window, std::time::Instant::now());
    }
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.mirror_keyframe(window.device, window.session).await });
    }
}

/// Set when the app quits: decoder threads end instead of waiting for packets.
static STOPPING: AtomicBool = AtomicBool::new(false);
/// The decoder threads, so quitting can wait for them.
static DECODERS: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());
/// How often an idle decoder looks at [`STOPPING`].
const STOP_CHECK: Duration = Duration::from_millis(100);
/// How long quitting waits for a decoder in the middle of a picture.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// Ends every decoder thread and waits for it. Call before the core and Qt go
/// away: a decoder still running while the process exits used the GPU driver
/// after it was unloaded, and the app crashed on quit (Linux, an app window open).
pub fn stop_decoders() {
    STOPPING.store(true, Ordering::Release);
    let threads = std::mem::take(&mut *DECODERS.lock().unwrap_or_else(|e| e.into_inner()));
    let left = join_by(threads, Instant::now() + STOP_WAIT);
    if left > 0 {
        tracing::warn!(left, "mirror decoders still busy at quit");
    }
}

/// Joins the threads that finish before `deadline`; returns how many didn't.
fn join_by(threads: Vec<std::thread::JoinHandle<()>>, deadline: Instant) -> usize {
    let mut left = 0;
    for thread in threads {
        while !thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            left += 1;
        }
    }
    left
}

/// The next item for a decoder, or `None` once the stream ends or the app quits.
fn next_item(items: &Receiver<Item>, stopping: &AtomicBool) -> Option<Item> {
    loop {
        if stopping.load(Ordering::Acquire) {
            return None;
        }
        match items.recv_timeout(STOP_CHECK) {
            Ok(item) => return Some(item),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// The decoder thread's end of a sink.
struct Video {
    queue: SyncSender<Item>,
    /// Packets waiting for the decoder.
    waiting: Arc<AtomicUsize>,
    sequence: AtomicUsize,
}

impl Sink {
    fn new(window: Window) -> Sink {
        Sink { window, video: OnceLock::new(), sound: Mutex::new(None) }
    }
}

impl Video {
    /// Starts the decoder thread for a stream whose first config says `codec`.
    fn start(window: Window, codec: String) -> Video {
        let (queue, items) = sync_channel(BACKLOG);
        let waiting = Arc::new(AtomicUsize::new(0));
        let counter = waiting.clone();
        if STOPPING.load(Ordering::Acquire) {
            return Video { queue, waiting, sequence: AtomicUsize::new(0) };
        }
        let started = std::thread::Builder::new()
            .name("mirror-decoder".into())
            .spawn(move || decode(window, &codec, &items, &counter));
        match started {
            Ok(thread) => {
                let mut threads = DECODERS.lock().unwrap_or_else(|e| e.into_inner());
                threads.retain(|t| !t.is_finished());
                threads.push(thread);
            }
            Err(e) => tracing::error!(error = %e, "can't start the video decoder"),
        }
        Video { queue, waiting, sequence: AtomicUsize::new(0) }
    }
}

/// How long to wait for the window to finish copying the last picture before
/// showing a new one. With more packets queued, a newer picture replaces it
/// soon, so it isn't worth waiting for; the last one queued may be all a still
/// screen sends, so it waits a little rather than leave the window behind.
#[cfg_attr(not(windows), allow(dead_code))]
fn publish_wait_ms(waiting: usize) -> u32 {
    if waiting == 0 { 8 } else { 0 }
}

/// Whether a stream already running (`previous_*` is the last config it sent)
/// now comes at another size or in another codec.
fn stream_format_changed(
    previous_size: Option<(u32, u32)>,
    size: (u32, u32),
    previous_codec: Option<VideoCodec>,
    codec: VideoCodec,
) -> bool {
    previous_size.is_some_and(|s| s != size) || previous_codec.is_some_and(|c| c != codec)
}

impl Sink {
    fn keyframe_please(&self) {
        ask_keyframe(self.window);
    }
}

impl MirrorSink for Sink {
    fn config(&self, config: MirrorConfig) {
        // A picture is coming: this quality works on this phone.
        if self.window.session == MIRROR_SCREEN {
            set_unproven(self.window.device, false);
        }
        tracing::info!(
            width = config.width,
            height = config.height,
            session = self.window.session,
            "mirror stream size"
        );
        let previous_size = LAST_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.window, (config.width, config.height));
        let codec = VideoCodec::from_name(&config.codec);
        let previous = LAST_CODEC
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.window, codec);
        if previous.is_some_and(|c| c != codec)
            && let Some(sps) = LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        {
            sps.remove(&self.window);
        }
        let format_changed =
            stream_format_changed(previous_size, (config.width, config.height), previous, codec);
        let mut finish_recording = false;
        if let Some(rec) =
            RECORDERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.get_mut(&self.window))
        {
            if format_changed && rec.is_writing() {
                finish_recording = true;
            } else {
                rec.on_config(config.width, config.height);
                rec.set_codec(codec);
            }
        }
        // A saved file holds one size and codec: the phone turned or the window
        // resized, so save what's recorded so far while it still plays.
        if finish_recording {
            stop_recording(self.window);
        }
        let video = self.video.get_or_init(|| Video::start(self.window, config.codec.clone()));
        // The format matters: wait for room rather than drop it.
        let _ = video.queue.send(Item::Config(config));
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        if keyframe {
            let codec = codec_of(&self.window);
            let mut sps_map = LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner());
            let entry = sps_map.get_or_insert_with(HashMap::new).entry(self.window).or_default();
            merge_sps_pps(codec, entry, &data);
        }
        if ACTIVE_RECORDERS.load(Ordering::Relaxed) > 0
            && let Some(rec) = RECORDERS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
                .and_then(|m| m.get_mut(&self.window))
            && let Err(e) = rec.on_packet(keyframe, time_us, &data)
        {
            tracing::warn!(error = %e, "mirror recording packet failed");
        }
        let Some(video) = self.video.get() else { return };
        let sequence = video.sequence.fetch_add(1, Ordering::Relaxed);
        // Count before publishing: the decoder can receive immediately.
        video.waiting.fetch_add(1, Ordering::AcqRel);
        match video.queue.try_send(Item::Packet {
            keyframe,
            time_us,
            data,
            sequence,
            received: Instant::now(),
        }) {
            Ok(()) => {}
            Err(TrySendError::Disconnected(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
            }
            // The decoder is behind; it starts over at the next keyframe.
            Err(TrySendError::Full(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
                self.keyframe_please();
            }
        }
    }

    fn ended(&self) {
        stop_recording(self.window);
        if let Some(video) = self.video.get() {
            let _ = video.queue.send(Item::Ended);
        }
    }

    fn audio_config(&self, config: MirrorAudioConfig) {
        LAST_AUDIO_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.window.device, (config.rate, config.channels));
        if self.window.session == MIRROR_SCREEN
            && ACTIVE_RECORDERS.load(Ordering::Relaxed) > 0
            && let Some(rec) = RECORDERS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
                .and_then(|m| m.get_mut(&self.window))
        {
            rec.on_audio_config(config.rate, config.channels);
        }
        let mut sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        // A new format: a new player (the old one ends when dropped).
        *sound = match Player::start(config.rate, u16::from(config.channels)) {
            Ok(player) => Some(player),
            Err(e) => {
                tracing::warn!(error = %e, "can't play the phone's sound");
                None
            }
        };
        set_sound(self.window.device, sound.is_some());
        if sound.is_some() {
            crate::phone_sound::tell_phone(self.window.device);
        }
    }

    fn audio(&self, time_us: u64, mut data: Vec<u8>) {
        if self.window.session == MIRROR_SCREEN
            && ACTIVE_RECORDERS.load(Ordering::Relaxed) > 0
            && let Some(rec) = RECORDERS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
                .and_then(|m| m.get_mut(&self.window))
            && let Err(e) = rec.on_audio(time_us, &data)
        {
            tracing::debug!(error = %e, "mirror recording audio packet failed");
        }
        if muted() {
            return;
        }
        // After the recording, which keeps the phone's own level.
        crate::phone_sound::apply_volume(&mut data);
        if let Some(player) = self.sound.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            player.push(data);
        }
    }

    fn audio_ended(&self) {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).take();
        set_sound(self.window.device, false);
    }
}

/// The decoder thread: decodes everything (later pictures depend on
/// earlier ones), shows the newest picture of each batch.
fn decode(window: Window, codec: &str, items: &Receiver<Item>, waiting: &AtomicUsize) {
    let stream = window.key();
    // On the GPU when the PC has one (falling back to software on its own),
    // so big phone screens and several app windows stay smooth. In the first
    // config's codec, so an H.265 stream doesn't start an H.264 decoder only
    // to replace it at once.
    let mut decoder = match Decoder::new_gpu(codec) {
        Ok(decoder) => decoder,
        Err(e) if codec != "h264" => {
            tracing::error!(error = %e, %codec, "no decoder for codec");
            set_phase(
                window,
                Phase::Ended(Some(format!("This PC can't decode {} video.", codec.to_uppercase()))),
            );
            return;
        }
        Err(e) => {
            tracing::error!(error = %e, "no H.264 decoder");
            // Windows N editions have no decoder until the Media Feature Pack is added (#883).
            #[cfg(windows)]
            let needs_media_pack = !crate::platform::h264::media_foundation_available();
            #[cfg(not(windows))]
            let needs_media_pack = false;
            let message = if needs_media_pack {
                tr!(
                    "Mirror",
                    "Showing the phone's video needs Windows' Media Feature Pack. Add it in Settings › System › Optional features."
                )
            } else {
                tr!("Mirror", "This PC can't decode the phone's video.")
            };
            set_phase(window, Phase::Ended(Some(message)));
            return;
        }
    };
    // No `gpu` on macOS yet: VideoToolbox starts at the first picture and logs it then (#1156).
    tracing::info!(gpu = decoder.gpu_known(), codec = decoder.codec(), "mirror decoder ready");
    let keyframe_please = || ask_keyframe(window);
    let mut size = (0, 0);
    #[cfg(windows)]
    let mut gpu_publisher = crate::platform::gpu_video::GpuVideoPublisher::new();
    #[cfg(windows)]
    let mut gpu_disabled = false;
    #[cfg(windows)]
    let mut last_saved_epoch = 0u64;
    // After a gap, pictures are garbage until the next keyframe.
    let mut gate = DecodeGate::new();
    let mut stats = Stats::new();
    let mut last_shown = Instant::now();
    while let Some(item) = next_item(items, &STOPPING) {
        match item {
            Item::Config(config) => {
                if decoder.codec() != config.codec {
                    match Decoder::new_gpu(&config.codec) {
                        Ok(next) => {
                            decoder = next;
                            #[cfg(windows)]
                            {
                                gpu_disabled = false;
                            }
                            tracing::info!(
                                gpu = decoder.gpu_known(),
                                codec = decoder.codec(),
                                "mirror decoder ready"
                            );
                        }
                        Err(e) => {
                            tracing::error!(error = %e, codec = %config.codec, "no decoder for codec");
                            set_phase(
                                window,
                                Phase::Ended(Some(format!(
                                    "This PC can't decode {} video.",
                                    config.codec.to_uppercase()
                                ))),
                            );
                            return;
                        }
                    }
                } else if size != (0, 0) && size != (config.width, config.height) {
                    decoder.flush();
                }
                size = (config.width, config.height);
                gate.reset();
            }
            Item::Packet { keyframe, time_us, data, sequence, received } => {
                waiting.fetch_sub(1, Ordering::AcqRel);
                let age = received.elapsed();
                stats.queue_age(age);
                let (accept, reset) = gate.packet(sequence, keyframe);
                if reset {
                    decoder.flush();
                    keyframe_please();
                }
                if !accept {
                    keyframe_please();
                    stats.skipped(window);
                    continue;
                }
                let started = Instant::now();
                #[cfg(windows)]
                let decoded_frames = decoder.decode_frames(&data, time_us);
                #[cfg(not(windows))]
                let decoded_frames = decoder.decode(&data, time_us);
                let frames = match decoded_frames {
                    Ok(frames) => frames,
                    Err(e) => {
                        tracing::debug!(error = %e, "a video packet didn't decode");
                        decoder.flush();
                        gate.reset();
                        keyframe_please();
                        // Counted, so a picture that froze on them says so (#1113).
                        stats.failed(window);
                        continue;
                    }
                };
                let decoded = started.elapsed();
                // Decode every contiguous packet to preserve references. Only
                // convert the newest available picture, unless none has been
                // shown for a while. Always show the last queued picture even
                // if it is old: a static screen may not send another one.
                // Recheck after decoding: more packets may have arrived.
                let show = should_show_frame(waiting.load(Ordering::Acquire), last_shown.elapsed());
                if let (Some(frame), true) = (frames.last(), show) {
                    last_shown = Instant::now();
                    let converted = Instant::now();
                    let (w, h) = if size.0 > 0 { size } else { (frame.width, frame.height) };
                    let (src_w, src_h) = (w.min(frame.width), h.min(frame.height));
                    #[cfg(windows)]
                    let gpu_published = if !gpu_disabled && decoder.on_gpu() && src_w > 0 && src_h > 0 {
                        match frame.gpu_surface() {
                            Ok(Some((texture, index))) => {
                                let (dst_w, dst_h) = if w > 0 && h > 0 { (w, h) } else { (src_w, src_h) };
                                gpu_publisher
                                    .set_mutex_wait(publish_wait_ms(waiting.load(Ordering::Acquire)));
                                match gpu_publisher.publish(
                                    &texture,
                                    index,
                                    src_w,
                                    src_h,
                                    dst_w,
                                    dst_h,
                                    frame.colors.bt601,
                                    frame.colors.full_range,
                                ) {
                                    Ok(Some(published)) => {
                                        if ffi::video_gpu_frame(
                                            &stream,
                                            published.width,
                                            published.height,
                                            published.epoch,
                                            published.handle,
                                        ) {
                                            if published.epoch != last_saved_epoch {
                                                if let Some(target) = gpu_publisher.screenshot_target() {
                                                    save_latest_gpu_frame(window, target);
                                                }
                                                last_saved_epoch = published.epoch;
                                            }
                                            true
                                        } else {
                                            tracing::info!(
                                                "GPU video presentation unavailable; falling back to CPU frames"
                                            );
                                            gpu_disabled = true;
                                            false
                                        }
                                    }
                                    Ok(None) => true,
                                    Err(error) => {
                                        tracing::warn!(
                                            %error,
                                            "GPU video conversion unavailable; falling back to CPU frames"
                                        );
                                        gpu_disabled = true;
                                        false
                                    }
                                }
                            }
                            Ok(None) => false,
                            Err(error) => {
                                tracing::warn!(%error, "GPU surface unavailable; falling back to CPU frames");
                                false
                            }
                        }
                    } else {
                        false
                    };
                    #[cfg(not(windows))]
                    let gpu_published = false;

                    if gpu_published {
                        #[cfg(windows)]
                        if window.session == MIRROR_SCREEN
                            && crate::webcam::wants_mirror_frames(window.device)
                            && let Ok(cpu_picture) = decoder.read_frame(frame)
                        {
                            let bgrx = to_bgrx(&cpu_picture, w, h);
                            let tap_fps = crate::settings::mirror_fps().min(60);
                            crate::webcam::feed_mirror_frame(
                                window.device,
                                src_w,
                                src_h,
                                tap_fps,
                                time_us,
                                &bgrx,
                            );
                        }
                        stats.shown(window, decoded, converted.elapsed());
                    } else {
                        #[cfg(windows)]
                        let cpu_picture = match decoder.read_frame(frame) {
                            Ok(picture) => picture,
                            Err(error) => {
                                tracing::warn!(%error, "mirror frame readback failed");
                                decoder.flush();
                                gate.reset();
                                keyframe_please();
                                continue;
                            }
                        };
                        #[cfg(windows)]
                        let picture = &cpu_picture;
                        #[cfg(not(windows))]
                        let picture = frame;
                        let bgrx = to_bgrx(picture, w, h);
                        let tap_webcam = window.session == MIRROR_SCREEN
                            && crate::webcam::wants_mirror_frames(window.device);
                        let tap_fps = if tap_webcam { crate::settings::mirror_fps().min(60) } else { 30 };
                        if (src_w, src_h) == (w, h) || src_w == 0 || src_h == 0 {
                            if tap_webcam {
                                crate::webcam::feed_mirror_frame(
                                    window.device,
                                    src_w,
                                    src_h,
                                    tap_fps,
                                    time_us,
                                    &bgrx,
                                );
                            }
                            ffi::video_frame(&stream, src_w, src_h, &bgrx);
                            save_latest_frame(window, src_w, src_h, bgrx);
                        } else {
                            let scaled = scale_bgrx(&bgrx, src_w, src_h, w, h);
                            if tap_webcam {
                                crate::webcam::feed_mirror_frame(
                                    window.device,
                                    w,
                                    h,
                                    tap_fps,
                                    time_us,
                                    &scaled,
                                );
                            }
                            ffi::video_frame(&stream, w, h, &scaled);
                            save_latest_frame(window, w, h, scaled);
                        }
                        #[cfg(windows)]
                        {
                            last_saved_epoch = 0;
                        }
                        stats.shown(window, decoded, converted.elapsed());
                    }
                } else {
                    stats.skipped(window);
                }
            }
            Item::Ended => break,
        }
    }
    if window.session == MIRROR_SCREEN {
        crate::webcam::on_mirror_stream_ended(window.device);
    }
    clear_window_buffers(&window);
    ffi::video_clear(&stream);
}

fn should_show_frame(queued: usize, since_shown: Duration) -> bool {
    queued == 0 || since_shown >= SHOW_AT_LEAST_EVERY
}

/// A lost packet breaks the reference chain; age alone does not. Resume at
/// a keyframe after a sequence gap, but keep decoding contiguous old packets
/// so that skipping their conversion can catch us up.
struct DecodeGate {
    next: Option<usize>,
    needs_keyframe: bool,
}

impl DecodeGate {
    fn new() -> Self {
        Self { next: None, needs_keyframe: true }
    }

    fn reset(&mut self) {
        self.next = None;
        self.needs_keyframe = true;
    }

    fn packet(&mut self, sequence: usize, keyframe: bool) -> (bool, bool) {
        let gap = self.next.is_some_and(|next| next != sequence);
        self.next = Some(sequence.wrapping_add(1));
        let reset = gap && !self.needs_keyframe;
        self.needs_keyframe |= gap;
        if self.needs_keyframe && !keyframe {
            return (false, reset);
        }
        self.needs_keyframe = false;
        (true, reset)
    }
}

fn scale_bgrx(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dst_w * dst_h * 4) as usize];
    for y in 0..dst_h {
        let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(dst_h)) as usize;
        let src_row = &src[sy * (src_w as usize * 4)..(sy + 1) * (src_w as usize * 4)];
        let dst_row = &mut dst[(y as usize) * (dst_w as usize * 4)..(y as usize + 1) * (dst_w as usize * 4)];
        for x in 0..dst_w as usize {
            let sx = ((x as u64 * u64::from(src_w)) / u64::from(dst_w)) as usize;
            dst_row[x * 4..x * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    }
    dst
}

/// Decode and conversion times, logged now and then.
struct Stats {
    since: Instant,
    shown: u32,
    skipped: u32,
    /// Packets the decoder refused.
    failed: u32,
    decode: Duration,
    convert: Duration,
    queue_max: Duration,
    /// The same, over a shorter stretch, for Adaptive quality.
    adapt: adaptive::Window,
}

impl Stats {
    fn new() -> Stats {
        Stats {
            since: Instant::now(),
            shown: 0,
            skipped: 0,
            failed: 0,
            decode: Duration::ZERO,
            convert: Duration::ZERO,
            queue_max: Duration::ZERO,
            adapt: adaptive::Window::new(),
        }
    }

    /// Feeds Adaptive quality, and logs now and then.
    fn tick(&mut self, window: Window) {
        if let Some(verdict) = self.adapt.verdict() {
            adaptive::report(window, verdict);
        }
        self.maybe_log();
    }

    fn queue_age(&mut self, age: Duration) {
        self.queue_max = self.queue_max.max(age);
    }

    fn shown(&mut self, window: Window, decode: Duration, convert: Duration) {
        self.shown += 1;
        self.decode += decode;
        self.convert += convert;
        self.adapt.shown(decode + convert);
        self.tick(window);
    }

    fn skipped(&mut self, window: Window) {
        self.skipped += 1;
        self.adapt.skipped();
        self.tick(window);
    }

    /// A packet the decoder refused: counted, not fed to Adaptive quality,
    /// which goes by what's shown and skipped.
    fn failed(&mut self, window: Window) {
        self.failed += 1;
        self.tick(window);
    }

    fn maybe_log(&mut self) {
        let elapsed = self.since.elapsed();
        if elapsed < STATS_EVERY {
            return;
        }
        if self.shown == 0 {
            // Decoding but showing nothing: say so rather than go quiet.
            if self.skipped > 0 || self.failed > 0 {
                tracing::warn!(skipped = self.skipped, failed = self.failed, "mirroring: no picture shown");
            }
            self.restart_log();
            return;
        }
        tracing::info!(
            fps = format!("{:.1}", f64::from(self.shown) / elapsed.as_secs_f64()),
            skipped = self.skipped,
            failed = self.failed,
            decode_ms = format!("{:.1}", self.decode.as_secs_f64() * 1000.0 / f64::from(self.shown)),
            convert_ms = format!("{:.1}", self.convert.as_secs_f64() * 1000.0 / f64::from(self.shown)),
            queue_max_ms = self.queue_max.as_millis(),
            "mirroring"
        );
        self.restart_log();
    }

    /// Starts the next logging stretch; Adaptive's runs on its own.
    fn restart_log(&mut self) {
        let adapt = std::mem::replace(&mut self.adapt, adaptive::Window::new());
        *self = Stats { adapt, ..Stats::new() };
    }
}

/// Adaptive quality (#464, #523): the phone is asked for a smaller picture
/// while this PC drops most of what arrives, and the full one again once it
/// has kept up for a while. Each change restarts the stream (a second or two),
/// so it moves slowly.
mod adaptive {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use nectarlink_core::DeviceId;

    use super::{MIRROR_SCREEN, Quality};
    use crate::i18n::tr;

    /// How long each verdict covers.
    const STRETCH: Duration = Duration::from_secs(4);
    /// Kept up this long (and this long since the last change) before stepping back up.
    const UP_AFTER: Duration = Duration::from_secs(90);
    /// The lowest step: 960 pixels at 2 Mbit/s.
    const LOWEST: u8 = 2;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Verdict {
        /// More than half of what arrived wasn't shown.
        Behind,
        /// Almost everything shown, with time to spare.
        Easy,
        Fine,
    }

    /// One stretch of shown and dropped pictures.
    pub struct Window {
        since: Instant,
        shown: u32,
        skipped: u32,
        busy: Duration,
    }

    impl Window {
        pub fn new() -> Window {
            Window { since: Instant::now(), shown: 0, skipped: 0, busy: Duration::ZERO }
        }

        pub fn shown(&mut self, busy: Duration) {
            self.shown += 1;
            self.busy += busy;
        }

        pub fn skipped(&mut self) {
            self.skipped += 1;
        }

        /// A verdict once the stretch is over (and starts the next one).
        pub fn verdict(&mut self) -> Option<Verdict> {
            if self.since.elapsed() < STRETCH {
                return None;
            }
            let verdict = judge(self.shown, self.skipped, self.busy);
            *self = Window::new();
            Some(verdict)
        }
    }

    /// Behind when most pictures were dropped; easy when nearly none were and
    /// each took under 8 ms (half of a 60 fps frame).
    pub fn judge(shown: u32, skipped: u32, busy: Duration) -> Verdict {
        if skipped > 0 && skipped >= shown {
            return Verdict::Behind;
        }
        let per_frame = if shown > 0 { busy / shown } else { Duration::ZERO };
        if skipped * 20 <= shown && per_frame < Duration::from_millis(8) {
            Verdict::Easy
        } else {
            Verdict::Fine
        }
    }

    struct Device {
        level: u8,
        changed: Instant,
        easy_since: Option<Instant>,
    }

    static DEVICES: Mutex<Option<HashMap<DeviceId, Device>>> = Mutex::new(None);

    /// The step `device` is on (0 = Balanced).
    pub fn level(device: &DeviceId) -> u8 {
        DEVICES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|m| m.get(device))
            .map_or(0, |d| d.level)
    }

    /// What a verdict means for a device on `level`: a new level, or none.
    pub fn next_level(level: u8, verdict: Verdict, easy_for: Duration, since_change: Duration) -> Option<u8> {
        match verdict {
            Verdict::Behind if level < LOWEST => Some(level + 1),
            Verdict::Easy if level > 0 && easy_for >= UP_AFTER && since_change >= UP_AFTER => Some(level - 1),
            _ => None,
        }
    }

    /// Takes a verdict on the phone's screen; restarts it at another step
    /// when the verdict calls for one.
    pub fn report(window: super::Window, verdict: Verdict) {
        if window.session != MIRROR_SCREEN
            || !matches!(crate::settings::mirror_quality(), Quality::Adaptive(_))
            || super::on_relay(&window.device)
        {
            return;
        }
        let now = Instant::now();
        let change = {
            let mut devices = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
            let device = devices.get_or_insert_with(HashMap::new).entry(window.device).or_insert(Device {
                level: 0,
                changed: now,
                easy_since: None,
            });
            device.easy_since = match verdict {
                Verdict::Easy => Some(device.easy_since.unwrap_or(now)),
                _ => None,
            };
            let easy_for = device.easy_since.map_or(Duration::ZERO, |at| now - at);
            let next = next_level(device.level, verdict, easy_for, now - device.changed);
            if let Some(level) = next {
                device.level = level;
                device.changed = now;
                device.easy_since = None;
            }
            next.map(|level| (level, verdict))
        };
        let Some((level, verdict)) = change else { return };
        tracing::info!(level, ?verdict, "mirroring: adaptive quality changes step");
        let text = if verdict == Verdict::Behind {
            tr!("Mirror", "Lowering the picture so this PC keeps up")
        } else {
            tr!("Mirror", "This PC keeps up again: sharper picture")
        };
        super::set_notice(window, text);
        super::restart(window);
    }
}

#[cfg(test)]
mod tests {
    /// The control state of a phone that announces `caps`, as this PC works it out.
    fn control_state(
        caps: &[&str],
        power: nectarlink_core::PowerLevel,
    ) -> Option<nectarlink_core::FeatureState> {
        use nectarlink_core::{
            ConnectionPath, DeviceId, DeviceKind, PowerLevel,
            features::{DeviceFacts, MatrixInputs, compute},
        };
        let phone = DeviceFacts {
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "12".into(),
            caps: caps.iter().map(|c| (*c).to_owned()).collect(),
            power,
        };
        let pc = DeviceFacts {
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "10.0.26200".into(),
            caps: ["mirror.view".to_owned()].into(),
            power: PowerLevel::NotApplicable,
        };
        let toggles = std::collections::HashMap::new();
        compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &pc,
                peer: &phone,
                paths: &[ConnectionPath::Lan],
                toggles: &toggles,
                peer_allows: None,
            },
        )
        .state("mirroring.control")
    }

    #[test]
    fn a_phone_that_cant_run_assist_is_view_only() {
        use super::input_blocked;
        use nectarlink_core::{INPUT_ASSIST_BLOCKED, MIRROR_CAPTURE, MIRROR_INPUT, OS_HARMONY, PowerLevel};
        // HarmonyOS 5 and later: no Notify phone, no wake touch.
        assert!(input_blocked(control_state(
            &[MIRROR_CAPTURE, OS_HARMONY, INPUT_ASSIST_BLOCKED],
            PowerLevel::Basic
        )));
        // HarmonyOS 4, and any other Android phone at Basic: asked as before.
        assert!(!input_blocked(control_state(&[MIRROR_CAPTURE, OS_HARMONY], PowerLevel::Basic)));
        assert!(!input_blocked(control_state(&[MIRROR_CAPTURE], PowerLevel::Basic)));
        // Taps that work anyway (Elevated) win.
        assert!(!input_blocked(control_state(
            &[MIRROR_CAPTURE, OS_HARMONY, INPUT_ASSIST_BLOCKED, MIRROR_INPUT],
            PowerLevel::Elevated
        )));
        // A phone app before 0.1.7 never says so, and a phone not heard from yet has no state.
        assert!(!input_blocked(None));
    }

    #[test]
    fn a_notification_for_an_open_app_window_opens_in_it() {
        use super::{Phase, Shown, Window, open_app_window};
        use nectarlink_core::DeviceId;
        let device = DeviceId([5; 32]);
        let chat = Window { device, session: 4 };
        let mut windows = std::collections::HashMap::from([(
            chat,
            Shown {
                phase: Phase::Asking,
                app: Some("Chat".into()),
                pkg: Some("com.example.chat".into()),
                restarting: false,
                pending_notification: None,
            },
        )]);
        let mut open = |key: &str, notification: Option<&str>| {
            open_app_window(&mut windows, &device, key, notification.map(str::to_owned))
        };
        // Another app, or another phone's: a window of its own.
        assert_eq!(open("com.example.mail", Some("m")), None);
        // From its icon: only the window it has.
        assert_eq!(open("com.example.chat", None), Some((chat, None)));
        // Still starting: kept for when it shows, the newest click winning.
        assert_eq!(open("com.example.chat", Some("a")), Some((chat, None)));
        assert_eq!(open("com.example.chat", Some("b")), Some((chat, None)));
        assert_eq!(windows[&chat].pending_notification.as_deref(), Some("b"));
        // Showing: sent at once.
        windows.get_mut(&chat).unwrap().phase = Phase::Showing;
        let mut open = |key: &str, notification: Option<&str>| {
            open_app_window(&mut windows, &device, key, notification.map(str::to_owned))
        };
        assert_eq!(open("com.example.chat", Some("c")), Some((chat, Some("c".into()))));
        // Ended: it opens again, with the notification in its start.
        windows.get_mut(&chat).unwrap().phase = Phase::Ended(None);
        assert_eq!(open_app_window(&mut windows, &device, "com.example.chat", Some("d".into())), None);
        assert_eq!(open_app_window(&mut windows, &DeviceId([6; 32]), "com.example.chat", None), None);
    }

    #[test]
    fn a_phones_end_reason_shows_as_one_plain_line() {
        use super::{END_REASON_CHARS, end_reason};
        assert_eq!(
            end_reason(
                "Starting: Intent { cmp=a/.B }
Error type 3
	Error: Activity class {a/.B} does not exist."
            ),
            "Starting: Intent { cmp=a/.B } Error type 3 Error: Activity class {a/.B} does not exist."
        );
        assert_eq!(end_reason("<b>bold</b>"), "bbold/b");
        let long = end_reason(&"é".repeat(400));
        assert_eq!(long.chars().count(), END_REASON_CHARS + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn only_controllers_count_as_gamepads() {
        use super::{BTN_GAMEPAD, has_key};
        // An Xbox controller, as a 64-bit kernel lists its keys.
        assert!(has_key("7cdb000000000000 0 0 0 0", BTN_GAMEPAD, 64));
        // The same on a 32-bit kernel.
        assert!(has_key("7cdb0000 0 0 0 0 0 0 0 0 0", BTN_GAMEPAD, 32));
        // A laptop's accelerometer has no keys at all (#332).
        assert!(!has_key("0", BTN_GAMEPAD, 64));
        assert!(!has_key("", BTN_GAMEPAD, 64));
        // A flight stick has BTN_TRIGGER and friends (0x120..), not BTN_SOUTH.
        assert!(!has_key("ffff00000000 0 0 0 0", BTN_GAMEPAD, 64));
        assert!(!has_key("not hex 0 0 0 0", BTN_GAMEPAD, 64));
    }

    #[test]
    fn decoder_resumes_at_a_fresh_keyframe_after_a_gap() {
        let mut gate = super::DecodeGate::new();
        assert_eq!(gate.packet(0, false), (false, false));
        assert_eq!(gate.packet(1, true), (true, false));
        assert_eq!(gate.packet(2, false), (true, false));
        // Packet 3 was dropped while the queue was full. A previously
        // decoded keyframe must not make packet 4 look safe to decode.
        assert_eq!(gate.packet(4, false), (false, true));
        assert_eq!(gate.packet(5, false), (false, false));
        assert_eq!(gate.packet(6, true), (true, false));
        assert_eq!(gate.packet(7, false), (true, false));
    }

    #[test]
    fn decoder_keeps_contiguous_packets_without_converting_every_picture() {
        let mut gate = super::DecodeGate::new();
        let fresh = std::time::Duration::ZERO;
        for (sequence, keyframe) in [(0, true), (1, false), (2, true), (3, false)] {
            assert_eq!(gate.packet(sequence, keyframe), (true, false));
            assert!(!super::should_show_frame(1, fresh));
        }
        // Once caught up, a dependent frame is still usable without a new IDR.
        assert_eq!(gate.packet(4, false), (true, false));
        assert!(super::should_show_frame(0, fresh));
        gate.reset();
        assert_eq!(gate.packet(5, false), (false, false));
        assert_eq!(gate.packet(6, true), (true, false));
    }

    #[test]
    fn frame_presentation_skips_backlog_but_keeps_updating_under_load() {
        use std::time::Duration;
        let fresh = Duration::ZERO;
        // The queue may end with an old frame and then no more updates.
        assert!(super::should_show_frame(0, fresh));
        assert!(!super::should_show_frame(1, fresh));
        assert!(!super::should_show_frame(8, super::SHOW_AT_LEAST_EVERY - Duration::from_nanos(1)));
        assert!(super::should_show_frame(8, super::SHOW_AT_LEAST_EVERY));
    }

    #[test]
    fn decoder_accepts_a_keyframe_at_the_gap_and_wrapping_sequences() {
        let mut gate = super::DecodeGate::new();
        assert_eq!(gate.packet(2, true), (true, false));
        assert_eq!(gate.packet(4, true), (true, true));
        assert_eq!(gate.packet(5, false), (true, false));
        gate.reset();
        assert_eq!(gate.packet(usize::MAX, true), (true, false));
        assert_eq!(gate.packet(0, false), (true, false));
    }

    use super::{
        App, GamepadState, LEFT_THUMB_DEADZONE, RIGHT_THUMB_DEADZONE, TRIGGER_THRESHOLD, apk_paths,
        dropped_paths, listed_apps, merge_recent_apps, normalize_gamepad_state, save_apps, saved_apps,
        saved_apps_path, saved_label, sort_apps,
    };

    #[test]
    fn recent_apps_combines_saved_and_notification_packages_without_duplicates() {
        let saved = vec!["com.android.settings".to_owned(), "org.telegram.messenger".to_owned()];
        let active = vec![
            "org.telegram.messenger".to_owned(),
            "com.google.android.apps.messaging".to_owned(),
            String::new(),
        ];
        let history = vec!["com.google.android.apps.messaging".to_owned(), "com.spotify.music".to_owned()];
        assert_eq!(
            merge_recent_apps(&saved, active, history),
            vec![
                "com.android.settings".to_owned(),
                "org.telegram.messenger".to_owned(),
                "com.google.android.apps.messaging".to_owned(),
                "com.spotify.music".to_owned(),
            ]
        );
    }

    #[test]
    fn gamepad_deadzone_filters_idle_noise_and_converts_to_mirror_input() {
        let idle = normalize_gamepad_state(GamepadState {
            buttons: 0,
            lx: LEFT_THUMB_DEADZONE - 10,
            ly: -LEFT_THUMB_DEADZONE,
            rx: RIGHT_THUMB_DEADZONE,
            ry: -(RIGHT_THUMB_DEADZONE - 1),
            lt: TRIGGER_THRESHOLD,
            rt: 5,
        });
        assert_eq!(idle, GamepadState::default());

        let active = normalize_gamepad_state(GamepadState {
            buttons: 0x1001, // A + DPadUp
            lx: 16_000,
            ly: -24_000,
            rx: -12_000,
            ry: 30_000,
            lt: 128,
            rt: 255,
        });
        assert_eq!(
            active.to_mirror_input(),
            nectarlink_core::MirrorInput::Gamepad {
                buttons: 0x1001,
                lx: 16_000,
                ly: -24_000,
                rx: -12_000,
                ry: 30_000,
                lt: 128,
                rt: 255,
            }
        );
    }

    #[test]
    fn mirror_drop_accepts_multiple_existing_file_urls() {
        use cxx_qt_lib::{QList, QString, QStringList, QUrl};

        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("a file #1.txt");
        let second = dir.path().join("second.txt");
        std::fs::write(&first, b"hello").unwrap();
        std::fs::write(&second, b"world").unwrap();
        let file_url = |path: &std::path::Path| {
            QUrl::from_local_file(&QString::from(path.to_str().unwrap())).to_qstring()
        };
        let mut urls = QList::<QString>::default();
        urls.append(file_url(&first));
        urls.append(QString::from("https://example.com/photo.jpg"));
        urls.append(QString::from(first.to_str().unwrap()));
        urls.append(file_url(&dir.path().join("missing.txt")));
        urls.append(file_url(&second));

        let urls = QStringList::from(&urls);
        assert_eq!(dropped_paths(&urls), [first, second]);
    }

    #[test]
    fn only_apps_go_to_the_phones_installer() {
        use cxx_qt_lib::{QList, QString, QStringList, QUrl};

        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Some App 2.1.apk");
        let shouty = dir.path().join("OTHER.APK");
        let photo = dir.path().join("photo.jpg");
        let folder = dir.path().join("folder.apk");
        std::fs::write(&app, b"PK").unwrap();
        std::fs::write(&shouty, b"PK").unwrap();
        std::fs::write(&photo, b"jpg").unwrap();
        std::fs::create_dir(&folder).unwrap();
        let file_url = |path: &std::path::Path| {
            QUrl::from_local_file(&QString::from(path.to_str().unwrap())).to_qstring()
        };
        let mut urls = QList::<QString>::default();
        for path in [&photo, &app, &folder, &shouty] {
            urls.append(file_url(path));
        }
        urls.append(file_url(&dir.path().join("missing.apk")));
        assert_eq!(apk_paths(&QStringList::from(&urls)), [app, shouty]);

        let mut only_photo = QList::<QString>::default();
        only_photo.append(file_url(&photo));
        assert!(apk_paths(&QStringList::from(&only_photo)).is_empty());
    }

    #[test]
    fn a_phones_apps_sort_by_name_with_chinese_names_by_pinyin() {
        let app = |label: &str, user_id: Option<u32>| App {
            pkg: format!("org.example.{}", label.len()),
            label: label.into(),
            icon: None,
            user_id,
            profile_kind: None,
            off: false,
        };
        // In the phone's code point order.
        let mut apps = vec![
            app("2048", None),
            app("Alipay", None),
            app("Chrome", None),
            app("微信", Some(999)),
            app("微信", None),
            app("抖音", None),
            app("支付宝", None),
            app("百度", None),
        ];
        sort_apps(&mut apps);
        let order: Vec<(&str, Option<u32>)> = apps.iter().map(|a| (a.label.as_str(), a.user_id)).collect();
        assert_eq!(
            order,
            [
                ("2048", None),
                ("Alipay", None),
                ("百度", None),
                ("Chrome", None),
                ("抖音", None),
                ("微信", None),
                ("微信", Some(999)),
                ("支付宝", None),
            ]
        );
    }

    #[test]
    fn a_phones_full_list_keeps_its_marks_and_borrows_the_usual_icons() {
        let dir = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\nicon";
        let icon = crate::icons::save(dir.path(), "org.example.maps", png).unwrap();
        let app = |pkg: &str, label: &str| nectarlink_core::PhoneApp {
            pkg: pkg.into(),
            label: label.into(),
            icon: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: false,
            removed: false,
            no_launcher: false,
        };
        let listed = listed_apps(
            dir.path(),
            vec![
                app("org.example.maps", "Maps"),
                nectarlink_core::PhoneApp {
                    system: true,
                    removed: true,
                    off: true,
                    ..app("org.example.bloat", "Bloat")
                },
                nectarlink_core::PhoneApp {
                    system: true,
                    no_launcher: true,
                    ..app("org.example.carrier", " ")
                },
                // Another profile's, or not a package: not on this list.
                nectarlink_core::PhoneApp { user_id: Some(10), ..app("org.example.mail", "Mail") },
                app("not a package", "Odd"),
            ],
        );
        let seen: Vec<_> = listed
            .iter()
            .map(|a| (a.app.label.as_str(), a.app.off, a.system, a.removed, a.no_launcher))
            .collect();
        assert_eq!(
            seen,
            [
                ("Bloat", false, true, true, false),
                ("Maps", false, false, false, false),
                // No name: its package says which it is.
                ("org.example.carrier", false, true, false, true),
            ]
        );
        assert_eq!(listed[1].app.icon, Some(icon));
        assert!(listed[0].app.icon.is_none());
    }

    #[test]
    fn a_phones_apps_are_kept_for_the_next_run_with_their_icons() {
        let dir = tempfile::tempdir().unwrap();
        let phone = nectarlink_core::DeviceId([0x22; 32]);
        assert!(saved_apps(dir.path(), &phone).is_none(), "nothing saved yet");

        let png = b"\x89PNG\r\n\x1a\nicon";
        let icon = crate::icons::save(dir.path(), "org.example.maps", png).unwrap();
        let clone_png = b"\x89PNG\r\n\x1a\ntwin";
        let clone_icon = crate::icons::save(dir.path(), "org.example.maps.999", clone_png).unwrap();
        let apps = vec![
            App {
                pkg: "org.example.maps".into(),
                label: "Maps".into(),
                icon: Some(icon.clone()),
                user_id: None,
                profile_kind: None,
                off: false,
            },
            App {
                pkg: "org.example.maps".into(),
                label: "Maps".into(),
                icon: Some(clone_icon.clone()),
                user_id: Some(999),
                profile_kind: Some("clone".into()),
                off: false,
            },
            App {
                pkg: "org.example.notes".into(),
                label: "Notes".into(),
                icon: None,
                user_id: None,
                profile_kind: None,
                off: false,
            },
        ];
        // A turned-off app shows while the list is on screen, and is never saved (#762).
        let radio = App {
            pkg: "org.example.radio".into(),
            label: "Radio".into(),
            icon: None,
            user_id: None,
            profile_kind: None,
            off: true,
        };
        save_apps(dir.path(), &phone, &[apps.clone(), vec![radio]].concat());
        assert_eq!(saved_apps(dir.path(), &phone), Some(apps));
        assert_eq!(saved_label(dir.path(), &phone, "org.example.maps.999").as_deref(), Some("Maps"));

        // Another phone has its own list; a damaged file is no list.
        assert!(saved_apps(dir.path(), &nectarlink_core::DeviceId([0x33; 32])).is_none());
        std::fs::write(saved_apps_path(dir.path(), &phone), b"{not json").unwrap();
        assert!(saved_apps(dir.path(), &phone).is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_js_event_updates_buttons_and_axes() {
        use super::{JsEvent, apply_js_event};

        let mut state = GamepadState::default();
        // Press A (0 = 0x1000) and RB (5 = 0x0200), plus init flag (0x80) on Menu (7 = 0x0010).
        apply_js_event(&mut state, JsEvent { time: 1, value: 1, type_: 0x01, number: 0 });
        apply_js_event(&mut state, JsEvent { time: 2, value: 1, type_: 0x01, number: 5 });
        apply_js_event(&mut state, JsEvent { time: 3, value: 1, type_: 0x81, number: 7 });
        assert_eq!(state.buttons, 0x1000 | 0x0200 | 0x0010);

        // Release RB.
        apply_js_event(&mut state, JsEvent { time: 4, value: 0, type_: 0x01, number: 5 });
        assert_eq!(state.buttons, 0x1000 | 0x0010);

        // Move LX (0), LY inverted (1), LT (2), RX (3), RY inverted (4), RT (5), DPad X/Y (6/7).
        apply_js_event(&mut state, JsEvent { time: 5, value: 20_000, type_: 0x02, number: 0 });
        apply_js_event(&mut state, JsEvent { time: 6, value: -18_000, type_: 0x02, number: 1 });
        apply_js_event(&mut state, JsEvent { time: 7, value: 32_767, type_: 0x02, number: 2 });
        apply_js_event(&mut state, JsEvent { time: 8, value: -15_000, type_: 0x02, number: 3 });
        apply_js_event(&mut state, JsEvent { time: 9, value: 22_000, type_: 0x02, number: 4 });
        apply_js_event(&mut state, JsEvent { time: 10, value: 0, type_: 0x02, number: 5 });
        apply_js_event(&mut state, JsEvent { time: 11, value: -32_767, type_: 0x02, number: 6 }); // DPad Left
        apply_js_event(&mut state, JsEvent { time: 12, value: -32_767, type_: 0x02, number: 7 }); // DPad Up

        let normalized = normalize_gamepad_state(state);
        assert_eq!(normalized.buttons, 0x1000 | 0x0010 | 0x0004 | 0x0001);
        assert_eq!(normalized.lx, 20_000);
        assert_eq!(normalized.ly, 18_000);
        assert_eq!(normalized.rx, -15_000);
        assert_eq!(normalized.ry, -22_000);
        assert_eq!(normalized.lt, 255);
        assert_eq!(normalized.rt, 127);
    }

    #[test]
    fn an_idle_decoder_ends_when_the_app_quits() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::sync_channel,
        };
        use std::time::{Duration, Instant};
        let (queue, items) = sync_channel::<super::Item>(4);
        let stopping = Arc::new(AtomicBool::new(false));
        let flag = stopping.clone();
        // Waits for packets that never come, as a phone with a still screen sends none.
        let thread = std::thread::spawn(move || {
            let mut seen = 0;
            while super::next_item(&items, &flag).is_some() {
                seen += 1;
            }
            seen
        });
        queue.send(super::Item::Ended).unwrap();
        std::thread::sleep(Duration::from_millis(250));
        assert!(!thread.is_finished(), "it ended before the app quit");
        stopping.store(true, Ordering::Release);
        let started = Instant::now();
        // It checks every STOP_CHECK (100 ms). The limit is generous so a busy CI
        // runner can't fail it; a decoder that ignores the flag would hang past it.
        while !thread.is_finished() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let took = started.elapsed();
        assert!(thread.is_finished(), "it kept waiting after the app quit");
        assert_eq!(thread.join().unwrap(), 1);
        assert!(took < Duration::from_secs(5), "it took {took:?} to notice the app quit");
        drop(queue);
    }

    #[test]
    fn a_closed_stream_ends_the_decoder_without_quitting() {
        let (queue, items) = std::sync::mpsc::sync_channel::<super::Item>(1);
        drop(queue);
        assert!(super::next_item(&items, &std::sync::atomic::AtomicBool::new(false)).is_none());
    }

    #[test]
    fn quitting_waits_for_finished_decoders_but_not_forever() {
        use std::time::{Duration, Instant};
        let quick = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(50)));
        let (release, stuck_rx) = std::sync::mpsc::channel::<()>();
        let stuck = std::thread::spawn(move || {
            let _ = stuck_rx.recv();
        });
        let started = Instant::now();
        assert_eq!(super::join_by(vec![quick, stuck], Instant::now() + Duration::from_millis(300)), 1);
        assert!(started.elapsed() < Duration::from_secs(2));
        release.send(()).unwrap();
    }

    #[test]
    fn only_the_last_queued_picture_waits_for_the_window() {
        assert_eq!(super::publish_wait_ms(0), 8);
        assert_eq!(super::publish_wait_ms(1), 0);
        assert_eq!(super::publish_wait_ms(5), 0);
    }

    #[test]
    fn a_turn_or_resize_mid_stream_counts_as_a_new_format() {
        use super::{VideoCodec, stream_format_changed};
        let h264 = VideoCodec::H264;
        assert!(!stream_format_changed(None, (1080, 2400), None, h264), "the first config");
        assert!(!stream_format_changed(Some((1080, 2400)), (1080, 2400), Some(h264), h264), "the same again");
        assert!(stream_format_changed(Some((1080, 2400)), (2400, 1080), Some(h264), h264), "turned");
        assert!(stream_format_changed(Some((1080, 2400)), (1080, 2400), Some(h264), VideoCodec::Hevc));
    }

    #[test]
    fn packets_the_decoder_refuses_are_counted_until_the_next_log() {
        // A picture frozen on undecodable packets logged nothing before (#1113).
        let window = super::Window { device: nectarlink_core::DeviceId([4; 32]), session: 3 };
        let mut stats = super::Stats::new();
        stats.failed(window);
        stats.failed(window);
        assert_eq!((stats.failed, stats.shown, stats.skipped), (2, 0, 0));
        // A stretch later, the next one is logged and the count starts over.
        stats.since =
            std::time::Instant::now().checked_sub(super::STATS_EVERY).expect("ten seconds of uptime");
        stats.failed(window);
        assert_eq!(stats.failed, 0);
    }

    #[test]
    fn the_phone_is_asked_at_most_every_30_seconds() {
        use std::time::{Duration, Instant};
        let device = super::DeviceId([7; 32]);
        let other = super::DeviceId([8; 32]);
        let t0 = Instant::now();
        assert!(super::control_ask_due(device, t0));
        assert!(!super::control_ask_due(device, t0 + Duration::from_secs(1)), "a second click asks nothing");
        assert!(super::control_ask_due(other, t0 + Duration::from_secs(1)), "each phone has its own wait");
        assert!(super::control_ask_due(device, t0 + super::CONTROL_ASK_EVERY));
    }

    #[test]
    fn notify_phone_ask_target_is_a_valid_perm_ask() {
        let ask = nectarlink_protocol::messages::PermAsk { what: super::CONTROL_ASK_WHAT.into() };
        assert!(ask.is_valid());
        assert_eq!(super::CONTROL_ASK_WHAT, "power");
    }

    #[test]
    fn app_cache_bumps_version_on_every_state_icon_profile_error_and_remove_transition() {
        let phone = super::DeviceId([9; 32]);
        let other = super::DeviceId([8; 32]);
        let mut cache = super::AppCache::<super::Apps>::default();
        assert_eq!(cache.version(), 0);

        // Loading transition bumps version.
        cache.insert(phone, super::Apps::Loading);
        assert_eq!(cache.version(), 1);

        // Ready list with app bumps version.
        let mut app = super::App {
            pkg: "com.chat".into(),
            label: "Chat".into(),
            icon: None,
            user_id: None,
            profile_kind: None,
            off: false,
        };
        cache.insert(phone, super::Apps::Ready(vec![app.clone()]));
        assert_eq!(cache.version(), 2);

        // Icon or profile transition bumps version.
        app.icon = Some(std::path::PathBuf::from("chat.png"));
        app.user_id = Some(10);
        app.profile_kind = Some("work".into());
        cache.insert(phone, super::Apps::Ready(vec![app]));
        assert_eq!(cache.version(), 3);

        // Error transition bumps version.
        cache.insert(phone, super::Apps::Failed("offline".into()));
        assert_eq!(cache.version(), 4);

        // Removing an absent device leaves version unchanged; removing a present one bumps it.
        cache.remove(&other);
        assert_eq!(cache.version(), 4);
        cache.remove(&phone);
        assert_eq!(cache.version(), 5);
    }
}
