// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `HomeDiscovery`: what Home and the rail show about the phones beyond the
//! device list: the rail's badges, Continuity Camera, and the LocalSend devices
//! nearby. It also keeps the latest photo of the phone Home shows, for the
//! Shelf.
//!
//! QML makes it with the main window, not at startup: the badges and
//! LocalSend's copy in the hub live in Rust, and the object shows them once
//! it's there.

use std::{
    pin::Pin,
    sync::{Mutex, OnceLock},
};

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use nectarlink_core::{DeviceId, FeatureState, LinkState};

use super::app::{describe, show_message};
use crate::{core_host, state::Changes};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// What the rail's badges show: texts not read here and missed calls
        /// not looked at (for the phone shown), plus active notifications across
        /// all paired phones.
        #[qproperty(i32, unread_messages_badge)]
        #[qproperty(i32, missed_calls_badge)]
        #[qproperty(i32, notifications_badge)]
        /// What's waiting on each device, texts and missed calls together:
        /// `{ "<device ID>": count }`, left out when none.
        #[qproperty(QString, device_badges)]
        /// Continuity Camera state (in-flight request and fallback paste prompt).
        #[qproperty(bool, continuity_camera_busy)]
        #[qproperty(QString, continuity_camera_status)]
        #[qproperty(bool, continuity_paste_prompt_visible)]
        #[qproperty(QString, continuity_paste_prompt_title)]
        #[qproperty(QString, continuity_paste_prompt_body)]
        /// LocalSend LAN sharing state and discovered peers (`[{ id, alias, deviceModel, deviceType, fingerprint, ip, port, protocol }]`).
        #[qproperty(bool, localsend_enabled)]
        #[qproperty(bool, localsend_receiving)]
        #[qproperty(QString, localsend_peers_json)]
        /// Paired devices that answer LocalSend nearby and aren't listed:
        /// they send through NectarLink. The card says so while there are any.
        #[qproperty(i32, localsend_paired_hidden)]
        type HomeDiscovery = super::HomeDiscoveryRust;

        /// Enables or disables LocalSend LAN discovery and file sharing.
        #[qinvokable]
        fn toggle_localsend(self: Pin<&mut HomeDiscovery>, enabled: bool);
        /// Triggers an immediate LocalSend multicast/HTTP discovery announcement.
        #[qinvokable]
        fn refresh_localsend(self: Pin<&mut HomeDiscovery>);
        /// The user agreed to send to a LocalSend device that doesn't encrypt: for the next send.
        #[qinvokable]
        fn allow_unencrypted_localsend(self: &HomeDiscovery, id: &QString);
        /// Starts a Continuity Camera capture (`"photo"` or `"scan"`) on the active phone.
        #[qinvokable]
        fn start_continuity_camera(self: &HomeDiscovery, mode: &QString);
        /// Cancels an active Continuity Camera capture request.
        #[qinvokable]
        fn cancel_continuity_camera(self: &HomeDiscovery);
        /// Pastes the captured Continuity Camera image into the current external window.
        #[qinvokable]
        fn confirm_continuity_paste(self: &HomeDiscovery);
        /// Dismisses the missing-window paste confirmation prompt, keeping the image on the clipboard.
        #[qinvokable]
        fn dismiss_continuity_paste(self: &HomeDiscovery);
        /// Which phone the Home page is showing (`""` when hidden): its latest photo is kept for the
        /// Shelf, and the command palette starts with it.
        #[qinvokable]
        fn watch_home_summary(self: &HomeDiscovery, device: &QString);
        /// Counts the rail's badges for this phone ("" for none).
        #[qinvokable]
        #[cxx_name = "watchBadges"]
        fn watch_badges(self: &HomeDiscovery, device: &QString);
        /// The Calls page is showing (or not).
        #[qinvokable]
        #[cxx_name = "setCallsOpen"]
        fn set_calls_open(self: &HomeDiscovery, open: bool);
        /// The Notifications page is on screen (or not): what it shows is looked at (#1104).
        #[qinvokable]
        #[cxx_name = "setNotificationsOpen"]
        fn set_notifications_open(self: &HomeDiscovery, open: bool);
    }

    impl cxx_qt::Threading for HomeDiscovery {}
    impl cxx_qt::Initialize for HomeDiscovery {}
}

#[derive(Default)]
pub struct HomeDiscoveryRust {
    unread_messages_badge: i32,
    missed_calls_badge: i32,
    notifications_badge: i32,
    device_badges: QString,
    continuity_camera_busy: bool,
    continuity_camera_status: QString,
    continuity_paste_prompt_visible: bool,
    continuity_paste_prompt_title: QString,
    continuity_paste_prompt_body: QString,
    localsend_enabled: bool,
    localsend_receiving: bool,
    localsend_peers_json: QString,
    localsend_paired_hidden: i32,
}

/// The HomeDiscovery's thread handle while QML has it.
static HOME_DISCOVERY: OnceLock<Mutex<Option<CxxQtThread<qobject::HomeDiscovery>>>> = OnceLock::new();

fn home_discovery() -> Option<CxxQtThread<qobject::HomeDiscovery>> {
    HOME_DISCOVERY.get()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What the rail's badges show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Badges {
    texts: u32,
    missed: u32,
    notifications: u32,
    devices: String,
}

/// The badges as badges.rs last sent them, for a HomeDiscovery QML makes later.
static BADGES: Mutex<Option<Badges>> = Mutex::new(None);

/// Sets the rail's badges (from any thread).
pub(crate) fn show_badges(texts: u32, missed: u32, notifications: u32, devices: &str) {
    let badges = Badges { texts, missed, notifications, devices: devices.to_owned() };
    *BADGES.lock().unwrap_or_else(|e| e.into_inner()) = Some(badges.clone());
    if let Some(qt) = home_discovery() {
        let _ = qt.queue(move |object| object.show_badges(&badges));
    }
}

/// LocalSend's state as the node has it now, copied into the hub, which
/// names LocalSend devices from it (`AppState::name_of`). AppController keeps
/// the copy current whether or not QML has made HomeDiscovery.
pub(super) fn sync_localsend() -> (bool, bool, Vec<nectarlink_core::LocalSendPeer>) {
    let (enabled, receiving, peers) = match core_host::node() {
        Some(node) => (node.localsend_enabled(), node.localsend_receiving(), node.localsend_peers()),
        None => (false, false, Vec::new()),
    };
    core_host::host().hub.update(|s| {
        s.localsend_enabled = enabled;
        s.localsend_receiving = receiving;
        s.localsend_peers = peers.clone();
        Changes::NONE
    });
    (enabled, receiving, peers)
}

impl cxx_qt::Initialize for qobject::HomeDiscovery {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_localsend_peers_json(QString::from("[]"));
        self.as_mut().refresh_localsend_state();
        let qt = self.qt_thread();
        super::attach(&HOME_DISCOVERY, qt.clone(), || {
            // What's known now: the main window may open long after startup.
            let badges = BADGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(badges) = badges {
                self.as_mut().show_badges(&badges);
            }
            self.as_mut().refresh_continuity();
        });
        super::subscribe(qt.clone(), Changes::CONTINUITY, Self::refresh_continuity);
        super::subscribe(qt, Changes::LOCALSEND | Changes::STATUS, Self::refresh_localsend_state);
    }
}

impl Drop for HomeDiscoveryRust {
    fn drop(&mut self) {
        if let Some(cell) = HOME_DISCOVERY.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

impl qobject::HomeDiscovery {
    fn show_badges(mut self: Pin<&mut Self>, badges: &Badges) {
        self.as_mut().set_device_badges(QString::from(&badges.devices));
        self.as_mut().set_unread_messages_badge(badges.texts as i32);
        self.as_mut().set_missed_calls_badge(badges.missed as i32);
        self.as_mut().set_notifications_badge(badges.notifications as i32);
    }

    fn refresh_continuity(mut self: Pin<&mut Self>) {
        let view = crate::continuity_camera::view();
        self.as_mut().set_continuity_camera_busy(view.busy);
        self.as_mut().set_continuity_camera_status(QString::from(&view.status));
        self.as_mut().set_continuity_paste_prompt_visible(view.paste_prompt_visible);
        self.as_mut().set_continuity_paste_prompt_title(QString::from(&view.paste_prompt_title));
        self.as_mut().set_continuity_paste_prompt_body(QString::from(&view.paste_prompt_body));
    }

    fn refresh_localsend_state(mut self: Pin<&mut Self>) {
        let (enabled, receiving, peers) = sync_localsend();
        let json = localsend_peers_json(peers);
        self.as_mut().set_localsend_enabled(enabled);
        self.as_mut().set_localsend_receiving(receiving);
        self.as_mut().set_localsend_peers_json(QString::from(&json));
        let hidden = core_host::node().filter(|_| enabled).map_or(0, |node| node.localsend_paired_hidden());
        self.as_mut().set_localsend_paired_hidden(i32::try_from(hidden).unwrap_or(i32::MAX));
    }

    pub fn toggle_localsend(mut self: Pin<&mut Self>, enabled: bool) {
        if let Some(node) = core_host::node()
            && let Err(e) = node.set_localsend_enabled(enabled)
        {
            show_message(describe(&e));
        }
        self.as_mut().refresh_localsend_state();
        core_host::host().hub.changed(Changes::LOCALSEND);
    }

    pub fn allow_unencrypted_localsend(&self, id: &QString) {
        if let (Some(node), Ok(id)) = (core_host::node(), id.to_string().parse()) {
            node.localsend_allow_unencrypted(id);
        }
    }

    pub fn refresh_localsend(mut self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            node.refresh_localsend();
        }
        self.as_mut().refresh_localsend_state();
    }

    pub fn start_continuity_camera(&self, mode: &QString) {
        let idx = super::app::current_device().max(0) as usize;
        crate::continuity_camera::start_for_index(idx, &String::from(mode));
    }

    pub fn cancel_continuity_camera(&self) {
        crate::continuity_camera::cancel();
    }

    pub fn confirm_continuity_paste(&self) {
        crate::continuity_camera::confirm_paste();
    }

    pub fn dismiss_continuity_paste(&self) {
        crate::continuity_camera::dismiss_paste();
    }

    pub fn watch_badges(&self, device: &QString) {
        crate::badges::watch(super::parse_device(device));
    }

    pub fn set_calls_open(&self, open: bool) {
        crate::badges::set_calls_open(open);
    }

    pub fn set_notifications_open(&self, open: bool) {
        crate::badges::set_notifications_open(open);
    }

    pub fn watch_home_summary(&self, device: &QString) {
        watch_home(super::parse_device(device));
    }
}

/// The LocalSend devices nearby, as Home's LocalSend card reads them.
fn localsend_peers_json(peers: Vec<nectarlink_core::LocalSendPeer>) -> String {
    let entries: Vec<serde_json::Value> = peers
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id.to_string(),
                "alias": p.alias,
                "deviceModel": p.device_model.unwrap_or_default(),
                "deviceType": p.device_type,
                "fingerprint": p.fingerprint,
                "ip": p.ip,
                "port": p.port,
                "protocol": p.protocol,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

// ---- The latest photo, for the Shelf (never polled) ----

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PhotoSummary {
    pub(super) photo_loaded: bool,
    pub(super) photo_busy: bool,
    /// Something changed while the phone was being asked: ask once more.
    pub(super) photo_again: bool,
    pub(super) photo_id: String,
    pub(super) photo_name: String,
    pub(super) photo_date: i64,
    pub(super) photo_thumb: String,
    pub(super) photo_is_screenshot: bool,
}

#[derive(Debug, Default)]
struct HomeSummaryStore {
    watched: Option<DeviceId>,
    devices: std::collections::HashMap<DeviceId, PhotoSummary>,
}

static HOME_SUMMARY: Mutex<Option<HomeSummaryStore>> = Mutex::new(None);

/// The latest photo known for one device.
pub(super) fn device_summary(dev: &DeviceId) -> Option<PhotoSummary> {
    home_store(|s| s.devices.get(dev).cloned())
}

fn home_store<T>(f: impl FnOnce(&mut HomeSummaryStore) -> T) -> T {
    f(HOME_SUMMARY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Lets go of the summaries while the window is closed to the tray.
pub(super) fn release_home_summary() {
    home_store(|s| {
        s.watched = None;
        s.devices.clear();
    });
}

/// An unpaired phone's Home layout (#476) goes with it, here and on disk.
pub(super) fn forget_home_layout(device: &str) {
    if crate::settings::with_home_layouts(|all| all.forget(device)) {
        let forgotten = crate::settings::Settings::update(&core_host::host().data_dir, |s| {
            s.home_layouts.forget(device);
        });
        if let Err(e) = forgotten {
            tracing::warn!(error = %e, "can't forget an unpaired phone's Home layout");
        }
    }
}

fn watch_home(device: Option<DeviceId>) {
    crate::command_palette::set_preferred_device(device);
    home_store(|s| s.watched = device);
    if let Some(id) = device {
        refresh_photo(id, false);
    }
}

pub(crate) fn on_home_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::NodeEvent;
    let watched = home_store(|s| s.watched);
    let shelf_active = super::clipboard_overlays::is_shelf_open();
    match event {
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if watched == Some(*device) => {
            // A new connection reads it all again; another path on the same
            // one only fills in what hasn't loaded yet.
            let news = core_host::link_is_news(device);
            refresh_photo(*device, news);
        }
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            home_store(|s| {
                if let Some(d) = s.devices.get_mut(device) {
                    d.photo_busy = false;
                    d.photo_again = false;
                }
            });
        }
        NodeEvent::Capabilities(matrix) if watched == Some(matrix.device) => {
            refresh_photo(matrix.device, false);
        }
        NodeEvent::PhotoAdded { device, photo } if watched == Some(*device) || shelf_active => {
            let thumb_url = crate::photos::write_thumb(*device, &photo.id, &photo.thumb)
                .or_else(|| {
                    let p = crate::photos::thumb_path(*device, &photo.id);
                    p.exists().then_some(p)
                })
                .map(|p| crate::icons::file_url(&p))
                .unwrap_or_default();
            home_store(|s| {
                let entry = s.devices.entry(*device).or_default();
                entry.photo_loaded = true;
                entry.photo_id.clone_from(&photo.id);
                entry.photo_name.clone_from(&photo.name);
                entry.photo_date = photo.taken;
                entry.photo_thumb = thumb_url;
                entry.photo_is_screenshot = photo.screenshot;
            });
            super::clipboard_overlays::refresh_shelf_items();
        }
        NodeEvent::PhotosChanged { device } if watched == Some(*device) || shelf_active => {
            refresh_photo(*device, true);
        }
        NodeEvent::DeviceRemoved(device) => {
            home_store(|s| {
                s.devices.remove(device);
                if s.watched == Some(*device) {
                    s.watched = None;
                }
            });
        }
        _ => {}
    }
}

/// Fetches the phone's latest photo when it isn't known yet, or when it
/// `changed`.
pub(super) fn refresh_photo(device: DeviceId, changed: bool) {
    let (online, photos_avail) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let avail = s.matrices.get(&device).and_then(|m| m.state("files.recent_photos"))
            == Some(FeatureState::Available);
        (online, avail)
    });
    if !online || !photos_avail {
        return;
    }
    if home_store(|s| s.devices.entry(device).or_default().ask(changed)) {
        spawn_home_photo_fetch(device);
    }
}

impl PhotoSummary {
    /// Whether to ask the phone now. A change while it's being asked is
    /// remembered: the answer on its way may be from before it.
    fn ask(&mut self, changed: bool) -> bool {
        if self.photo_busy {
            self.photo_again |= changed;
            return false;
        }
        self.photo_busy = changed || !self.photo_loaded;
        self.photo_busy
    }

    /// The phone answered, or couldn't. Whether to ask once more.
    fn answered(&mut self) -> bool {
        self.photo_busy = false;
        std::mem::take(&mut self.photo_again)
    }
}

fn spawn_home_photo_fetch(device: DeviceId) {
    let node = core_host::node();
    core_host::spawn(async move {
        let changed = match &node {
            Some(node) => fetch_latest_photo(node, device).await,
            None => false,
        };
        let again = home_store(|s| s.devices.get_mut(&device).is_some_and(PhotoSummary::answered));
        if changed {
            super::clipboard_overlays::refresh_shelf_items();
        }
        if again {
            refresh_photo(device, true);
        }
    });
}

/// Asks the phone for its latest photo and keeps it; false if it didn't answer.
async fn fetch_latest_photo(node: &nectarlink_core::Node, device: DeviceId) -> bool {
    let Ok(items) = crate::photos::list(node, device, None, None, 1).await else { return false };
    let Some(item) = items.into_iter().next() else {
        home_store(|s| {
            let d = s.devices.entry(device).or_default();
            d.photo_loaded = true;
            d.photo_id.clear();
            d.photo_name.clear();
            d.photo_date = 0;
            d.photo_thumb.clear();
        });
        return true;
    };
    let mut disk_path = crate::photos::thumb_path(device, &item.id);
    if !disk_path.exists()
        && let Ok(thumbs) = node.photo_thumbs(device, vec![item.id.clone()]).await
        && let Some(first) = thumbs.into_iter().next()
        && let Some(saved) = crate::photos::write_thumb(device, &first.id, &first.data)
    {
        disk_path = saved;
    }
    let thumb_url = if disk_path.exists() { crate::icons::file_url(&disk_path) } else { String::new() };
    let lower_name = item.name.to_ascii_lowercase();
    let is_screenshot = lower_name.contains("screenshot")
        || item.album.as_deref().is_some_and(|a| a.to_ascii_lowercase().contains("screenshot"));
    home_store(|s| {
        let d = s.devices.entry(device).or_default();
        d.photo_loaded = true;
        d.photo_id = item.id;
        d.photo_name = item.name;
        d.photo_date = item.date;
        d.photo_thumb = thumb_url;
        d.photo_is_screenshot = is_screenshot;
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::parse;

    // A HomeDiscovery QML makes after badges.rs sent the badges starts with
    // them: show_badges keeps the last ones.
    #[test]
    fn the_last_badges_wait_for_home_discovery() {
        show_badges(2, 1, 4, r#"{"a":3}"#);
        let kept = BADGES.lock().unwrap().clone();
        assert_eq!(
            kept,
            Some(Badges { texts: 2, missed: 1, notifications: 4, devices: r#"{"a":3}"#.to_owned() })
        );
    }

    #[test]
    fn a_photo_taken_while_the_phone_is_asked_is_asked_for_once_more() {
        let mut photo = PhotoSummary::default();
        assert!(photo.ask(false), "not known yet");
        assert!(!photo.ask(false), "already on its way");
        assert!(!photo.answered());
        photo.photo_loaded = true;
        assert!(!photo.ask(false), "known");
        assert!(photo.ask(true));
        assert!(!photo.ask(true), "changed again meanwhile");
        assert!(photo.answered(), "so it's asked once more");
        assert!(photo.ask(true));
        assert!(!photo.answered());
    }

    // Home's LocalSend card reads HomeDiscovery.localsendPeersJson.
    #[test]
    fn localsend_peers_keep_the_shape_qml_reads() {
        let id = DeviceId([0x5C; 32]);
        let peer = |device_model: Option<&str>| nectarlink_core::LocalSendPeer {
            id,
            alias: "Nice Mango".into(),
            device_model: device_model.map(Into::into),
            device_type: "mobile".into(),
            fingerprint: "ab12".into(),
            ip: "192.168.1.20".into(),
            port: 53317,
            protocol: "https".into(),
        };
        assert_eq!(
            parse(&localsend_peers_json(vec![peer(Some("Pixel 9")), peer(None)])),
            serde_json::json!([
                {
                    "id": id.to_string(),
                    "alias": "Nice Mango",
                    "deviceModel": "Pixel 9",
                    "deviceType": "mobile",
                    "fingerprint": "ab12",
                    "ip": "192.168.1.20",
                    "port": 53317,
                    "protocol": "https",
                },
                {
                    "id": id.to_string(),
                    "alias": "Nice Mango",
                    "deviceModel": "",
                    "deviceType": "mobile",
                    "fingerprint": "ab12",
                    "ip": "192.168.1.20",
                    "port": 53317,
                    "protocol": "https",
                },
            ])
        );
        assert_eq!(localsend_peers_json(Vec::new()), "[]");
    }
}
