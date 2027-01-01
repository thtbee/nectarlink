// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Mirror`: the phone screens and app windows shown on this PC (each a
//! window, by key), the phone's apps that open in windows, and the input
//! QML sends to them.

#![allow(clippy::too_many_arguments)]

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use nectarlink_core::{
    AppManageError, DeviceId, Error, FeatureState, LinkState, MIRROR_SCREEN, MirrorInput, app_manage,
};

use crate::{
    i18n::tr,
    mirror::{self, AllApps, App, Apps, Phase, Window},
    state::Changes,
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The windows, as JSON: `[{ key, device, session, name, title,
        /// phase ("asking", "showing", "ended"), reason, online, canControl,
        /// keyMapping, mouse (the phone takes this PC's mouse as a mouse,
        /// #1856), inputBlocked (the phone can't take input at all,
        /// #541), hdc (its input goes through HDC instead, #541), sound, app,
        /// pc (null for a phone; for another PC's screen `{ why ("", "refused",
        /// "views_this_pc", "ask_again"), away ("", "locked", "secure"),
        /// sound, screens: [{ id, shown, number, name }], monitor, returning
        /// (a monitor that waits for its lost connection), copyHint (say that
        /// this monitor only copies a screen) }`), monitorScreen (the monitor of this
        /// PC it fills, as `setMonitor` said it) }]`.
        #[qproperty(QString, windows)]
        /// The phones that can be controlled through HDC (#541), as JSON by
        /// device ID: `{ enabled, program, programName, target, targets
        /// (null until listed), busy ("", "listing", "connecting",
        /// "testing"), result (null or { ok, text }) }`.
        #[qproperty(QString, hdc)]
        /// The user turned the phones' sound off on this PC.
        #[qproperty(bool, muted)]
        /// The phones whose screen stays off, as a JSON list of device IDs.
        #[qproperty(QString, keep_screen_off_phones, cxx_name = "keepScreenOffPhones")]
        /// The phone whose apps [`apps`] lists.
        #[qproperty(QString, apps_device, cxx_name = "appsDevice")]
        /// Its apps, as JSON: `[{ key, pkg, userId, profileKind, cloned, named, label,
        /// icon, off }]` (icon: a file URL or ""; off: turned off on the phone,
        /// #762).
        #[qproperty(QString, apps)]
        /// The apps opened from this PC most recently on `appsDevice`, as JSON:
        /// `[{ pkg, label, icon }]` (up to 6).
        #[qproperty(QString, recent_apps, cxx_name = "recentApps")]
        /// "", "loading", "ready" or "failed".
        #[qproperty(QString, apps_state, cxx_name = "appsState")]
        /// Why they couldn't be loaded.
        #[qproperty(QString, apps_error, cxx_name = "appsError")]
        /// `appsDevice`'s kept sharper icons, as JSON:
        /// `{ "<app key>": "<file URL>" }`.
        #[qproperty(QString, app_icons, cxx_name = "appIcons")]
        /// Every app of `appsDevice`'s main user, once System apps loaded
        /// them (#762), as JSON: `[{ key, pkg, label, icon, off, system,
        /// removed, noLauncher }]`.
        #[qproperty(QString, all_apps, cxx_name = "allApps")]
        /// "", "loading", "ready" or "failed", for `allApps`.
        #[qproperty(QString, all_apps_state, cxx_name = "allAppsState")]
        /// Why `allApps` couldn't be loaded.
        #[qproperty(QString, all_apps_error, cxx_name = "allAppsError")]
        /// Device ID currently receiving PC keyboard input without screen mirroring, or "".
        #[qproperty(QString, keyboard_device, cxx_name = "keyboardDevice")]
        type Mirror = super::MirrorRust;
    }

    impl cxx_qt::Threading for Mirror {}
    impl cxx_qt::Initialize for Mirror {}

    unsafe extern "RustQt" {
        /// Enter left the text beside a Send button on the phone in window `key`.
        #[qsignal]
        #[cxx_name = "enterBySend"]
        fn enter_by_send(self: Pin<&mut Mirror>, key: QString);

        /// A notification was clicked for an app whose window (`key`) is
        /// open: bring it to the front (#879).
        #[qsignal]
        #[cxx_name = "focusRequested"]
        fn focus_requested(self: Pin<&mut Mirror>, key: QString);

        /// Asks a phone for its screen (a window opens), or brings the window that shows it to the front.
        #[qinvokable]
        fn start(self: &Mirror, device: &QString);
        /// Shows another screen of the PC in the window `key`, by its ID in `windows`.
        #[qinvokable]
        #[cxx_name = "pickScreen"]
        fn pick_screen(self: &Mirror, key: &QString, id: u32);
        /// Plays the sound of the PC in the window `key` here, or leaves it there.
        #[qinvokable]
        #[cxx_name = "togglePcSound"]
        fn toggle_pc_sound(self: &Mirror, key: &QString);
        /// Uses the PC in the window `key` as a monitor: `screen` is the
        /// monitor of this PC it fills, `width` x `height` pixels. An empty
        /// `screen` makes it a window again.
        #[qinvokable]
        #[cxx_name = "setMonitor"]
        fn set_monitor(self: &Mirror, key: &QString, screen: &QString, width: u32, height: u32);
        /// The hint that a monitor only copies a screen was closed.
        #[qinvokable]
        #[cxx_name = "closeCopyHint"]
        fn close_copy_hint(self: &Mirror, key: &QString);
        /// Keeps this computer's screen on for the window `key`, or not.
        #[qinvokable]
        #[cxx_name = "keepScreenOn"]
        fn keep_screen_on(self: &Mirror, key: &QString, on: bool);
        /// Opens one of a phone's apps in a window of its own.
        #[qinvokable]
        #[cxx_name = "startApp"]
        fn start_app(self: &Mirror, device: &QString, pkg: &QString, label: &QString);
        /// Opens a group of a phone's apps (`Preferences.appGroups`, #1085), each
        /// in a window of its own, or says why it can't.
        #[qinvokable]
        #[cxx_name = "openAppGroup"]
        fn open_app_group(self: &Mirror, id: &QString);
        /// Opens one of a phone's apps in a window of its own from one of its
        /// notifications (`notification_key`), on that notification's screen
        /// where the phone can (#879).
        #[qinvokable]
        #[cxx_name = "startAppFromNotification"]
        fn start_app_from_notification(
            self: &Mirror,
            device: &QString,
            pkg: &QString,
            label: &QString,
            notification_key: &QString,
        );
        /// Puts a shortcut to a phone app on the desktop (Windows) or in the
        /// app menu (Linux), #370. Says how it went. For these three and
        /// `relaunch`, "#screen" as `pkg` is the phone's whole screen (#1829).
        #[qinvokable]
        #[cxx_name = "addAppShortcut"]
        fn add_app_shortcut(self: &Mirror, device: &QString, pkg: &QString, label: &QString) -> bool;
        /// Whether that app has a shortcut NectarLink made, still there.
        #[qinvokable]
        #[cxx_name = "hasAppShortcut"]
        fn has_app_shortcut(self: &Mirror, device: &QString, pkg: &QString) -> bool;
        /// Takes that shortcut away again (#370). Says how it went.
        #[qinvokable]
        #[cxx_name = "removeAppShortcut"]
        fn remove_app_shortcut(self: &Mirror, device: &QString, pkg: &QString, label: &QString) -> bool;
        /// Uninstalls a phone app (D349); the result shows as a message.
        #[qinvokable]
        #[cxx_name = "uninstallApp"]
        fn uninstall_app(self: &Mirror, device: &QString, pkg: &QString, label: &QString);
        /// Does one thing to a phone app (#762): `action` is "info",
        /// "force_stop", "clear_data", "off", "on", "remove",
        /// "remove_keep_data" or "restore". The result shows as a message;
        /// the lists reload after an app is turned off or on, removed or
        /// restored.
        #[qinvokable]
        #[cxx_name = "manageApp"]
        fn manage_app(self: &Mirror, device: &QString, pkg: &QString, label: &QString, action: &QString);
        /// Sends the .apk files among `urls` (from a picker or a drop) to a
        /// phone, which offers to install them, and says to confirm there
        /// (#442, #762). How many it sent; none says why.
        #[qinvokable]
        #[cxx_name = "installApks"]
        fn install_apks(self: &Mirror, device: &QString, urls: &QStringList) -> i32;
        /// Whether this system gets those shortcuts.
        #[qinvokable]
        #[cxx_name = "appShortcutsSupported"]
        fn app_shortcuts_supported(self: &Mirror) -> bool;
        /// How the taskbar starts an app window again once it's pinned, as
        /// JSON (`command`, `icon`, and for the phone's screen its `appId`,
        /// `name` and `picture`), or "" for a window that has none (#465).
        #[qinvokable]
        fn relaunch(self: &Mirror, device: &QString, pkg: &QString) -> QString;
        /// Reopens an ended window (the screen or an app window).
        #[qinvokable]
        fn reopen(self: &Mirror, key: &QString);
        /// Closes a window, ending its mirroring.
        #[qinvokable]
        fn stop(self: &Mirror, key: &QString);
        /// Resizes an app window's display on the phone (`width` and `height`
        /// are logical pixels, `scale` is the window's device pixel ratio).
        #[qinvokable]
        fn resize(self: &Mirror, key: &QString, width: u32, height: u32, scale: f64);
        /// Makes an app window's app draw bigger (`steps` > 0) or smaller;
        /// the next `resize` applies it. False when nothing changed.
        #[qinvokable]
        #[cxx_name = "changeZoom"]
        fn change_zoom(self: &Mirror, key: &QString, steps: i32) -> bool;
        /// Applies the zoom to a window that isn't flexible, whose picture
        /// is `width` x `height` pixels.
        #[qinvokable]
        #[cxx_name = "zoomDisplay"]
        fn zoom_display(self: &Mirror, key: &QString, width: u32, height: u32);
        /// Saves an app window's position and size on this PC.
        #[qinvokable]
        #[cxx_name = "saveGeometry"]
        fn save_geometry(self: &Mirror, key: &QString, x: i32, y: i32, width: u32, height: u32);
        /// Loads a phone's apps (into `apps`).
        #[qinvokable]
        #[cxx_name = "loadApps"]
        fn load_apps(self: Pin<&mut Mirror>, device: &QString);
        /// Loads every app of a phone's main user (into `allApps`), for
        /// System apps (#762).
        #[qinvokable]
        #[cxx_name = "loadAllApps"]
        fn load_all_apps(self: Pin<&mut Mirror>, device: &QString);
        /// An app's icon is on screen: fetches its sharper version into `appIcons`.
        #[qinvokable]
        #[cxx_name = "needAppIcon"]
        fn need_app_icon(self: &Mirror, device: &QString, key: &QString);
        /// A finger on a window's screen: "down", "move" or "up", at a
        /// fraction of its width and height.
        #[qinvokable]
        fn touch(self: &Mirror, key: &QString, action: &QString, x: f64, y: f64);
        /// The mouse as a mouse on a window whose phone takes one (#1856): where
        /// it is, the buttons held (1 left, 2 right, 4 middle), the notches the
        /// wheel turned (positive: right / down), and whether it left the picture.
        #[qinvokable]
        fn mouse(self: &Mirror, key: &QString, x: f64, y: f64, buttons: i32, dx: f64, dy: f64, away: bool);
        /// Whether a phone takes this PC's mouse as a mouse now.
        #[qinvokable]
        #[cxx_name = "takesMouse"]
        fn takes_mouse(self: &Mirror, device: &QString) -> bool;
        /// The mouse wheel, in notches (positive: down / right).
        #[qinvokable]
        fn scroll(self: &Mirror, key: &QString, x: f64, y: f64, dx: f64, dy: f64);
        /// A key without text ("back", "home", "enter"...).
        #[qinvokable]
        fn press(self: &Mirror, key: &QString, name: &QString);
        /// Typed text.
        #[qinvokable]
        fn text(self: &Mirror, key: &QString, text: &QString);
        /// Types the PC's clipboard text on the phone.
        #[qinvokable]
        fn paste(self: &Mirror, key: &QString);
        /// Turns the phones' sound off on this PC, or back on.
        #[qinvokable]
        #[cxx_name = "toggleSound"]
        fn toggle_sound(self: &Mirror);
        /// Copies a screenshot of a mirror window to the PC clipboard.
        #[qinvokable]
        #[cxx_name = "screenshotClipboard"]
        fn screenshot_clipboard(self: &Mirror, key: &QString);
        /// Saves a screenshot of a mirror window to Downloads\Nectarlink.
        #[qinvokable]
        #[cxx_name = "screenshotFile"]
        fn screenshot_file(self: &Mirror, key: &QString);
        /// Whether a phone shows its desktop in a window now.
        #[qinvokable]
        #[cxx_name = "offersDesktop"]
        fn offers_desktop(self: &Mirror, device: &QString) -> bool;
        /// Opens a phone's desktop in a window, or does nothing when it's open.
        #[qinvokable]
        #[cxx_name = "startDesktop"]
        fn start_desktop(self: &Mirror, device: &QString);
        /// Whether the phone's app windows can go on with what an app has open there.
        #[qinvokable]
        #[cxx_name = "canContinueOpen"]
        fn can_continue_open(self: &Mirror, device_id: &QString) -> bool;
        /// Whether windows of an app do that.
        #[qinvokable]
        #[cxx_name = "continuesOpen"]
        fn continues_open(self: &Mirror, device_id: &QString, app_key: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "setContinuesOpen"]
        fn set_continues_open(self: &Mirror, device_id: &QString, app_key: &QString, on: bool);
        /// Turns an app window's flexible display on or off (off restarts
        /// the app at the phone's resolution).
        #[qinvokable]
        #[cxx_name = "setFlexible"]
        fn set_flexible(self: &Mirror, key: &QString, on: bool);
        /// Swaps light and dark in a window's picture, kept for its app.
        #[qinvokable]
        #[cxx_name = "setDark"]
        fn set_dark(self: &Mirror, key: &QString, on: bool);
        /// Starts or stops MP4 video recording for a mirror window.
        #[qinvokable]
        #[cxx_name = "toggleRecording"]
        fn toggle_recording(self: &Mirror, key: &QString);
        /// Keeps the phone awake while mirroring its screen.
        #[qinvokable]
        #[cxx_name = "setStayAwake"]
        fn set_stay_awake(self: &Mirror, key: &QString, on: bool);
        /// Turns the phone's physical screen off while mirroring.
        #[qinvokable]
        #[cxx_name = "setScreenOff"]
        fn set_screen_off(self: &Mirror, key: &QString, on: bool);
        /// Turns the mirrored phone to landscape or back to portrait.
        #[qinvokable]
        fn rotate(self: &Mirror, key: &QString, landscape: bool);
        /// Keeps `device`'s screen off from the start of each mirroring or app window.
        #[qinvokable]
        #[cxx_name = "setKeepScreenOff"]
        fn set_keep_screen_off(self: &Mirror, device: &QString, on: bool);
        /// Starts or stops remote keyboard typing on `device` without screen mirroring.
        #[qinvokable]
        #[cxx_name = "toggleKeyboard"]
        fn toggle_keyboard(self: &Mirror, device: &QString);
        /// Stops remote keyboard typing without screen mirroring.
        #[qinvokable]
        #[cxx_name = "stopKeyboard"]
        fn stop_keyboard(self: &Mirror);
        /// Sends a key name to `device` while remote keyboard typing is active.
        #[qinvokable]
        #[cxx_name = "keyboardPress"]
        fn keyboard_press(self: &Mirror, device: &QString, name: &QString);
        /// Sends typed text to `device` while remote keyboard typing is active.
        #[qinvokable]
        #[cxx_name = "keyboardText"]
        fn keyboard_text(self: &Mirror, device: &QString, text: &QString);
        /// Pastes the PC's clipboard text onto `device` while remote keyboard typing is active.
        #[qinvokable]
        #[cxx_name = "keyboardPaste"]
        fn keyboard_paste(self: &Mirror, device: &QString);
        /// Sends files dropped onto a mirror window to the mirrored phone.
        #[qinvokable]
        #[cxx_name = "dropFiles"]
        fn drop_files(self: &Mirror, key: &QString, urls: &QStringList) -> bool;
        /// Synchronizes the clipboard between PC and phone when a mirror window gains focus.
        #[qinvokable]
        #[cxx_name = "syncClipboardOnFocus"]
        fn sync_clipboard_on_focus(self: &Mirror, key: &QString);
        /// A mirror window came to the front of this PC's windows, or left it:
        /// the PC's controller is for the one in front.
        #[qinvokable]
        #[cxx_name = "setInFront"]
        fn set_in_front(self: &Mirror, key: &QString, in_front: bool);
        /// Requests remote input control from the phone for a mirror window.
        #[qinvokable]
        #[cxx_name = "requestControl"]
        fn request_control(self: &Mirror, key: &QString);
        /// Notifies PC-to-phone cursor/keyboard Flow when the mouse enters a mirror window.
        #[qinvokable]
        #[cxx_name = "enterWindow"]
        fn enter_window(self: &Mirror, key: &QString);
        /// Notifies PC-to-phone cursor/keyboard Flow when the mouse leaves a mirror window.
        #[qinvokable]
        #[cxx_name = "leaveWindow"]
        fn leave_window(self: &Mirror);
        /// Turns HDC control of a HarmonyOS phone on or off (#541).
        #[qinvokable]
        #[cxx_name = "setHdcEnabled"]
        fn set_hdc_enabled(self: &Mirror, device: &QString, on: bool);
        /// Uses the `hdc` program at `url` (a file URL from a picker) for a phone.
        #[qinvokable]
        #[cxx_name = "setHdcProgram"]
        fn set_hdc_program(self: &Mirror, device: &QString, url: &QString);
        /// Sends a phone's input to one of the phones HDC lists.
        #[qinvokable]
        #[cxx_name = "setHdcTarget"]
        fn set_hdc_target(self: &Mirror, device: &QString, target: &QString);
        /// Lists the phones HDC sees, for a phone's setup.
        #[qinvokable]
        #[cxx_name = "refreshHdcTargets"]
        fn refresh_hdc_targets(self: &Mirror, device: &QString);
        /// Connects HDC to a wireless debugging address (`IP:port`) and uses it.
        #[qinvokable]
        #[cxx_name = "addHdcWireless"]
        fn add_hdc_wireless(self: &Mirror, device: &QString, address: &QString);
        /// Presses Home on the phone through HDC; `hdc`'s result says how it went.
        #[qinvokable]
        #[cxx_name = "testHdc"]
        fn test_hdc(self: &Mirror, device: &QString);
    }
}

#[derive(Default)]
pub struct MirrorRust {
    windows: QString,
    hdc: QString,
    keep_screen_off_phones: QString,
    muted: bool,
    apps_device: QString,
    apps: QString,
    recent_apps: QString,
    apps_state: QString,
    apps_error: QString,
    app_icons: QString,
    all_apps: QString,
    all_apps_state: QString,
    all_apps_error: QString,
    keyboard_device: QString,
    /// Cached `(device, mirror::apps_version())` last serialized into `apps`/`apps_*`.
    apps_cache_key: Option<(DeviceId, u64)>,
    /// Cached `(device, mirror::icons_version())` last serialized into `app_icons`.
    icons_cache_key: Option<(DeviceId, u64)>,
    /// Cached `(device, mirror::all_apps_version())` last serialized into `all_apps`/`all_apps_*`.
    all_apps_cache_key: Option<(DeviceId, u64)>,
    /// Cached `(device, mirror::apps_version(), recent_pkgs)` last serialized into `recent_apps`.
    recent_cache_key: Option<(DeviceId, u64, Vec<String>)>,
}

impl cxx_qt::Initialize for qobject::Mirror {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("Mirror");
        super::subscribe(
            self.qt_thread(),
            Changes::MIRROR
                | Changes::CAPABILITIES
                | Changes::DEVICES
                | Changes::NOTIFICATIONS
                | Changes::HISTORY,
            Self::refresh,
        );
    }
}

/// What a shortcut of `pkg` is called: the app's `label`, or for the phone's
/// screen a name with the phone's in it.
fn shortcut_label(device: DeviceId, pkg: &QString, label: &QString) -> String {
    if String::from(pkg) == mirror::SCREEN_GEOMETRY {
        return crate::core_host::host().hub.read(|s| crate::app_shortcuts::screen_name(s, &device));
    }
    String::from(label)
}

fn recent_apps_json(recent_pkgs: &[String], apps: &[App]) -> QString {
    let recent: Vec<serde_json::Value> = recent_pkgs
        .iter()
        .filter_map(|key| apps.iter().find(|a| !a.off && a.key() == *key))
        .take(6)
        .map(|a| {
            serde_json::json!({
                "key": a.key(),
                "pkg": a.pkg,
                "userId": a.user_id.unwrap_or(0),
                "profileKind": a.profile_kind.as_deref().unwrap_or(""),
                "cloned": a.user_id.is_some() && a.profile_kind.as_deref() != Some("work"),
                "named": mirror::told_apart(a, apps),
                "label": a.label,
                "icon": a.icon.as_deref().map(crate::icons::file_url).unwrap_or_default(),
            })
        })
        .collect();
    QString::from(&serde_json::Value::Array(recent).to_string())
}

/// Whether `device` takes this PC's mouse as a mouse now (#1856).
fn takes_mouse(device: DeviceId) -> bool {
    crate::core_host::node().is_some_and(|node| node.peer_offers(device, nectarlink_core::MIRROR_INPUT_MOUSE))
}

impl qobject::Mirror {
    fn refresh(mut self: Pin<&mut Self>) {
        let host = crate::core_host::host();
        let hub = &host.hub;
        let data_dir = &host.data_dir;
        let windows: Vec<serde_json::Value> = mirror::windows()
            .into_iter()
            .map(|(window, shown)| {
                // A HarmonyOS phone's screen controlled through HDC (#541).
                // Read outside the hub: it reads the hub itself.
                let hdc = crate::hdc::controls(&window);
                let mouse = takes_mouse(window.device);
                let (control, input_blocked, can_screen_off, key_mapping, name, online, iphone) = hub.read(|s| {
                    // The screen needs control turned on; app windows are Elevated already.
                    let feature = if window.session == MIRROR_SCREEN {
                        "mirroring.control"
                    } else {
                        "mirroring.app_windows"
                    };
                    let matrix = s.matrices.get(&window.device);
                    let control = matrix.and_then(|m| m.state(feature)) == Some(FeatureState::Available);
                    // The phone can't take input at all (#541): the screen's
                    // banner says so instead of asking the phone for control.
                    let input_blocked = window.session == MIRROR_SCREEN
                        && mirror::input_blocked(matrix.and_then(|m| m.state("mirroring.control")));
                    let can_screen_off = matrix.and_then(|m| m.state("mirroring.app_windows"))
                        == Some(FeatureState::Available);
                    // Several fingers at once, for games (#739).
                    let key_mapping = matrix.and_then(|m| m.state("mirroring.key_mapping"))
                        == Some(FeatureState::Available);
                    let online =
                        s.device(&window.device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
                    (
                        control,
                        input_blocked,
                        can_screen_off,
                        key_mapping,
                        s.name_of(&window.device).unwrap_or_default(),
                        online,
                        s.device(&window.device).is_some_and(|d| d.is_iphone()),
                    )
                });
                let can_stay_awake = mirror::can_stay_awake(&window);
                let (phase, reason) = match shown.phase {
                    Phase::Asking => ("asking", String::new()),
                    Phase::Showing => ("showing", String::new()),
                    Phase::Ended(reason) => ("ended", reason.unwrap_or_default()),
                };
                let app_key = shown.pkg.clone().unwrap_or_default();
                let (pkg, user_id) = nectarlink_core::parse_app_key(&app_key)
                    .map_or_else(|| (app_key.clone(), None), |(p, u)| (p.to_owned(), u));
                let profile_kind = (!app_key.is_empty())
                    .then(|| mirror::app_profile_kind(&window.device, &app_key))
                    .flatten()
                    .or_else(|| user_id.map(|_| "clone".to_owned()));
                let icon = (!app_key.is_empty())
                    .then(|| {
                        mirror::hd_icon(&window.device, &app_key)
                            .or_else(|| crate::icons::existing(data_dir, &app_key))
                    })
                    .flatten()
                    .as_deref()
                    .map(crate::icons::file_url)
                    .unwrap_or_default();
                let geom = if window.session == MIRROR_SCREEN {
                    mirror::geometry(&window.device, mirror::SCREEN_GEOMETRY)
                } else {
                    (!app_key.is_empty()).then(|| mirror::geometry(&window.device, &app_key)).flatten()
                };
                serde_json::json!({
                    "key": window.key(),
                    "device": window.device.to_string(),
                    "session": window.session,
                    "name": name,
                    "title": shown.app.clone().unwrap_or_else(|| name.clone()),
                    "pkg": pkg,
                    "appKey": app_key,
                    "userId": user_id.unwrap_or(0),
                    "profileKind": profile_kind.as_deref().unwrap_or(""),
                    "cloned": user_id.is_some() && profile_kind.as_deref() != Some("work"),
                    "icon": icon,
                    "app": shown.app.is_some(),
                    // The phone's desktop, not one app of it.
                    "desktop": mirror::is_desktop(&window),
                    "phase": phase,
                    "online": online,
                    // It lost its connection, and comes back by itself.
                    "returning": mirror::is_returning(&window),
                    "reason": reason,
                    "canControl": control || hdc,
                    "keyMapping": control && key_mapping,
                    "mouse": control && mouse && !hdc,
                    "inputBlocked": input_blocked && !hdc,
                    // Its screen can only be watched, and its user picks it each time.
                    "iphone": iphone,
                    "hdc": hdc,
                    // An app window has the phone's sound while it plays here (#121).
                    "sound": if window.session == MIRROR_SCREEN {
                        mirror::has_sound(&window.device)
                    } else {
                        crate::phone_sound::playing(&window.device)
                    },
                    "recording": mirror::is_recording(&window),
                    "recordingStartedMs": mirror::recording_started_ms(&window),
                    "stayAwake": can_stay_awake && mirror::stay_awake(&window.device),
                    "screenOff": can_screen_off && mirror::screen_off(&window.device),
                    // Keep phone screen off is on for it in Settings (#1424).
                    "screenOffKept": crate::settings::keep_screen_off_phones().contains(&window.device.to_string()),
                    "canStayAwake": can_stay_awake,
                    "canScreenOff": can_screen_off,
                    "flexible": mirror::flexible(&window),
                    "dark": mirror::dark(&window),
                    "zoom": mirror::zoom(&window),
                    "notice": mirror::last_notice(&window),
                    "pc": mirror::pc_json(&window),
                    "monitorScreen": mirror::monitor_screen(&window),
                    "savedX": geom.map(|g| g.x),
                    "savedY": geom.map(|g| g.y),
                    "savedWidth": geom.map(|g| g.width).unwrap_or(0),
                    "savedHeight": geom.map(|g| g.height).unwrap_or(0),
                })
            })
            .collect();
        let json = serde_json::Value::Array(windows).to_string();
        if self.windows.to_string() != json {
            self.as_mut().set_windows(QString::from(&json));
        }
        let hdc = hdc_json().to_string();
        if self.hdc.to_string() != hdc {
            self.as_mut().set_hdc(QString::from(&hdc));
        }
        if let Some(window) = mirror::take_focus_request() {
            self.as_mut().focus_requested(QString::from(&window.key()));
        }
        if let Some(window) = mirror::take_enter_by_send() {
            self.as_mut().enter_by_send(QString::from(&window.key()));
        }
        self.as_mut().set_muted(mirror::muted());
        let keep = serde_json::Value::from(crate::settings::keep_screen_off_phones()).to_string();
        if self.keep_screen_off_phones.to_string() != keep {
            self.as_mut().set_keep_screen_off_phones(QString::from(&keep));
        }
        let kb = mirror::keyboard_device().map(|d| d.to_string()).unwrap_or_default();
        if self.keyboard_device.to_string() != kb {
            self.as_mut().set_keyboard_device(QString::from(&kb));
        }

        let Some(device) = super::parse_device(&self.apps_device) else { return };
        let apps_ver = mirror::apps_version();
        if self.apps_cache_key != Some((device, apps_ver)) {
            let (apps_ver, apps_opt) = mirror::apps_with_version(&device);
            let (state, apps, error) = match apps_opt {
                None => ("", Vec::new(), String::new()),
                Some(Apps::Loading) => ("loading", Vec::new(), String::new()),
                Some(Apps::Failed(why)) => ("failed", Vec::new(), why),
                Some(Apps::Ready(apps)) => ("ready", apps, String::new()),
            };
            let recent_pkgs = mirror::recent_apps(&device);
            let recent_qstr = recent_apps_json(&recent_pkgs, &apps);
            if *self.recent_apps() != recent_qstr {
                self.as_mut().set_recent_apps(recent_qstr);
            }
            let apps_json: Vec<serde_json::Value> = apps
                .iter()
                .map(|a| {
                    serde_json::json!({
                        "key": a.key(),
                        "pkg": a.pkg,
                        "userId": a.user_id.unwrap_or(0),
                        "profileKind": a.profile_kind.as_deref().unwrap_or(""),
                        "cloned": a.user_id.is_some() && a.profile_kind.as_deref() != Some("work"),
                        "named": mirror::told_apart(a, &apps),
                        "label": a.label,
                        "icon": a.icon.as_deref().map(crate::icons::file_url).unwrap_or_default(),
                        "off": a.off,
                    })
                })
                .collect();
            let apps_qstr = QString::from(&serde_json::Value::Array(apps_json).to_string());
            if *self.apps() != apps_qstr {
                self.as_mut().set_apps(apps_qstr);
            }
            let error_qstr = QString::from(&error);
            if *self.apps_error() != error_qstr {
                self.as_mut().set_apps_error(error_qstr);
            }
            let state_qstr = QString::from(state);
            if *self.apps_state() != state_qstr {
                self.as_mut().set_apps_state(state_qstr);
            }
            let mut rust = self.as_mut().rust_mut();
            rust.apps_cache_key = Some((device, apps_ver));
            rust.recent_cache_key = Some((device, apps_ver, recent_pkgs));
        } else {
            let recent_pkgs = mirror::recent_apps(&device);
            let recent_key = (device, apps_ver, recent_pkgs);
            if self.recent_cache_key.as_ref() != Some(&recent_key) {
                let entries = mirror::recent_app_entries(&device, &recent_key.2);
                let recent_qstr = recent_apps_json(&recent_key.2, &entries);
                if *self.recent_apps() != recent_qstr {
                    self.as_mut().set_recent_apps(recent_qstr);
                }
                self.as_mut().rust_mut().recent_cache_key = Some(recent_key);
            }
        }

        // Apart from `apps`: an icon arriving leaves the lists as they are.
        let icons_ver = mirror::icons_version();
        if self.icons_cache_key != Some((device, icons_ver)) {
            let (icons_ver, have) = mirror::hd_icons_with_version(&device);
            let icons: serde_json::Map<String, serde_json::Value> =
                have.into_iter().map(|(key, path)| (key, crate::icons::file_url(&path).into())).collect();
            let icons_qstr = QString::from(&serde_json::Value::Object(icons).to_string());
            if *self.app_icons() != icons_qstr {
                self.as_mut().set_app_icons(icons_qstr);
            }
            self.as_mut().rust_mut().icons_cache_key = Some((device, icons_ver));
        }

        let all_ver = mirror::all_apps_version();
        if self.all_apps_cache_key != Some((device, all_ver)) {
            let (all_ver, all_opt) = mirror::all_apps_with_version(&device);
            let (all_state, all, all_error) = match all_opt {
                None => ("", Vec::new(), String::new()),
                Some(AllApps::Loading) => ("loading", Vec::new(), String::new()),
                Some(AllApps::Failed(why)) => ("failed", Vec::new(), why),
                Some(AllApps::Ready(apps)) => ("ready", apps, String::new()),
            };
            let all: Vec<serde_json::Value> = all
                .into_iter()
                .map(|a| {
                    serde_json::json!({
                        "key": a.app.key(),
                        "pkg": a.app.pkg,
                        "label": a.app.label,
                        "icon": a.app.icon.as_deref().map(crate::icons::file_url).unwrap_or_default(),
                        "off": a.app.off,
                        "system": a.system,
                        "removed": a.removed,
                        "noLauncher": a.no_launcher,
                    })
                })
                .collect();
            let all_qstr = QString::from(&serde_json::Value::Array(all).to_string());
            if *self.all_apps() != all_qstr {
                self.as_mut().set_all_apps(all_qstr);
            }
            let all_error_qstr = QString::from(&all_error);
            if *self.all_apps_error() != all_error_qstr {
                self.as_mut().set_all_apps_error(all_error_qstr);
            }
            let all_state_qstr = QString::from(all_state);
            if *self.all_apps_state() != all_state_qstr {
                self.as_mut().set_all_apps_state(all_state_qstr);
            }
            self.as_mut().rust_mut().all_apps_cache_key = Some((device, all_ver));
        }
    }

    pub fn start(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror::show(device);
        }
    }

    pub fn add_app_shortcut(&self, device: &QString, pkg: &QString, label: &QString) -> bool {
        let Some(device) = super::parse_device(device) else { return false };
        let data_dir = &crate::core_host::host().data_dir;
        let label = shortcut_label(device, pkg, label);
        let phone = crate::core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
        match crate::app_shortcuts::add(data_dir, device, &phone, &String::from(pkg), &label) {
            Ok(path) => {
                tracing::info!(path = %path.display(), "added a phone app's shortcut");
                crate::bridge::app::show_message(if cfg!(windows) {
                    tr!("Apps", "Added %1 to your desktop.", label)
                } else {
                    tr!("Apps", "Added %1 to your app menu.", label)
                });
                true
            }
            Err(error) => {
                tracing::warn!(%error, "couldn't add a phone app's shortcut");
                crate::bridge::app::show_message(tr!("Apps", "Couldn't add a shortcut for %1.", label));
                false
            }
        }
    }

    pub fn has_app_shortcut(&self, device: &QString, pkg: &QString) -> bool {
        super::parse_device(device)
            .is_some_and(|device| !crate::app_shortcuts::existing(device, &String::from(pkg)).is_empty())
    }

    pub fn remove_app_shortcut(&self, device: &QString, pkg: &QString, label: &QString) -> bool {
        let Some(device) = super::parse_device(device) else { return false };
        let label = shortcut_label(device, pkg, label);
        match crate::app_shortcuts::remove(device, &String::from(pkg)) {
            Ok(_) => {
                crate::bridge::app::show_message(if cfg!(windows) {
                    tr!("Apps", "Removed %1 from your desktop.", label)
                } else {
                    tr!("Apps", "Removed %1 from your app menu.", label)
                });
                true
            }
            Err(error) => {
                tracing::warn!(%error, "couldn't remove a phone app's shortcut");
                crate::bridge::app::show_message(tr!("Apps", "Couldn't remove the shortcut for %1.", label));
                false
            }
        }
    }

    pub fn uninstall_app(&self, device: &QString, pkg: &QString, label: &QString) {
        let (Some(device), Some(node)) = (super::parse_device(device), crate::core_host::node()) else {
            return;
        };
        let (pkg, label) = (String::from(pkg), String::from(label));
        // A phone from Google Play asks first, in Android's own dialog (mirror.apps.uninstall.ask).
        let asks = node.peer_offers(device, nectarlink_protocol::messages::mirror::APP_UNINSTALL_ASKS);
        if asks {
            crate::bridge::app::show_message(tr!("Apps", "Confirm on your phone to uninstall %1.", label));
        }
        crate::core_host::spawn(async move {
            match node.uninstall_phone_app(device, pkg).await {
                Ok(()) => {
                    crate::bridge::app::show_message(tr!("Apps", "Uninstalled %1.", label));
                    mirror::reload_apps_after_change(device);
                }
                Err(error) => {
                    tracing::info!(%error, "a phone app wasn't uninstalled");
                    crate::bridge::app::show_message(if asks {
                        tr!("Apps", "Not uninstalled yet. If you confirm on the phone, %1 goes.", label)
                    } else {
                        tr!("Apps", "Couldn't uninstall %1.", label)
                    });
                }
            }
        });
    }

    pub fn manage_app(&self, device: &QString, pkg: &QString, label: &QString, action: &QString) {
        let (Some(device), Some(node)) = (super::parse_device(device), crate::core_host::node()) else {
            return;
        };
        let action = String::from(action);
        let Some(action) = nectarlink_core::app_manage::ACTIONS.into_iter().find(|a| *a == action) else {
            return;
        };
        let (pkg, label) = (String::from(pkg), String::from(label));
        let phone = crate::core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
        crate::core_host::spawn(async move {
            match node.manage_phone_app(device, pkg, action).await {
                Ok(()) => {
                    crate::bridge::app::show_message(app_done(action, &label, &phone));
                    if matches!(
                        action,
                        app_manage::OFF
                            | app_manage::ON
                            | app_manage::REMOVE
                            | app_manage::REMOVE_KEEP_DATA
                            | app_manage::RESTORE
                    ) {
                        mirror::reload_apps_after_change(device);
                    }
                }
                Err(error) => {
                    // The action and why, never the app: which apps a phone has is its user's business.
                    tracing::info!(action, %error, "a PC's request for a phone app didn't happen");
                    crate::bridge::app::show_message(app_failed(action, &label, &error));
                }
            }
        });
    }

    pub fn install_apks(&self, device: &QString, urls: &QStringList) -> i32 {
        let Some(device) = super::parse_device(device) else { return 0 };
        let apks = mirror::apk_paths(urls);
        if apks.is_empty() {
            crate::bridge::app::show_message(tr!("Apps", "Only .apk files install on a phone."));
            return 0;
        }
        let phone = crate::core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
        let sent = match apks.as_slice() {
            [one] => tr!(
                "Apps",
                "Sent %1 to %2. Confirm the install on the phone.",
                one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                phone
            ),
            many => tr!("Apps", "Sent %1 apps to %2. Confirm each install on the phone.", many.len(), phone),
        };
        let count = i32::try_from(apks.len()).unwrap_or(i32::MAX);
        crate::transfers::send_saying(device, apks, sent);
        count
    }

    pub fn app_shortcuts_supported(&self) -> bool {
        crate::app_shortcuts::supported()
    }

    pub fn relaunch(&self, device: &QString, pkg: &QString) -> QString {
        #[cfg(windows)]
        if let Some(device) = super::parse_device(device)
            && let Some((command, icon)) =
                crate::app_shortcuts::relaunch(&crate::core_host::host().data_dir, device, &String::from(pkg))
        {
            let mut relaunch = serde_json::json!({ "command": command, "icon": icon });
            // The phone's screen brings its own name and picture; an app's
            // window knows the app's.
            if String::from(pkg) == mirror::SCREEN_GEOMETRY {
                let host = crate::core_host::host();
                relaunch["appId"] = crate::app_shortcuts::screen_app_id(&device).into();
                relaunch["name"] = host.hub.read(|s| crate::app_shortcuts::screen_name(s, &device)).into();
                relaunch["picture"] = crate::app_shortcuts::screen_picture(&host.data_dir)
                    .as_deref()
                    .map(crate::icons::file_url)
                    .unwrap_or_default()
                    .into();
            }
            return QString::from(&relaunch.to_string());
        }
        #[cfg(not(windows))]
        let _ = (device, pkg);
        QString::default()
    }

    pub fn start_app(&self, device: &QString, pkg: &QString, label: &QString) {
        let pkg = String::from(pkg);
        if let (Some(device), true) = (super::parse_device(device), nectarlink_core::is_app_key(&pkg)) {
            mirror::start_app(device, pkg, String::from(label));
        }
    }

    pub fn open_app_group(&self, id: &QString) {
        if let Err(why) = mirror::open_group(&String::from(id)) {
            super::app::show_message(why);
        }
    }

    pub fn start_app_from_notification(
        &self,
        device: &QString,
        pkg: &QString,
        label: &QString,
        notification_key: &QString,
    ) {
        let pkg = String::from(pkg);
        if let (Some(device), true) = (super::parse_device(device), nectarlink_core::is_app_key(&pkg)) {
            mirror::start_app_from_notification(
                device,
                pkg,
                String::from(label),
                String::from(notification_key),
            );
        }
    }

    pub fn reopen(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::reopen(window);
        }
    }

    pub fn stop(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::stop(window);
        }
    }

    pub fn resize(&self, key: &QString, width: u32, height: u32, scale: f64) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::resize(window, width, height, scale);
        }
    }

    pub fn change_zoom(&self, key: &QString, steps: i32) -> bool {
        Window::parse(&String::from(key)).is_some_and(|window| mirror::change_zoom(window, steps))
    }

    pub fn zoom_display(&self, key: &QString, width: u32, height: u32) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::zoom_display(window, width, height);
        }
    }

    pub fn save_geometry(&self, key: &QString, x: i32, y: i32, width: u32, height: u32) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::save_geometry(window, x, y, width, height);
        }
    }

    pub fn load_apps(mut self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        self.as_mut().set_apps_device(device.clone());
        mirror::load_apps(id);
        self.refresh();
    }

    pub fn load_all_apps(mut self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        if *self.apps_device() != *device {
            // The full list borrows the usual one's icons: that one first.
            self.as_mut().set_apps_device(device.clone());
            mirror::load_apps(id);
        }
        mirror::load_all_apps(id);
        self.refresh();
    }

    pub fn need_app_icon(&self, device: &QString, key: &QString) {
        let key = String::from(key);
        if let (Some(device), true) = (super::parse_device(device), nectarlink_core::is_app_key(&key)) {
            mirror::need_app_icon(device, key);
        }
    }

    pub fn set_hdc_enabled(&self, device: &QString, on: bool) {
        if let Some(device) = super::parse_device(device) {
            crate::hdc::set_enabled(device, on);
        }
    }

    pub fn set_hdc_program(&self, device: &QString, url: &QString) {
        let Some(device) = super::parse_device(device) else { return };
        let url = cxx_qt_lib::QUrl::from(url);
        if let Some(path) = url.to_local_file() {
            crate::hdc::set_program(device, std::path::Path::new(&String::from(&path)));
        }
    }

    pub fn set_hdc_target(&self, device: &QString, target: &QString) {
        if let Some(device) = super::parse_device(device) {
            crate::hdc::set_target(device, &String::from(target));
        }
    }

    pub fn refresh_hdc_targets(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            crate::hdc::refresh_targets(device);
        }
    }

    pub fn add_hdc_wireless(&self, device: &QString, address: &QString) {
        if let Some(device) = super::parse_device(device) {
            crate::hdc::add_wireless(device, &String::from(address));
        }
    }

    pub fn test_hdc(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            crate::hdc::test(device);
        }
    }

    fn send(&self, key: &QString, input: MirrorInput) {
        let Some(window) = Window::parse(&String::from(key)) else { return };
        if matches!(mirror::phase(&window), Some(Phase::Showing)) {
            mirror::input(window, input);
        }
    }

    pub fn touch(&self, key: &QString, action: &QString, x: f64, y: f64) {
        use nectarlink_core::TouchAction;
        let action = match String::from(action).as_str() {
            "down" => TouchAction::Down,
            "move" => TouchAction::Move,
            "up" => TouchAction::Up,
            _ => return,
        };
        self.send(key, MirrorInput::Touch { action, x: fraction(x), y: fraction(y), pointer: 0 });
    }

    pub fn mouse(&self, key: &QString, x: f64, y: f64, buttons: i32, dx: f64, dy: f64, away: bool) {
        self.send(
            key,
            MirrorInput::Mouse {
                x: fraction(x),
                y: fraction(y),
                buttons: (buttons & 7) as u8,
                dx: dx.clamp(-100.0, 100.0) as f32,
                dy: dy.clamp(-100.0, 100.0) as f32,
                away,
            },
        );
    }

    pub fn takes_mouse(&self, device: &QString) -> bool {
        super::parse_device(device).is_some_and(takes_mouse)
    }

    pub fn scroll(&self, key: &QString, x: f64, y: f64, dx: f64, dy: f64) {
        self.send(
            key,
            MirrorInput::Scroll {
                x: fraction(x),
                y: fraction(y),
                dx: dx.clamp(-100.0, 100.0) as f32,
                dy: dy.clamp(-100.0, 100.0) as f32,
                page: false,
            },
        );
    }

    pub fn press(&self, key: &QString, name: &QString) {
        self.send(key, MirrorInput::Key { key: String::from(name) });
    }

    pub fn text(&self, key: &QString, text: &QString) {
        let text = String::from(text);
        if !text.is_empty() && text.len() <= nectarlink_core::MIRROR_MAX_TEXT_BYTES {
            self.send(key, MirrorInput::Text { text });
        }
    }

    pub fn paste(&self, key: &QString) {
        if let crate::platform::clipboard::Clip::Text { text, .. } =
            crate::platform::clipboard::read_for_paste()
        {
            // Long text goes in pieces, each a whole number of characters.
            let mut piece = String::new();
            for c in text.chars() {
                if piece.len() + c.len_utf8() > nectarlink_core::MIRROR_MAX_TEXT_BYTES {
                    self.send(key, MirrorInput::Text { text: std::mem::take(&mut piece) });
                }
                piece.push(c);
            }
            if !piece.is_empty() {
                self.send(key, MirrorInput::Text { text: piece });
            }
        }
    }

    pub fn pick_screen(&self, key: &QString, id: u32) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::pick_screen(window, id);
        }
    }

    pub fn toggle_pc_sound(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::toggle_pc_sound(window);
        }
    }

    pub fn set_monitor(&self, key: &QString, screen: &QString, width: u32, height: u32) {
        if let Some(window) = Window::parse(&String::from(key)) {
            let screen = String::from(screen);
            let size = nectarlink_core::MirrorMonitor { width, height };
            mirror::set_monitor(window, (!screen.is_empty()).then_some((screen, size)));
        }
    }

    pub fn close_copy_hint(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::close_copy_hint(window);
        }
    }

    pub fn keep_screen_on(&self, key: &QString, on: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            crate::screen_on::hold(window, on);
        }
    }

    pub fn toggle_sound(&self) {
        mirror::set_muted(!mirror::muted());
    }

    pub fn screenshot_clipboard(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::screenshot_clipboard(window);
        }
    }

    pub fn offers_desktop(&self, device: &QString) -> bool {
        super::parse_device(device).is_some_and(mirror::offers_desktop)
    }

    pub fn start_desktop(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror::start_desktop(device);
        }
    }

    pub fn can_continue_open(&self, device_id: &QString) -> bool {
        let (Some(device), Some(node)) = (super::parse_device(device_id), crate::core_host::node()) else {
            return false;
        };
        node.peer_offers(device, nectarlink_core::MIRROR_APP_CONTINUE)
    }

    pub fn continues_open(&self, device_id: &QString, app_key: &QString) -> bool {
        super::parse_device(device_id)
            .is_some_and(|device| mirror::continues_open(&device, &String::from(app_key)))
    }

    pub fn set_continues_open(&self, device_id: &QString, app_key: &QString, on: bool) {
        if let Some(device) = super::parse_device(device_id) {
            mirror::set_continues_open(&device, &String::from(app_key), on);
        }
    }

    pub fn set_flexible(&self, key: &QString, on: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::set_flexible(window, on);
        }
    }

    pub fn set_dark(&self, key: &QString, on: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::set_dark(window, on);
        }
    }

    pub fn screenshot_file(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::screenshot_file(window);
        }
    }

    pub fn toggle_recording(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::toggle_recording(window);
        }
    }

    pub fn set_stay_awake(&self, key: &QString, on: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::set_stay_awake(window, on);
        }
    }

    pub fn set_screen_off(&self, key: &QString, on: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::set_screen_off(window, on);
        }
    }

    pub fn rotate(&self, key: &QString, landscape: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::rotate(window, landscape);
        }
    }

    pub fn set_keep_screen_off(&self, device: &QString, on: bool) {
        if let Some(device) = super::parse_device(device) {
            mirror::remember_screen_off(device, on);
        }
    }

    pub fn toggle_keyboard(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror::toggle_remote_keyboard(device);
        }
    }

    pub fn stop_keyboard(&self) {
        mirror::set_remote_keyboard(None);
    }

    pub fn keyboard_press(&self, device: &QString, name: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror::keyboard_press(device, String::from(name));
        }
    }

    pub fn keyboard_text(&self, device: &QString, text: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror::keyboard_text(device, String::from(text));
        }
    }

    pub fn keyboard_paste(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror::keyboard_paste(device);
        }
    }

    pub fn drop_files(&self, key: &QString, urls: &QStringList) -> bool {
        Window::parse(&String::from(key)).is_some_and(|window| mirror::drop_files(window, urls))
    }

    pub fn sync_clipboard_on_focus(&self, key: &QString) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::sync_clipboard_on_focus(window);
        }
    }

    pub fn set_in_front(&self, key: &QString, in_front: bool) {
        if let Some(window) = Window::parse(&String::from(key)) {
            mirror::set_in_front(window, in_front);
        }
    }

    pub fn request_control(&self, key: &QString) {
        mirror::request_control(&String::from(key));
    }

    pub fn enter_window(&self, key: &QString) {
        mirror::enter_window(&String::from(key));
    }

    pub fn leave_window(&self) {
        mirror::leave_window();
    }
}

/// What the user reads once the phone did `action` to the app `label` (#762).
fn app_done(action: &str, label: &str, phone: &str) -> String {
    match action {
        app_manage::INFO => tr!("Apps", "Opened %1's info on %2.", label, phone),
        app_manage::FORCE_STOP => tr!("Apps", "Stopped %1.", label),
        app_manage::CLEAR_DATA => tr!("Apps", "Cleared %1's storage.", label),
        app_manage::OFF => tr!("Apps", "Turned off %1.", label),
        app_manage::REMOVE => tr!("Apps", "Removed %1 from %2.", label, phone),
        app_manage::REMOVE_KEEP_DATA => tr!("Apps", "Uninstalled %1. Its data stays on %2.", label, phone),
        app_manage::RESTORE => tr!("Apps", "Restored %1.", label),
        _ => tr!("Apps", "Turned on %1.", label),
    }
}

/// What the user reads when the phone didn't do `action` to `label`, with
/// the reason where there's one they can act on.
fn app_failed(action: &str, label: &str, error: &AppManageError) -> String {
    let failed = match action {
        app_manage::INFO => tr!("Apps", "Couldn't open %1's info.", label),
        app_manage::FORCE_STOP => tr!("Apps", "Couldn't stop %1.", label),
        app_manage::CLEAR_DATA => tr!("Apps", "Couldn't clear %1's storage.", label),
        app_manage::OFF => tr!("Apps", "Couldn't turn off %1.", label),
        app_manage::REMOVE => tr!("Apps", "Couldn't remove %1.", label),
        app_manage::REMOVE_KEEP_DATA => tr!("Apps", "Couldn't uninstall %1.", label),
        app_manage::RESTORE => tr!("Apps", "Couldn't restore %1.", label),
        _ => tr!("Apps", "Couldn't turn on %1.", label),
    };
    let why = match error {
        AppManageError::SwitchOff => tr!("Apps", "Turn on Manage apps from this PC on the phone first."),
        AppManageError::Protected => {
            tr!("Apps", "The phone needs %1.", label)
        }
        AppManageError::Other(e @ (Error::Offline | Error::Timeout | Error::PhoneAway)) => {
            crate::bridge::app::describe(e)
        }
        AppManageError::Other(_) => return failed,
    };
    format!("{failed} {why}")
}

/// Every paired phone that can't take input itself (HarmonyOS 5 and later,
/// #541), with its HDC setup, for Settings.
fn hdc_json() -> serde_json::Value {
    let phones: Vec<nectarlink_core::DeviceId> = crate::core_host::host().hub.read(|s| {
        s.matrices
            .iter()
            .filter(|(_, m)| mirror::input_blocked(m.state("mirroring.control")))
            .map(|(device, _)| *device)
            .collect()
    });
    let mut out = serde_json::Map::new();
    for device in phones {
        let binding = crate::hdc::binding(&device);
        let ui = crate::hdc::ui(&device);
        let program = binding.program.as_deref();
        out.insert(
            device.to_string(),
            serde_json::json!({
                "enabled": binding.enabled,
                "program": program.map(|p| p.display().to_string()).unwrap_or_default(),
                "programName": program
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                "target": binding.target.unwrap_or_default(),
                "targets": ui.targets,
                "busy": ui.busy,
                "result": ui.result.map(|(ok, text)| serde_json::json!({ "ok": ok, "text": text })),
            }),
        );
    }
    serde_json::Value::Object(out)
}

fn fraction(v: f64) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) as f32 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_apps_results_say_what_happened_and_what_to_do() {
        assert_eq!(app_done(app_manage::INFO, "Chat", "Pixel 9"), "Opened Chat's info on Pixel 9.");
        assert_eq!(app_done(app_manage::FORCE_STOP, "Chat", "Pixel 9"), "Stopped Chat.");
        assert_eq!(app_done(app_manage::CLEAR_DATA, "Chat", "Pixel 9"), "Cleared Chat's storage.");
        assert_eq!(app_done(app_manage::OFF, "Chat", "Pixel 9"), "Turned off Chat.");
        assert_eq!(app_done(app_manage::ON, "Chat", "Pixel 9"), "Turned on Chat.");
        assert_eq!(app_done(app_manage::REMOVE, "Bloat", "Pixel 9"), "Removed Bloat from Pixel 9.");
        assert_eq!(
            app_done(app_manage::REMOVE_KEEP_DATA, "Chat", "Pixel 9"),
            "Uninstalled Chat. Its data stays on Pixel 9."
        );
        assert_eq!(app_done(app_manage::RESTORE, "Bloat", "Pixel 9"), "Restored Bloat.");
        assert_eq!(
            app_failed(app_manage::RESTORE, "Bloat", &AppManageError::SwitchOff),
            "Couldn't restore Bloat. Turn on Manage apps from this PC on the phone first."
        );
        assert_eq!(
            app_failed(app_manage::REMOVE_KEEP_DATA, "Chat", &AppManageError::Other(Error::Unsupported)),
            "Couldn't uninstall Chat."
        );

        assert_eq!(
            app_failed(app_manage::OFF, "Chat", &AppManageError::SwitchOff),
            "Couldn't turn off Chat. Turn on Manage apps from this PC on the phone first."
        );
        assert_eq!(
            app_failed(app_manage::CLEAR_DATA, "Launcher", &AppManageError::Protected),
            "Couldn't clear Launcher's storage. The phone needs Launcher."
        );
        assert_eq!(
            app_failed(app_manage::FORCE_STOP, "Chat", &AppManageError::Other(Error::Offline)),
            "Couldn't stop Chat. The device isn't connected right now."
        );
        // Nothing the user can do about it: just what didn't happen.
        assert_eq!(
            app_failed(app_manage::ON, "Chat", &AppManageError::Other(Error::Protocol("INTERNAL".into()))),
            "Couldn't turn on Chat."
        );
    }
}
