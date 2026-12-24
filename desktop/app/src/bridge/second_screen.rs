// SPDX-License-Identifier: GPL-3.0-or-later
//! `SecondScreen`: settings and control for showing this PC's screen on a phone
//! as an extended virtual monitor. QML talks to this singleton; state lives
//! in desktop settings and the PC-mirror runtime.

use std::{
    path::PathBuf,
    pin::Pin,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QUrl};
use nectarlink_core::{DeviceId, DeviceKind};

use crate::{core_host, settings, state::Changes};

#[derive(Clone)]
struct PendingStart {
    device: DeviceId,
    since: Instant,
}

static PENDING_START: OnceLock<Mutex<Option<PendingStart>>> = OnceLock::new();
fn pending_start() -> &'static Mutex<Option<PendingStart>> {
    PENDING_START.get_or_init(|| Mutex::new(None))
}
static LAST_STATUS: OnceLock<Mutex<String>> = OnceLock::new();
fn last_status() -> &'static Mutex<String> {
    LAST_STATUS.get_or_init(|| Mutex::new(String::new()))
}
const START_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn remote_input_enabled(pref: bool, toggle_on: bool, capability: bool) -> bool {
    pref && toggle_on && capability
}

fn default_bitrate(quality: &str) -> u32 {
    match quality {
        "sharper" => 12_000_000,
        "smoother" => 4_000_000,
        _ => 8_000_000,
    }
}

fn start_busy(active_peer: Option<DeviceId>) -> bool {
    active_peer.is_some()
}

/// The phone may send input only with the per-device toggle on and the
/// `remote_input` capability advertised.
fn input_allowed(id: &str) -> bool {
    let Some(dev) = super::parse_device(&QString::from(id)) else {
        return false;
    };
    let Some(node) = core_host::node() else {
        return false;
    };
    let toggle_on = node
        .device_toggles(dev)
        .ok()
        .and_then(|t| t.into_iter().find(|(k, _)| *k == "remote_input").map(|(_, v)| v))
        .unwrap_or(false);
    toggle_on && input_inject_available()
}

/// Whether this PC advertises that it can inject input into itself (`input.inject`):
/// the capability the phone needs to drive this PC over Second screen.
fn input_inject_available() -> bool {
    let node = core_host::node();
    core_host::compute_capabilities(node.as_ref()).iter().any(|c| c == nectarlink_core::INPUT_INJECT)
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Selected phone device ID.
        #[qproperty(QString, device_id, cxx_name = "deviceId")]
        /// Paired phones as JSON [{id,name,online,pcMirrorEnabled}].
        #[qproperty(QString, phones_json, cxx_name = "phonesJson")]
        /// Active PC-mirror peer name, or empty.
        #[qproperty(QString, active_name, cxx_name = "activeName")]
        #[qproperty(bool, active)]
        /// "pc", "phone", or "".
        #[qproperty(QString, origin)]
        /// "" when start is possible, otherwise a reason code QML translates.
        #[qproperty(QString, blocker)]
        /// True when no blocker prevents starting.
        #[qproperty(bool, available)]
        /// Reason/status code for the last action (no UI text).
        #[qproperty(QString, status_code, cxx_name = "statusCode")]
        /// True while a PC-initiated open is waiting for the phone/view.
        #[qproperty(bool, starting)]
        /// Selected device settings as JSON.
        #[qproperty(QString, device_settings_json, cxx_name = "deviceSettingsJson")]
        /// True when the phone may send input (device toggle on and supported).
        #[qproperty(bool, input_allowed, cxx_name = "inputAllowed")]
        /// "available", "driver_missing" or "unsupported" for Extend mode.
        #[qproperty(QString, virtual_display_status, cxx_name = "virtualDisplayStatus")]
        /// True while a virtual monitor created by this app is present.
        #[qproperty(bool, virtual_display_active, cxx_name = "virtualDisplayActive")]
        type SecondScreen = super::SecondScreenRust;
    }

    impl cxx_qt::Threading for SecondScreen {}
    impl cxx_qt::Initialize for SecondScreen {}

    unsafe extern "RustQt" {
        #[qinvokable]
        fn refresh(self: Pin<&mut SecondScreen>);

        #[qinvokable]
        #[cxx_name = "setSelectedDevice"]
        fn set_selected_device(self: Pin<&mut SecondScreen>, device: &QString);

        /// Start sharing this PC screen to the selected device.
        /// Returns "" on success path or a reason code (e.g. "not_implemented").
        #[qinvokable]
        fn start(self: Pin<&mut SecondScreen>, device: &QString) -> QString;

        /// Stop the active PC screen sharing session for `device`.
        #[qinvokable]
        fn stop(self: Pin<&mut SecondScreen>, device: &QString);

        #[qinvokable]
        fn rotate(self: Pin<&mut SecondScreen>);

        #[qinvokable]
        #[cxx_name = "setResolution"]
        fn set_resolution(self: Pin<&mut SecondScreen>, mode: &QString);
        #[qinvokable]
        #[cxx_name = "setScalePct"]
        fn set_scale_pct(self: Pin<&mut SecondScreen>, value: i32);
        #[qinvokable]
        #[cxx_name = "setOrientation"]
        fn set_orientation(self: Pin<&mut SecondScreen>, value: &QString);
        #[qinvokable]
        #[cxx_name = "setFps"]
        fn set_fps(self: Pin<&mut SecondScreen>, value: i32);
        #[qinvokable]
        #[cxx_name = "setQuality"]
        fn set_quality(self: Pin<&mut SecondScreen>, value: &QString);
        #[qinvokable]
        #[cxx_name = "setTouch"]
        fn set_touch(self: Pin<&mut SecondScreen>, on: bool);
        #[qinvokable]
        #[cxx_name = "setPen"]
        fn set_pen(self: Pin<&mut SecondScreen>, on: bool);
        #[qinvokable]
        #[cxx_name = "setCursor"]
        fn set_cursor(self: Pin<&mut SecondScreen>, on: bool);
        #[qinvokable]
        #[cxx_name = "setStayAwake"]
        fn set_stay_awake(self: Pin<&mut SecondScreen>, on: bool);
        #[qinvokable]
        #[cxx_name = "setRemoveVirtualDisplay"]
        fn set_remove_virtual_display(self: Pin<&mut SecondScreen>, on: bool);

        /// Export selected device options to a local file path/URL. Returns "" or error code.
        #[qinvokable]
        #[cxx_name = "exportTo"]
        fn export_to(self: &SecondScreen, url: &QString) -> QString;

        /// Import options from a local file path/URL into the selected device. Returns "" or error code.
        #[qinvokable]
        #[cxx_name = "importFrom"]
        fn import_from(self: Pin<&mut SecondScreen>, url: &QString) -> QString;

        /// Removes the virtual monitor, even when it wasn't started by this
        /// app. Returns "" or an error code.
        #[qinvokable]
        #[cxx_name = "removeVirtualDisplay"]
        fn remove_virtual_display(self: Pin<&mut SecondScreen>) -> QString;

        /// Opens the driver's signed release page. Returns "" or an error code.
        #[qinvokable]
        #[cxx_name = "openVddDownload"]
        fn open_vdd_download(self: &SecondScreen) -> QString;
    }
}

pub struct SecondScreenRust {
    device_id: QString,
    phones_json: QString,
    active_name: QString,
    active: bool,
    origin: QString,
    blocker: QString,
    available: bool,
    status_code: QString,
    starting: bool,
    device_settings_json: QString,
    input_allowed: bool,
    virtual_display_status: QString,
    virtual_display_active: bool,
}

impl Default for SecondScreenRust {
    fn default() -> Self {
        Self {
            device_id: QString::default(),
            phones_json: QString::from("[]"),
            active_name: QString::default(),
            active: false,
            origin: QString::default(),
            blocker: QString::from("no_device"),
            available: false,
            status_code: QString::default(),
            starting: false,
            device_settings_json: QString::from("{}"),
            input_allowed: false,
            virtual_display_status: QString::from("unsupported"),
            virtual_display_active: false,
        }
    }
}

impl cxx_qt::Initialize for qobject::SecondScreen {
    fn initialize(mut self: Pin<&mut Self>) {
        super::subscribe(
            self.qt_thread(),
            Changes::DEVICES | Changes::STATUS | Changes::REMOTE | Changes::MIRROR | Changes::CAPABILITIES,
            Self::refresh,
        );
        self.as_mut().refresh();
    }
}

fn selected_device_id(this: &qobject::SecondScreen) -> String {
    String::from(this.device_id())
}

fn save_settings_file(update: impl FnOnce(&mut settings::Settings)) -> Result<(), String> {
    let Some(dir) = core_host::try_data_dir() else {
        // Keep in-memory globals updated by caller.
        return Ok(());
    };
    let mut current = settings::Settings::load(dir);
    update(&mut current);
    current.apply_runtime();
    current.save(dir).map_err(|e| e.to_string())
}

fn device_settings_json_for(id: &str) -> String {
    if id.is_empty() {
        return "{}".to_owned();
    }
    let cfg = settings::second_screen_settings().for_device(id);
    serde_json::json!({
        "fps": cfg.fps,
        "quality": cfg.quality,
        "resolution": cfg.resolution,
        "scalePct": cfg.scale_pct,
        "orientation": cfg.orientation,
        "touch": cfg.touch,
        "pen": cfg.pen,
        "cursor": cfg.cursor,
        "stayAwake": cfg.stay_awake,
        "removeVirtualDisplay": cfg.remove_virtual_display,
    })
    .to_string()
}

fn update_selected_device_setting(
    this: &qobject::SecondScreen,
    update: impl FnOnce(&mut settings::SecondScreenDeviceSettings),
) {
    let id = selected_device_id(this);
    if id.is_empty() {
        return;
    }
    let mut all = settings::second_screen_settings();
    let mut cfg = all.for_device(&id);
    update(&mut cfg);
    all.set_device(&id, cfg);
    settings::set_second_screen_settings(all.clone());
    let _ = save_settings_file(|s| s.second_screen = all);
}

fn path_from_url(url: &QString) -> Option<PathBuf> {
    let raw = String::from(url);
    if raw.trim().is_empty() {
        return None;
    }
    if let Some(local) = QUrl::from(url).to_local_file() {
        let s = String::from(&local);
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    Some(PathBuf::from(raw))
}

#[derive(Clone)]
struct PhoneInfo {
    id: String,
    name: String,
    online: bool,
    pc_mirror_enabled: bool,
    has_mirror_pc_capability: bool,
}

fn phones_info() -> Vec<PhoneInfo> {
    let phones: Vec<_> = core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .filter(|d| matches!(d.info.kind, DeviceKind::Phone | DeviceKind::Tablet | DeviceKind::Unknown))
            .map(|d| (d.id, d.info.name.clone(), matches!(d.link, nectarlink_core::LinkState::Online { .. })))
            .collect()
    });
    phones
        .into_iter()
        .map(|(id, name, online)| {
            let (pc_mirror_enabled, has_mirror_pc_capability) = core_host::node()
                .map(|n| {
                    let enabled = n
                        .device_toggles(id)
                        .ok()
                        .and_then(|t| {
                            t.into_iter()
                                .find(|(k, _)| *k == nectarlink_core::PC_MIRROR_TOGGLE)
                                .map(|(_, v)| v)
                        })
                        .unwrap_or(false);
                    let has_cap = n.peer_offers(id, "mirror.pc");
                    (enabled, has_cap)
                })
                .unwrap_or((false, false));
            PhoneInfo { id: id.to_string(), name, online, pc_mirror_enabled, has_mirror_pc_capability }
        })
        .collect()
}

fn phones_json(infos: &[PhoneInfo]) -> String {
    let list: Vec<_> = infos
        .iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id,
                "name": p.name,
                "online": p.online,
                "pcMirrorEnabled": p.pc_mirror_enabled,
                "hasMirrorPcCapability": p.has_mirror_pc_capability,
            })
        })
        .collect();
    serde_json::Value::Array(list).to_string()
}

fn capture_available() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn blocker_for(
    device_id: &str,
    infos: &[PhoneInfo],
    active_peer: Option<nectarlink_core::DeviceId>,
) -> &'static str {
    let id = device_id.trim();
    if id.is_empty() {
        return if infos.is_empty() { "no_device" } else { "no_device_selected" };
    }
    let Some(info) = infos.iter().find(|p| p.id == id) else {
        return "no_device";
    };
    if !info.online {
        return "offline";
    }
    if !info.has_mirror_pc_capability {
        return "missing_capability";
    }
    if !capture_available() {
        return "capture_unavailable";
    }
    if !info.pc_mirror_enabled {
        return "pc_mirror_off";
    }
    if active_peer.is_some() {
        return "session_active";
    }
    ""
}

/// The phone's longer side, learned from its last view (Fit phone sizing).
fn second_screen_phone_long() -> u32 {
    #[cfg(windows)]
    {
        crate::win::virtual_display::phone_long_edge()
    }
    #[cfg(not(windows))]
    {
        1920
    }
}

fn mirror_options(
    cfg: &settings::SecondScreenDeviceSettings,
    display: u32,
    monitor_long: u32,
    touch: bool,
    pen: bool,
) -> nectarlink_core::MirrorPcOpen {
    let max_size = crate::pc_mirror::second_screen_max_size(
        &cfg.resolution,
        second_screen_phone_long(),
        monitor_long,
        cfg.scale_pct,
    );
    nectarlink_core::MirrorPcOpen {
        open: 0,
        display: Some(display),
        fps: cfg.fps.max(1),
        max_size,
        bitrate: default_bitrate(&cfg.quality),
        orientation: cfg.orientation.clone(),
        touch,
        pen,
        cursor: cfg.cursor,
        stay_awake: cfg.stay_awake,
    }
}

/// Sends the open and records the failure reason the page shows. The pending
/// marker stays until the capture session appears (or the timeout refresh).
async fn finish_open(dev: DeviceId, options: nectarlink_core::MirrorPcOpen) {
    let Some(node) = core_host::node() else {
        *pending_start().lock().unwrap_or_else(|e| e.into_inner()) = None;
        *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "not_running".to_owned();
        core_host::host().hub.changed(Changes::MIRROR);
        return;
    };
    match node.mirror_pc_open(dev, options).await {
        Ok(ready) => {
            #[cfg(windows)]
            crate::win::virtual_display::remember_phone(ready.width, ready.height, ready.refresh);
        }
        Err(e) => {
            *pending_start().lock().unwrap_or_else(|e| e.into_inner()) = None;
            let code = match e {
                nectarlink_core::Error::Denied => "denied",
                nectarlink_core::Error::Unsupported => "unsupported",
                nectarlink_core::Error::Timeout => "timeout",
                nectarlink_core::Error::NotFound => "not_found",
                _ => "start_failed",
            };
            tracing::warn!(code, err = %e, "second screen: start failed");
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = code.to_owned();
            #[cfg(windows)]
            crate::win::virtual_display::session_ended();
        }
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

/// The touch/pen options a session for `dev` may use right now.
fn input_options(dev: DeviceId, cfg: &settings::SecondScreenDeviceSettings) -> (bool, bool) {
    let remote_toggle = core_host::node()
        .and_then(|n| n.device_toggles(dev).ok())
        .and_then(|t| t.into_iter().find(|(k, _)| *k == "remote_input").map(|(_, v)| v))
        .unwrap_or(false);
    let remote_cap = input_inject_available();
    (
        remote_input_enabled(cfg.touch, remote_toggle, remote_cap),
        remote_input_enabled(cfg.pen, remote_toggle, remote_cap),
    )
}

/// Creates the extended virtual monitor when needed and returns its display
/// id and long edge, switching Windows to Extend if it isn't already.
#[cfg(windows)]
async fn second_screen_display(
    cfg: &settings::SecondScreenDeviceSettings,
) -> Result<(u32, u32), &'static str> {
    let orientation = cfg.orientation.clone();
    let fps = cfg.fps;
    let remove = cfg.remove_virtual_display;
    let created = tokio::task::spawn_blocking(move || {
        let id = crate::win::virtual_display::ensure(&orientation, fps, remove)?;
        // The new virtual monitor is often added duplicated, which would leave
        // the user picking "Extend" in Windows by hand.
        crate::win::displays::switch_to_extend();
        Ok::<_, &'static str>(id)
    })
    .await;
    let id = match created {
        Ok(Ok(id)) => id,
        Ok(Err(code)) => {
            tracing::warn!(code, "second screen: virtual display failed");
            return Err(code);
        }
        Err(e) => {
            tracing::warn!(error = %e, "second screen: virtual display task failed");
            return Err("virtual_display_failed");
        }
    };
    // Switching to Extend can reorder the displays, so look the virtual
    // monitor up again instead of trusting the id returned before the switch.
    let displays = crate::win::displays::list();
    let monitor = displays
        .iter()
        .find(|d| d.virtual_display && !d.primary)
        .or_else(|| displays.iter().find(|d| d.id == id));
    let (display, monitor_long) =
        monitor.map(|d| (d.id, d.width().max(d.height()))).unwrap_or((id, second_screen_phone_long()));
    Ok((display, monitor_long))
}

#[cfg(not(windows))]
async fn second_screen_display(
    _cfg: &settings::SecondScreenDeviceSettings,
) -> Result<(u32, u32), &'static str> {
    Err("unsupported")
}

/// Creates the virtual monitor when needed, then sends the open. Shared by
/// the first start and by live restarts, so a settings change follows the
/// same path as pressing Start again.
async fn launch_session(dev: DeviceId, cfg: settings::SecondScreenDeviceSettings) {
    let (touch, pen) = input_options(dev, &cfg);
    let (display, monitor_long) = match second_screen_display(&cfg).await {
        Ok(found) => found,
        Err(code) => {
            *pending_start().lock().unwrap_or_else(|e| e.into_inner()) = None;
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = code.to_owned();
            core_host::host().hub.changed(Changes::MIRROR);
            return;
        }
    };
    let options = mirror_options(&cfg, display, monitor_long, touch, pen);
    finish_open(dev, options).await;
}

/// Applies a settings change to the session already running for `id`: the
/// capture stops and a new open with the saved options starts it again. No
/// session means nothing to do (the next Start uses the new settings).
fn restart_active(id: &str) {
    let id = id.trim();
    if id.is_empty() {
        return;
    }
    let Some(dev) = super::parse_device(&QString::from(id)) else {
        return;
    };
    if crate::pc_mirror::active_peer() != Some(dev) {
        return;
    }
    let cfg = settings::second_screen_settings().for_device(id);
    #[cfg(windows)]
    if crate::win::virtual_display::status() != "available" {
        return;
    }
    tracing::info!(device = %id, fps = cfg.fps, quality = %cfg.quality, "second screen: applying settings live");
    *pending_start().lock().unwrap_or_else(|e| e.into_inner()) =
        Some(PendingStart { device: dev, since: Instant::now() });
    *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "starting".to_owned();
    // A fresh open makes the phone start a new session with the new options;
    // the old capture stays up until that `mirror.start` replaces it, and the
    // virtual display (Extend) is reused instead of removed and recreated.
    core_host::host().hub.changed(Changes::MIRROR);
    core_host::spawn(async move { launch_session(dev, cfg).await });
    core_host::spawn(async move {
        tokio::time::sleep(START_TIMEOUT + Duration::from_millis(250)).await;
        core_host::host().hub.changed(Changes::MIRROR);
    });
}

/// Applies options changed on the phone showing this PC's Second screen: saves
/// them for that phone and starts the session again with the new values.
pub(crate) fn apply_remote_options(device: &DeviceId, options: &nectarlink_core::MirrorPcOptions) {
    let id = device.to_string();
    #[cfg(windows)]
    crate::win::virtual_display::remember_phone(options.width, options.height, options.refresh);
    let mut all = settings::second_screen_settings();
    let mut cfg = all.for_device(&id);
    if let Some(v) = &options.orientation {
        cfg.orientation = v.clone();
    }
    if let Some(v) = options.fps {
        cfg.fps = v;
    }
    if let Some(v) = &options.quality {
        cfg.quality = v.clone();
    }
    if let Some(v) = &options.resolution {
        cfg.resolution = v.clone();
    }
    if let Some(v) = options.scale_pct {
        cfg.scale_pct = v;
    }
    if let Some(v) = options.touch {
        cfg.touch = v;
    }
    if let Some(v) = options.pen {
        cfg.pen = v;
    }
    if let Some(v) = options.cursor {
        cfg.cursor = v;
    }
    if let Some(v) = options.stay_awake {
        cfg.stay_awake = v;
    }
    all.set_device(&id, cfg);
    settings::set_second_screen_settings(all.clone());
    let _ = save_settings_file(|s| s.second_screen = all);
    tracing::info!(device = %id, "second screen: options changed from the phone");
    // Input/flags apply to the running view without restarting capture.
    // Frame rate, quality, size and orientation reshape the virtual monitor
    // and need a fresh open; the phone keeps its view.
    let capture_changed = options.fps.is_some()
        || options.quality.is_some()
        || options.resolution.is_some()
        || options.scale_pct.is_some()
        || options.orientation.is_some()
        || options.cursor.is_some()
        || options.width.is_some()
        || options.height.is_some()
        || options.refresh.is_some();
    if capture_changed {
        restart_active(&id);
    } else {
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

impl qobject::SecondScreen {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let mut id = selected_device_id(&self);
        let infos = phones_info();
        if id.is_empty() {
            if let Some(first) = infos.first() {
                id = first.id.clone();
            }
        } else if !infos.iter().any(|p| p.id == id) {
            id = infos.first().map(|p| p.id.clone()).unwrap_or_default();
        }

        let active_peer = crate::pc_mirror::active_peer();
        let active_origin = crate::pc_mirror::active_origin().unwrap_or_default();
        let active_name = active_peer
            .map(|p| core_host::host().hub.read(|s| s.name_of(&p).unwrap_or_else(|| p.short())))
            .unwrap_or_default();
        let blocker = blocker_for(&id, &infos, active_peer);
        #[cfg(windows)]
        let (virtual_status, virtual_active) =
            (crate::win::virtual_display::status(), crate::win::virtual_display::is_active());
        #[cfg(not(windows))]
        let (virtual_status, virtual_active) = ("unsupported", false);

        // Pending PC-initiated start: clears when session appears or times out.
        let mut pending = pending_start().lock().unwrap_or_else(|e| e.into_inner());
        let mut starting = false;
        let mut status = last_status().lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(p) = pending.clone() {
            if active_peer == Some(p.device) {
                *pending = None;
                status = "active".to_owned();
                *last_status().lock().unwrap_or_else(|e| e.into_inner()) = status.clone();
            } else if p.since.elapsed() > START_TIMEOUT {
                *pending = None;
                status = "timeout".to_owned();
                *last_status().lock().unwrap_or_else(|e| e.into_inner()) = status.clone();
            } else {
                starting = true;
                status = "starting".to_owned();
            }
        } else if active_peer.is_some() {
            if status == "starting" || status == "timeout" || status.is_empty() {
                status = "active".to_owned();
                *last_status().lock().unwrap_or_else(|e| e.into_inner()) = status.clone();
            }
        } else if status == "active" {
            status = "stopped".to_owned();
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = status.clone();
        }
        drop(pending);

        self.as_mut().set_device_id(QString::from(&id));
        self.as_mut().set_phones_json(QString::from(&phones_json(&infos)));
        self.as_mut().set_active(active_peer.is_some());
        self.as_mut().set_active_name(QString::from(&active_name));
        self.as_mut().set_origin(QString::from(active_origin));
        self.as_mut().set_blocker(QString::from(blocker));
        self.as_mut().set_available(blocker.is_empty());
        self.as_mut().set_starting(starting);
        self.as_mut().set_status_code(QString::from(&status));
        self.as_mut().set_device_settings_json(QString::from(&device_settings_json_for(&id)));
        self.as_mut().set_input_allowed(input_allowed(&id));
        self.as_mut().set_virtual_display_status(QString::from(virtual_status));
        self.as_mut().set_virtual_display_active(virtual_active);
    }

    pub fn set_selected_device(mut self: Pin<&mut Self>, device: &QString) {
        self.as_mut().set_device_id(QString::from(&String::from(device)));
        self.as_mut().set_status_code(QString::default());
        self.refresh();
    }

    pub fn start(mut self: Pin<&mut Self>, device: &QString) -> QString {
        let id = String::from(device);
        tracing::info!(device = %id, "second screen: start requested");
        let id = if id.trim().is_empty() { selected_device_id(&self) } else { id };
        let infos = phones_info();
        let active_peer = crate::pc_mirror::active_peer();
        if start_busy(active_peer) {
            tracing::info!("second screen: start blocked by busy session");
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "busy".to_owned();
            self.as_mut().set_status_code(QString::from("busy"));
            return QString::from("busy");
        }
        let blocker = blocker_for(&id, &infos, active_peer);
        tracing::info!(blocker, phones = infos.len(), "second screen: start blocker check");
        if !blocker.is_empty() {
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = blocker.to_owned();
            self.as_mut().set_status_code(QString::from(blocker));
            return QString::from(blocker);
        }
        let Some(dev) = super::parse_device(&QString::from(&id)) else {
            tracing::info!(id = %id, "second screen: start could not parse device id");
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "no_device".to_owned();
            self.as_mut().set_status_code(QString::from("no_device"));
            return QString::from("no_device");
        };

        let cfg = settings::second_screen_settings().for_device(&id);

        // The virtual monitor is created before the phone's open is sent, so
        // the display id in the options is real. It takes seconds, so it runs
        // off the UI thread like the open below.
        #[cfg(windows)]
        {
            let status = crate::win::virtual_display::status();
            if status != "available" {
                *last_status().lock().unwrap_or_else(|e| e.into_inner()) = status.to_owned();
                self.as_mut().set_status_code(QString::from(status));
                return QString::from(status);
            }
        }
        #[cfg(not(windows))]
        {
            *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "unsupported".to_owned();
            self.as_mut().set_status_code(QString::from("unsupported"));
            return QString::from("unsupported");
        }

        *pending_start().lock().unwrap_or_else(|e| e.into_inner()) =
            Some(PendingStart { device: dev, since: Instant::now() });
        *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "starting".to_owned();
        self.as_mut().set_starting(true);
        self.as_mut().set_status_code(QString::from("starting"));

        core_host::spawn(async move { launch_session(dev, cfg).await });
        core_host::spawn(async move {
            tokio::time::sleep(START_TIMEOUT + Duration::from_millis(250)).await;
            core_host::host().hub.changed(Changes::MIRROR);
        });
        QString::from("starting")
    }

    pub fn stop(mut self: Pin<&mut Self>, device: &QString) {
        let id = String::from(device);
        tracing::info!(device = %id, "second screen: stop requested");
        let id = if id.trim().is_empty() { selected_device_id(&self) } else { id };
        if let Some(dev) = super::parse_device(&QString::from(&id)) {
            // Stop only this device's session.
            crate::pc_mirror::stop_for(&dev);
            core_host::spawn(async move {
                if let Some(node) = core_host::node() {
                    node.mirror_stop(dev, nectarlink_core::MIRROR_SCREEN).await;
                }
            });
            let mut pending = pending_start().lock().unwrap_or_else(|e| e.into_inner());
            if pending.as_ref().is_some_and(|p| p.device == dev) {
                *pending = None;
            }
        }
        *last_status().lock().unwrap_or_else(|e| e.into_inner()) = "stopped".to_owned();
        self.as_mut().set_status_code(QString::from("stopped"));
        self.refresh();
    }

    pub fn rotate(self: Pin<&mut Self>) {
        let id = selected_device_id(&self);
        if id.is_empty() {
            return;
        }
        let mut all = settings::second_screen_settings();
        let mut cfg = all.for_device(&id);
        cfg.orientation = match cfg.orientation.as_str() {
            "auto" => "portrait".to_owned(),
            "portrait" => "landscape".to_owned(),
            _ => "auto".to_owned(),
        };
        let orientation = cfg.orientation.clone();
        all.set_device(&id, cfg);
        settings::set_second_screen_settings(all.clone());
        let _ = save_settings_file(|s| s.second_screen = all);

        // D3: send orientation to the active PC-originated session.
        if let (Some(active), Some(dev)) =
            (crate::pc_mirror::active_peer(), super::parse_device(&QString::from(&id)))
            && active == dev
        {
            core_host::spawn(async move {
                if let Some(node) = core_host::node() {
                    let _ = node.mirror_pc_orient(dev, &orientation).await;
                }
            });
        }
        self.refresh();
    }

    pub fn set_resolution(self: Pin<&mut Self>, mode: &QString) {
        let value = String::from(mode);
        update_selected_device_setting(&self, |cfg| cfg.resolution = value);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_scale_pct(self: Pin<&mut Self>, value: i32) {
        update_selected_device_setting(&self, |cfg| cfg.scale_pct = value.max(0) as u32);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_orientation(self: Pin<&mut Self>, value: &QString) {
        let orientation = String::from(value);
        let orientation_for_send = orientation.clone();
        update_selected_device_setting(&self, |cfg| cfg.orientation = orientation);
        let id = selected_device_id(&self);
        self.refresh();
        if let (Some(active), Some(dev)) =
            (crate::pc_mirror::active_peer(), super::parse_device(&QString::from(&id)))
            && active == dev
        {
            // The phone turns its view at once; the virtual monitor also has
            // to be reshaped, which needs the session to start again.
            core_host::spawn(async move {
                if let Some(node) = core_host::node() {
                    let _ = node.mirror_pc_orient(dev, &orientation_for_send).await;
                }
            });
            restart_active(&id);
        }
    }

    pub fn set_fps(self: Pin<&mut Self>, value: i32) {
        update_selected_device_setting(&self, |cfg| cfg.fps = value.max(0) as u32);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_quality(self: Pin<&mut Self>, value: &QString) {
        let value = String::from(value);
        update_selected_device_setting(&self, |cfg| cfg.quality = value);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_touch(self: Pin<&mut Self>, on: bool) {
        update_selected_device_setting(&self, |cfg| cfg.touch = on);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_pen(self: Pin<&mut Self>, on: bool) {
        update_selected_device_setting(&self, |cfg| cfg.pen = on);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_cursor(self: Pin<&mut Self>, on: bool) {
        update_selected_device_setting(&self, |cfg| cfg.cursor = on);
        let id = selected_device_id(&self);
        self.refresh();
        restart_active(&id);
    }

    pub fn set_stay_awake(self: Pin<&mut Self>, on: bool) {
        update_selected_device_setting(&self, |cfg| cfg.stay_awake = on);
        self.refresh();
    }

    pub fn set_remove_virtual_display(self: Pin<&mut Self>, on: bool) {
        update_selected_device_setting(&self, |cfg| cfg.remove_virtual_display = on);
        self.refresh();
    }

    pub fn remove_virtual_display(mut self: Pin<&mut Self>) -> QString {
        #[cfg(windows)]
        {
            let code = match crate::win::virtual_display::remove() {
                Ok(()) => "",
                Err(e) => e,
            };
            if !code.is_empty() {
                *last_status().lock().unwrap_or_else(|e| e.into_inner()) = code.to_owned();
                self.as_mut().set_status_code(QString::from(code));
            }
            self.refresh();
            QString::from(code)
        }
        #[cfg(not(windows))]
        {
            self.as_mut().set_status_code(QString::from("unsupported"));
            QString::from("unsupported")
        }
    }

    pub fn open_vdd_download(&self) -> QString {
        #[cfg(windows)]
        {
            match crate::win::shell::open_url(
                "https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/latest",
            ) {
                Ok(()) => QString::default(),
                Err(e) => {
                    tracing::warn!(error = %e, "can't open the virtual display driver page");
                    QString::from("open_failed")
                }
            }
        }
        #[cfg(not(windows))]
        {
            QString::from("unsupported")
        }
    }

    pub fn export_to(&self, url: &QString) -> QString {
        let Some(path) = path_from_url(url) else {
            return QString::from("invalid_path");
        };
        let id = selected_device_id(self);
        if id.is_empty() {
            return QString::from("no_device_selected");
        }
        let cfg = settings::second_screen_settings().for_device(&id);
        let json = cfg.to_backup_json();
        match std::fs::write(&path, json) {
            Ok(()) => QString::default(),
            Err(_) => QString::from("export_failed"),
        }
    }

    pub fn import_from(mut self: Pin<&mut Self>, url: &QString) -> QString {
        let Some(path) = path_from_url(url) else {
            self.as_mut().set_status_code(QString::from("invalid_path"));
            return QString::from("invalid_path");
        };
        let id = selected_device_id(&self);
        if id.is_empty() {
            self.as_mut().set_status_code(QString::from("no_device_selected"));
            return QString::from("no_device_selected");
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) => {
                self.as_mut().set_status_code(QString::from("import_failed"));
                return QString::from("import_failed");
            }
        };
        let imported = match settings::SecondScreenDeviceSettings::from_backup_json(&text) {
            Ok(v) => v,
            Err(e) if e.contains("newer version") => {
                self.as_mut().set_status_code(QString::from("newer_schema"));
                return QString::from("newer_schema");
            }
            Err(e) if e.contains("too big") => {
                self.as_mut().set_status_code(QString::from("too_large"));
                return QString::from("too_large");
            }
            Err(e) if e.contains("isn't a Second screen backup") => {
                self.as_mut().set_status_code(QString::from("wrong_format"));
                return QString::from("wrong_format");
            }
            Err(e) if e.contains("invalid schema") => {
                self.as_mut().set_status_code(QString::from("invalid_schema"));
                return QString::from("invalid_schema");
            }
            Err(_) => {
                self.as_mut().set_status_code(QString::from("invalid_backup"));
                return QString::from("invalid_backup");
            }
        };
        // from_backup_json already sanitizes; apply to selected device only.
        let mut all = settings::second_screen_settings();
        all.set_device(&id, imported);
        settings::set_second_screen_settings(all.clone());
        let ok = save_settings_file(|s| s.second_screen = all).is_ok();
        let code = if ok { "" } else { "save_failed" };
        self.as_mut().set_status_code(QString::from(code));
        self.refresh();
        QString::from(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(id: &str, online: bool, cap: bool, toggle: bool) -> PhoneInfo {
        PhoneInfo {
            id: id.into(),
            name: "Pixel".into(),
            online,
            pc_mirror_enabled: toggle,
            has_mirror_pc_capability: cap,
        }
    }

    #[test]
    fn blocker_codes_cover_required_cases() {
        let infos = vec![phone("dev1", false, true, true)];
        assert_eq!(blocker_for("", &[], None), "no_device");
        assert_eq!(blocker_for("", &infos, None), "no_device_selected");
        assert_eq!(blocker_for("dev1", &infos, None), "offline");

        let mut p = infos[0].clone();
        p.online = true;
        p.has_mirror_pc_capability = false;
        assert_eq!(blocker_for("dev1", &[p.clone()], None), "missing_capability");

        p.has_mirror_pc_capability = true;
        p.pc_mirror_enabled = false;
        assert_eq!(blocker_for("dev1", &[p.clone()], None), "pc_mirror_off");

        p.pc_mirror_enabled = true;
        let code = blocker_for("dev1", &[p.clone()], None);
        if capture_available() {
            assert_eq!(code, "");
            // Session already active blocks a new start.
            let active = nectarlink_core::DeviceId([9u8; 32]);
            assert_eq!(blocker_for("dev1", &[p], Some(active)), "session_active");
        } else {
            assert_eq!(code, "capture_unavailable");
        }
    }

    #[test]
    fn file_url_is_converted_to_local_path() {
        let p = path_from_url(&QString::from("file:///C:/Users/me/backup.json")).unwrap();
        assert_eq!(p, PathBuf::from("C:/Users/me/backup.json"));
    }

    #[test]
    fn remote_input_requires_pref_toggle_and_capability() {
        assert!(remote_input_enabled(true, true, true));
        assert!(!remote_input_enabled(false, true, true));
        assert!(!remote_input_enabled(true, false, true));
        assert!(!remote_input_enabled(true, true, false));
    }

    #[test]
    fn start_busy_only_when_session_active() {
        assert!(!start_busy(None));
        assert!(start_busy(Some(nectarlink_core::DeviceId([1; 32]))));
    }
}
