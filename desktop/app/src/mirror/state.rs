// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::app_icons::HdIconsState;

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
    pub(super) pending_notification: Option<String>,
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
    /// The revision of the icon's sharper version, from a phone that sends
    /// one (`mirror.apps.icons`).
    pub icon_rev: Option<String>,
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

/// Another PC's screen used as a monitor here: on which monitor, and which of
/// its screens it was.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedMonitor {
    /// The monitor of this PC it fills, as the window names it.
    pub screen: String,
    /// That monitor's size, in its own pixels.
    pub width: u32,
    pub height: u32,
    /// The other PC's screen; `None` until its list was here once.
    #[serde(default, rename = "their_screen")]
    pub theirs: Option<TheirScreen>,
}

/// One of another PC's screens, to know it by next time: its ID there is only
/// good until it's unplugged or the PC restarts.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TheirScreen {
    pub width: u32,
    pub height: u32,
    pub primary: bool,
    /// The monitor's name, by which it's known at another resolution too.
    pub name: Option<String>,
    /// Whether only a driver made it: a real one never stands in for that.
    pub is_virtual: Option<bool>,
    /// How many screens were the same in all of this, and its place among them.
    pub alike: usize,
    pub place: usize,
    /// How many had its name, at any size.
    pub namesakes: usize,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct SavedWindows {
    /// Keyed by `<device>/<pkg>`.
    #[serde(default)]
    pub(super) geometry: HashMap<String, WindowGeometry>,
    /// Keyed by `<device>`, most recently opened `pkg` first.
    #[serde(default)]
    pub(super) recent: HashMap<String, Vec<String>>,
    /// `<device>/<pkg>` of app windows kept at the phone's resolution (flexible
    /// display off): their display doesn't follow the window's size.
    #[serde(default)]
    pub(super) fixed: HashSet<String>,
    /// `<device>/<pkg>` to how big the app draws in its window, in percent
    /// (Ctrl + mouse wheel); missing is 100.
    #[serde(default)]
    pub(super) zoom: HashMap<String, u32>,
    /// The same for an app in `fixed`: there a zoom moves the display's density
    /// away from the phone's own, which is what that mode is for, so one chosen
    /// for the flexible display isn't carried over (#1535).
    #[serde(default)]
    pub(super) fixed_zoom: HashMap<String, u32>,
    /// `<device>/<pkg>` (or `<device>/#screen`) shown with light and dark
    /// swapped, for apps with no dark mode of their own.
    #[serde(default)]
    pub(super) dark: HashSet<String>,
    /// `<device>/<pkg>` of apps whose windows go on with what's open on the
    /// phone, instead of starting the app anew.
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    pub(super) continues: HashSet<String>,
    /// Keyed by `<device>`: the PCs whose screen is a monitor of this one's.
    #[serde(default)]
    pub(super) monitors: HashMap<String, SavedMonitor>,
    /// `<device>` of the PCs without a virtual monitor of which that was said.
    #[serde(default)]
    pub(super) copy_hints: HashSet<String>,
    /// The phone whose screen was shown last, for the taskbar icon's menu (#1829).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_screen: Option<String>,
}

impl SavedWindows {
    pub(super) fn path() -> PathBuf {
        core_host::host().data_dir.join("app-windows.json")
    }

    pub(super) fn load() -> Self {
        // Unit tests run without a host, and so without the file.
        core_host::try_data_dir()
            .and_then(|_| std::fs::read_to_string(Self::path()).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// How big the app of `key` draws in its window as it's shown now, in percent.
    pub(super) fn zoom_of(&self, key: &str) -> u32 {
        let zooms = if self.fixed.contains(key) { &self.fixed_zoom } else { &self.zoom };
        zooms.get(key).copied().unwrap_or(100)
    }

    pub(super) fn set_zoom(&mut self, key: String, zoom: u32) {
        let zooms = if self.fixed.contains(&key) { &mut self.fixed_zoom } else { &mut self.zoom };
        if zoom == 100 {
            zooms.remove(&key);
        } else {
            zooms.insert(key, zoom);
        }
    }

    /// Moves everything of the phone or PC `old` to `new`, the same one paired again. What was
    /// already chosen for `new` stays. Whether anything moved. Each field is named here, so one
    /// that's added has to be moved too.
    pub(super) fn move_device(&mut self, old: &DeviceId, new: &DeviceId) -> bool {
        fn map<T>(map: &mut HashMap<String, T>, moved: impl Fn(&str) -> Option<String>) -> bool {
            let keys: Vec<(String, String)> =
                map.keys().filter_map(|key| Some((key.clone(), moved(key)?))).collect();
            for (from, to) in &keys {
                if let Some(value) = map.remove(from) {
                    map.entry(to.clone()).or_insert(value);
                }
            }
            !keys.is_empty()
        }
        fn set(set: &mut HashSet<String>, moved: impl Fn(&str) -> Option<String>) -> bool {
            let keys: Vec<(String, String)> =
                set.iter().filter_map(|key| Some((key.clone(), moved(key)?))).collect();
            for (from, to) in &keys {
                set.remove(from);
                set.insert(to.clone());
            }
            !keys.is_empty()
        }
        let Self {
            geometry,
            recent,
            fixed,
            zoom,
            fixed_zoom,
            dark,
            continues,
            monitors,
            copy_hints,
            last_screen,
        } = self;
        let (id, theirs, now) = (old.to_string(), format!("{old}/"), new.to_string());
        let app = |key: &str| key.strip_prefix(theirs.as_str()).map(|pkg| format!("{now}/{pkg}"));
        let device = |key: &str| (key == id).then(|| now.clone());
        let mut moved = map(geometry, app);
        moved |= map(zoom, app);
        moved |= map(fixed_zoom, app);
        moved |= set(fixed, app);
        moved |= set(dark, app);
        moved |= set(continues, app);
        moved |= map(recent, device);
        moved |= map(monitors, device);
        moved |= set(copy_hints, device);
        if last_screen.as_deref() == Some(id.as_str()) {
            *last_screen = Some(now.clone());
            moved = true;
        }
        moved
    }

    /// Drops everything of `device`; whether there was anything.
    pub(super) fn forget(&mut self, device: &DeviceId) -> bool {
        let before = self.len();
        let (id, theirs) = (device.to_string(), format!("{device}/"));
        self.recent.remove(&id);
        self.monitors.remove(&id);
        self.copy_hints.remove(&id);
        self.geometry.retain(|key, _| !key.starts_with(&theirs));
        self.zoom.retain(|key, _| !key.starts_with(&theirs));
        self.fixed_zoom.retain(|key, _| !key.starts_with(&theirs));
        self.fixed.retain(|key| !key.starts_with(&theirs));
        self.dark.retain(|key| !key.starts_with(&theirs));
        self.continues.retain(|key| !key.starts_with(&theirs));
        self.last_screen.take_if(|last| *last == id);
        self.len() != before
    }

    fn len(&self) -> usize {
        self.recent.len()
            + self.geometry.len()
            + self.zoom.len()
            + self.fixed_zoom.len()
            + self.fixed.len()
            + self.dark.len()
            + self.continues.len()
            + self.monitors.len()
            + self.copy_hints.len()
            + usize::from(self.last_screen.is_some())
    }

    pub(super) fn save(&self) {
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
pub(super) struct AppCache<T> {
    by_device: HashMap<DeviceId, T>,
    pub(super) version: u64,
}

impl<T> Default for AppCache<T> {
    fn default() -> Self {
        Self { by_device: HashMap::new(), version: 0 }
    }
}

impl<T> AppCache<T> {
    pub(super) fn get(&self, device: &DeviceId) -> Option<&T> {
        self.by_device.get(device)
    }

    pub(super) fn contains_key(&self, device: &DeviceId) -> bool {
        self.by_device.contains_key(device)
    }

    pub(super) fn insert(&mut self, device: DeviceId, value: T) {
        self.by_device.insert(device, value);
        self.version = self.version.wrapping_add(1);
    }

    pub(super) fn remove(&mut self, device: &DeviceId) {
        if self.by_device.remove(device).is_some() {
            self.version = self.version.wrapping_add(1);
        }
    }

    pub(super) fn version(&self) -> u64 {
        self.version
    }
}

#[derive(Debug)]
pub(super) struct State {
    pub(super) windows: HashMap<Window, Shown>,
    /// See [`take_focus_request`].
    pub(super) focus_requested: Option<Window>,
    /// See [`take_enter_by_send`].
    pub(super) enter_by_send: Option<Window>,
    /// Last clipboard text synced on window focus so unchanged text isn't resent.
    pub(super) last_focus_clip: Option<String>,
    /// Phones whose sound is coming in.
    pub(super) sound: HashSet<DeviceId>,
    /// Phones kept awake while mirroring (their screen or app windows).
    pub(super) stay_awake: HashSet<DeviceId>,
    /// Phones whose physical screen is turned off while mirroring (their
    /// screen or app windows); cleared when the last window closes.
    pub(super) screen_off: HashSet<DeviceId>,
    /// Phones whose screen started off this mirroring because Keep phone
    /// screen off is on for them, not yet told in a window (#1424): the first
    /// window that shows says so, once.
    pub(super) kept_off_unsaid: HashSet<DeviceId>,
    /// Phone currently receiving PC keyboard input without screen mirroring.
    pub(super) keyboard_device: Option<DeviceId>,
    /// Short transient feedback notices per mirror window: `(text, shown_until, token)`.
    pub(super) notices: HashMap<Window, (String, Instant, u64)>,
    /// Why the phone ended a window (`NodeEvent::MirrorEnded`), shown once it ends.
    pub(super) end_reasons: HashMap<Window, String>,
    /// Windows whose connection was lost, until their end is here: nobody ended them.
    pub(super) lost: HashSet<Window>,
    /// Windows that come back by themselves, and since when they wait ([`back`]).
    pub(super) returning: HashMap<Window, back::Lost>,
    pub(super) apps: AppCache<Apps>,
    /// Every app of a phone, once System apps was turned on for it (#762).
    pub(super) all_apps: AppCache<AllApps>,
    pub(super) app_icons: HashMap<DeviceId, HdIconsState>,
    pub(super) icons_version: u64,
    pub(super) saved: SavedWindows,
}

impl State {
    pub(super) fn hd_icon(&self, device: &DeviceId, key: &str) -> Option<&PathBuf> {
        self.app_icons.get(device)?.icon_path(key)
    }

    pub(super) fn icons_changed(&mut self) {
        self.icons_version = self.icons_version.wrapping_add(1);
    }

    /// Drops what's in memory of a phone's sharper icons; a fetch for it ends.
    pub(super) fn forget_hd_icons(&mut self, device: &DeviceId) {
        if self.app_icons.remove(device).is_some_and(|icons| !icons.have().is_empty()) {
            self.icons_changed();
        }
    }

    /// Sets what `device`'s screen starts as, unless a window is already open.
    pub(super) fn reset_screen_off(&mut self, device: &DeviceId) {
        let kept = crate::settings::keep_screen_off_phones().contains(&device.to_string());
        self.start_screen_off(device, kept);
    }

    /// [`reset_screen_off`](Self::reset_screen_off) for a phone whose screen
    /// is `kept` off in Settings or not. Only a new mirroring starts from the
    /// setting: one already going keeps what it has, so a screen lit on the
    /// phone stays lit when another window of that phone opens (#1424).
    pub(super) fn start_screen_off(&mut self, device: &DeviceId, kept: bool) {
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
    pub(super) fn end_screen_off(&mut self, device: &DeviceId) {
        self.screen_off.remove(device);
        self.kept_off_unsaid.remove(device);
    }

    /// A window of `device` ended: its mirroring's screen setting goes once
    /// none is left open or opening.
    pub(super) fn window_ended(&mut self, device: &DeviceId) {
        if !self.mirroring(device) {
            self.end_screen_off(device);
        }
    }

    /// Whether a window of `device` that just showed says its screen is off
    /// because Settings keeps it off: the first one of this mirroring only,
    /// and only while it still is.
    pub(super) fn take_kept_off_notice(&mut self, device: &DeviceId) -> bool {
        self.kept_off_unsaid.remove(device) && self.screen_off.contains(device)
    }

    /// The phone lit its own screen (#1424): it stays on for the rest of this
    /// mirroring, whatever Settings keeps. True when it was off here.
    pub(super) fn lit_on_phone(&mut self, device: &DeviceId) -> bool {
        self.kept_off_unsaid.remove(device);
        self.screen_off.remove(device)
    }

    /// The app `key` of `device` was clicked: a window of it that waits to come back by
    /// itself waits no longer, and is asked for as any other that ended.
    pub(super) fn asked_by_hand(&mut self, device: &DeviceId, key: &str) {
        for (window, shown) in &mut self.windows {
            if window.device == *device
                && shown.pkg.as_deref() == Some(key)
                && self.returning.remove(window).is_some()
            {
                shown.phase = Phase::Ended(None);
            }
        }
    }

    /// `window` comes to the front if it shows a picture; false if it doesn't.
    pub(super) fn bring_to_front(&mut self, window: Window) -> bool {
        let shows = self.windows.get(&window).is_some_and(|shown| shown.phase == Phase::Showing);
        if shows {
            self.focus_requested = Some(window);
        }
        shows
    }

    /// Whether `window` ends now, with a `reason` or without. The core tells of an end twice,
    /// for the phone's stop and for its stream: only the first has the reason, which stays.
    pub(super) fn ends(&self, window: &Window, reason: bool) -> bool {
        self.windows.get(window).is_some_and(|shown| reason || !matches!(shown.phase, Phase::Ended(_)))
    }

    /// Whether `device` has a window open or opening (the screen or an app).
    pub(super) fn mirroring(&self, device: &DeviceId) -> bool {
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
pub(super) fn follow_app_windows(device: DeviceId) {
    let (apps, screen) = state(|s| (s.has_window(&device, false), s.has_window(&device, true)));
    crate::phone_sound::for_app_windows(device, apps && !screen);
}

impl Default for State {
    fn default() -> Self {
        Self {
            windows: HashMap::new(),
            focus_requested: None,
            enter_by_send: None,
            last_focus_clip: None,
            sound: HashSet::new(),
            stay_awake: HashSet::new(),
            screen_off: HashSet::new(),
            kept_off_unsaid: HashSet::new(),
            keyboard_device: None,
            notices: HashMap::new(),
            end_reasons: HashMap::new(),
            lost: HashSet::new(),
            returning: HashMap::new(),
            apps: AppCache::default(),
            all_apps: AppCache::default(),
            app_icons: HashMap::new(),
            icons_version: 0,
            saved: SavedWindows::load(),
        }
    }
}

/// The next app window's session.
pub(super) static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub(super) fn set_phase(window: Window, phase: Phase) {
    let showing = matches!(phase, Phase::Showing);
    // Also when the stream was to start over, and didn't.
    if matches!(phase, Phase::Ended(_)) {
        stop_recording(window);
    }
    let (showing, pending_notification) = state(|s| {
        // Not a share with no window here (the phone's sound on its own, or
        // the webcam's).
        let showing = showing && s.windows.contains_key(&window);
        if !matches!(phase, Phase::Asking) {
            s.returning.remove(&window);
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

/// The window whose phone just said that Enter left the text beside a Send
/// button, once: it may ask whether Enter should send.
pub fn take_enter_by_send() -> Option<Window> {
    state(|s| s.enter_by_send.take())
}

/// Every mirroring the PC asked for, by phone and then oldest first.
pub fn windows() -> Vec<(Window, Shown)> {
    let mut all: Vec<_> = state(|s| s.windows.iter().map(|(w, s)| (*w, s.clone())).collect());
    all.sort_by_key(|(w, _)| (w.device.to_string(), w.session));
    all
}
