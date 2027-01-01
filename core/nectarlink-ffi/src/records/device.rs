// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DeviceKind {
    Phone,
    Tablet,
    Desktop,
    Laptop,
    /// A computer without a screen running `nectarlink daemon` (#731).
    Server,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct ScreenRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct ScreenCorners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ScreenShape {
    #[uniffi(default = 1)]
    pub v: u32,
    pub aspect: f32,
    #[uniffi(default = None)]
    pub corners: Option<ScreenCorners>,
    #[uniffi(default = [])]
    pub cutouts: Vec<ScreenRect>,
    #[uniffi(default = None)]
    pub cutout_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DeviceInfo {
    pub name: String,
    pub kind: DeviceKind,
    /// "android", "windows" or "macos".
    pub os: String,
    pub os_version: String,
    pub model: Option<String>,
    /// ARGB seed color for Material You sync.
    pub accent: Option<u32>,
    #[uniffi(default = None)]
    pub screen: Option<ScreenShape>,
    /// For this device: the install's secret from [`install_id_from`], which the core
    /// never sends (each peer gets its own install ID from it once paired). For a
    /// peer: the install ID it gave this device, so a re-paired one replaces its old
    /// entry.
    #[uniffi(default = None)]
    pub install_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PowerLevel {
    Basic,
    Assist,
    Elevated,
    /// Desktops.
    NotApplicable,
}

/// What this phone answers a PC's probe through adb.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AdbProbeAnswer {
    /// This phone's device ID.
    pub phone: String,
    /// Its signature on the PC's ID and the nonce, as lowercase hex.
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Battery {
    /// 0-100.
    pub level: u8,
    pub charging: bool,
    /// "ac", "usb" or "wireless".
    pub plugged: Option<String>,
    /// Estimated minutes until full when charging, if known.
    #[uniffi(default = None)]
    pub full_in: Option<u16>,
    /// Cellular signal bars (0-4), if known.
    #[uniffi(default = None)]
    pub cell_bars: Option<u8>,
    /// Cellular network type ("5G", "LTE", "4G", "3G", "2G"), if known.
    #[uniffi(default = None)]
    pub cell_type: Option<String>,
    /// Wi-Fi signal bars (0-4), if known.
    #[uniffi(default = None)]
    pub wifi_bars: Option<u8>,
    /// The phone's upper charging limit, for its PCs to alert at (#1219):
    /// set only while the phone's limit alerts are on and shared with PCs.
    #[uniffi(default = None)]
    pub unplug_at: Option<u8>,
    /// The phone's lower charging limit, likewise.
    #[uniffi(default = None)]
    pub plug_in_at: Option<u8>,
    /// The phone's battery saver is on.
    #[uniffi(default = false)]
    pub saver: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Link {
    /// `last_seen` is in Unix seconds.
    Offline {
        last_seen: Option<i64>,
    },
    Connecting,
    Online {
        relayed: bool,
        #[uniffi(default = false)]
        usb: bool,
        /// Over Bluetooth: only light messages go over it.
        #[uniffi(default = false)]
        bluetooth: bool,
        /// Over the USB cable through the phone's USB tethering, not adb (#726).
        #[uniffi(default = false)]
        usb_network: bool,
        rtt_ms: u32,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PairedDevice {
    /// The device ID (z-base-32).
    pub id: String,
    pub info: DeviceInfo,
    /// Unix seconds.
    pub paired_at: i64,
    pub link: Link,
    /// Whether this phone has stored Wake-on-LAN addresses for this PC.
    pub can_wake: bool,
    /// Whether this device reconnects to it by itself (`set_reconnect`).
    pub reconnect: bool,
    /// Whether it's reached over nothing but Bluetooth (`set_bluetooth_only`).
    #[uniffi(default = false)]
    pub bluetooth_only: bool,
    /// Whether that's on over there though not here: it turned this device away.
    #[uniffi(default = false)]
    pub bluetooth_only_there: bool,
    /// Whether it can be turned on now: this phone listens for Bluetooth links and the PC
    /// opens them.
    #[uniffi(default = false)]
    pub can_be_bluetooth_only: bool,
    /// Whether it removed this device over there. Nothing dials it until it's paired again.
    #[uniffi(default = false)]
    pub removed_by_peer: bool,
    /// iPhone: its NectarLink is too old for a phone that sleeps, so this one doesn't
    /// reconnect to it until it's updated. `set_reconnect(id, true)` checks once.
    #[uniffi(default = false)]
    pub too_old: bool,
}

/// A device paired again after a reinstall gave it a new ID.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReplacedDevice {
    pub old_id: String,
    /// The ID it has now.
    pub new_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DiscoveredDevice {
    pub id: String,
    pub name: Option<String>,
}

/// What a visit to a PC that rang found (`NectarlinkNode::visit`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Visit {
    /// Texts, links and files that came with it.
    pub received: u32,
    /// Files that still wait for the app to be opened, and their size together.
    pub files: u32,
    pub bytes: u64,
    /// The names of the first of them.
    pub names: Vec<String>,
    /// The PC's user looks for this iPhone.
    pub ring: bool,
    /// The PC's lock screen waits for this iPhone.
    pub unlock: bool,
}

/// An entry for the system to announce with Bonjour
/// (`NectarlinkNode::bonjour_announcement`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BonjourAnnouncement {
    /// The service type, `_nectarlink._udp`.
    pub service: String,
    /// The entry's name, as it is.
    pub instance: String,
    pub port: u16,
    /// The TXT record: one `key=value` string each.
    pub txt: Vec<String>,
}

/// A LocalSend device discovered on the local network (`docs/protocol/v0.md`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LocalSendPeer {
    pub id: String,
    pub alias: String,
    pub device_model: Option<String>,
    pub device_type: String,
    pub fingerprint: String,
    pub ip: String,
    pub port: u16,
    pub protocol: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PairingFailure {
    Rejected,
    Declined,
    /// Cancelled on the other device, or its pairing screen closed.
    Cancelled,
    Expired,
    Unreachable,
    /// Reached, but not on its pairing screen.
    NotPairing,
    /// iPhone: its NectarLink is too old for a phone that sleeps. Nothing was stored.
    TooOld,
    Other {
        message: String,
    },
}

/// Why the other device couldn't be reached to pair, as far as can be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PairingUnreached {
    /// This phone is on no network the other device could be on.
    NoNetwork,
    /// The other device is on another network.
    OtherNetwork,
    /// It was heard on this network, but its firewall keeps this phone out.
    ShutOut,
    /// Same network, but nothing came back.
    NoAnswer,
}

/// What unlocks a feature (see docs/architecture/capabilities.md).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Upgrade {
    /// "raisePower", "grantPermission", "enableAddon", "enablePath",
    /// "enableToggle", "updateApp" or "setUpBluetooth".
    pub action: String,
    /// E.g. "elevated", "notification_access", "clipboard", "phone".
    pub target: String,
    /// Roughly how long it takes; 0 for instant.
    pub minutes: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FeatureStatus {
    Available,
    Partial {
        limit: String,
        upgrade: Option<Upgrade>,
    },
    Locked {
        upgrade: Upgrade,
    },
    /// `reason`: "deviceKinds", "android:<release>", "windows:<build>",
    /// "notOnThisDevice", "harmonyos" or "headless".
    Unsupported {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Feature {
    pub id: String,
    pub status: FeatureStatus,
}

/// How a PC's Bluetooth bridge to this iPhone stands: what it takes from the
/// iPhone with no app open. Each part is "off" (not set up), "setup" (nothing
/// came yet), "blocked" (the user has to allow it or pair again) or "on".
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BridgeState {
    /// Notifications and calls.
    pub notifications: String,
    pub media: String,
    pub battery: String,
}

/// How near counts for proximity awareness (#862).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ProximityLevel {
    /// "In the same room": the PC's beacon heard strongly enough.
    Room,
    /// "On the same network": no Bluetooth needed.
    Network,
    /// "At the desk": the strength "Measure where I sit" measured.
    Desk,
}

impl From<core::ProximityLevel> for ProximityLevel {
    fn from(level: core::ProximityLevel) -> Self {
        match level {
            core::ProximityLevel::Room => ProximityLevel::Room,
            core::ProximityLevel::Network => ProximityLevel::Network,
            core::ProximityLevel::Desk => ProximityLevel::Desk,
        }
    }
}

impl From<ProximityLevel> for core::ProximityLevel {
    fn from(level: ProximityLevel) -> Self {
        match level {
            ProximityLevel::Room => core::ProximityLevel::Room,
            ProximityLevel::Network => core::ProximityLevel::Network,
            ProximityLevel::Desk => core::ProximityLevel::Desk,
        }
    }
}

/// Whether this phone can listen for its PCs' beacons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ProximityRadio {
    On,
    Off,
    /// Nearby devices isn't allowed, or Android is older than 12.
    NoPermission,
}

/// What this phone limits while it's away from one PC, and how near counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ProximitySettings {
    /// "Hide notifications while I'm away".
    pub notify: bool,
    /// "Mirroring and control only while I'm near".
    pub control: bool,
    /// "Clipboard sync only while I'm near".
    pub clipboard: bool,
    pub level: ProximityLevel,
    /// "At the desk": the level "Measure where I sit" set, in dBm.
    pub desk_enter: Option<i16>,
}

impl From<core::ProximitySettings> for ProximitySettings {
    fn from(s: core::ProximitySettings) -> Self {
        Self {
            notify: s.notify,
            control: s.control,
            clipboard: s.clipboard,
            level: s.level.into(),
            desk_enter: s.desk_enter,
        }
    }
}

impl From<ProximitySettings> for core::ProximitySettings {
    fn from(s: ProximitySettings) -> Self {
        Self {
            notify: s.notify,
            control: s.control,
            clipboard: s.clipboard,
            level: s.level.into(),
            desk_enter: s.desk_enter,
        }
    }
}

/// This phone's verdict for one PC (or, on a PC, what a phone said).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProximityView {
    /// `"near"`, `"away"` or `"unknown"` ("can't tell").
    pub state: String,
    /// `"usb"`, `"ble"`, `"network"`, `"relay"`, `"not_heard"`, `"far"`,
    /// `"bt_off"`, `"no_permission"`, `"pc_no_beacon"` or `"override"`.
    pub reason: Option<String>,
    pub level: ProximityLevel,
    pub notify: bool,
    pub control: bool,
    pub clipboard: bool,
    /// Unix milliseconds "I'm at <PC>" lasts until, while it does.
    pub override_until_ms: Option<u64>,
    /// The smoothed reading of the PC's beacon while listening, in dBm.
    pub rssi_dbm: Option<i16>,
    /// What the PC said about its beacon: `"ready"`, `"broadcasting"`,
    /// `"no_adapter"`, `"bt_off"` or `"cant_advertise"`.
    pub pc_beacon: Option<String>,
    /// Whether this phone listens for that PC's beacon now.
    pub scanning: bool,
    /// Whether that PC's notifications are held for this phone being away.
    pub notifications_held: bool,
}

impl From<core::ProximityView> for ProximityView {
    fn from(v: core::ProximityView) -> Self {
        Self {
            notifications_held: v.notifications_held(),
            state: v.state.as_str().to_owned(),
            reason: v.reason.map(|r| r.as_str().to_owned()),
            level: v.level.into(),
            notify: v.gates.notify,
            control: v.gates.control,
            clipboard: v.gates.clipboard,
            override_until_ms: v.override_until_ms,
            rssi_dbm: v.rssi_dbm,
            pc_beacon: v.pc_beacon.map(|b| b.as_str().to_owned()),
            scanning: v.scanning,
        }
    }
}

/// A PC whose beacon this phone should listen for, and what to filter on.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProximityScanTarget {
    pub pc_id: String,
    /// Manufacturer data for company `0xFFFF`, 13 bytes each.
    pub frames: Vec<Vec<u8>>,
    /// Service UUIDs (`xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx`), for a PC that
    /// broadcasts that form (macOS).
    pub uuids: Vec<String>,
}

/// This phone's quick settings state (docs/protocol/toggles.md).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneToggles {
    pub dnd: bool,
    /// `"ring"`, `"vibrate"` or `"silent"`.
    pub ringer: String,
    /// `None` when the phone has no camera flash.
    pub flashlight: Option<bool>,
    /// Media volume, `0..=100`.
    pub volume: u8,
    /// Screen brightness, `0..=100`.
    pub brightness: u8,
    pub wifi: bool,
    pub bluetooth: bool,
    /// Location is on (#746); `None` when it can't be read.
    pub location: Option<bool>,
    /// Ring volume, `0..=100` (#1447); `None` when it can't be read, like the ones below.
    pub ring_volume: Option<u8>,
    /// Notification volume, `0..=100`.
    pub notification_volume: Option<u8>,
    /// Alarm volume, `0..=100`.
    pub alarm_volume: Option<u8>,
    /// Automatic brightness is on; `None` on a phone without it.
    pub auto_brightness: Option<bool>,
}

impl From<core::PhoneToggles> for PhoneToggles {
    fn from(t: core::PhoneToggles) -> Self {
        PhoneToggles {
            dnd: t.dnd,
            ringer: t.ringer,
            flashlight: t.flashlight,
            volume: t.volume,
            brightness: t.brightness,
            wifi: t.wifi,
            bluetooth: t.bluetooth,
            location: t.location,
            ring_volume: t.ring_volume,
            notification_volume: t.notification_volume,
            alarm_volume: t.alarm_volume,
            auto_brightness: t.auto_brightness,
        }
    }
}

impl From<PhoneToggles> for core::PhoneToggles {
    fn from(t: PhoneToggles) -> Self {
        core::PhoneToggles {
            dnd: t.dnd,
            ringer: t.ringer,
            flashlight: t.flashlight,
            volume: t.volume,
            brightness: t.brightness,
            wifi: t.wifi,
            bluetooth: t.bluetooth,
            location: t.location,
            ring_volume: t.ring_volume,
            notification_volume: t.notification_volume,
            alarm_volume: t.alarm_volume,
            auto_brightness: t.auto_brightness,
        }
    }
}

/// The value to set for a phone quick setting (`phone.toggle.set`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PhoneToggleValue {
    Bool { on: bool },
    Level { level: u8 },
    Mode { mode: String },
}

/// The phone's screen as the pointer the PC's mouse moves sees it, and how
/// far one count moves it (the answer to `pointer_enter`).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct PointerScreen {
    pub width: u32,
    pub height: u32,
    /// Pixels per count.
    pub scale: f32,
}

/// The answer to `pointer_enter`.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum PointerEntry {
    Entered {
        screen: PointerScreen,
    },
    /// The phone asks before it shares its screen, and doesn't share it with that PC now.
    AsksFirst,
    /// No pointer can be shown now (no Elevated).
    Unable,
}

/// Where the pointer the PC's mouse moves is, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct PointerPosition {
    pub x: f32,
    pub y: f32,
}

/// An app a PC can open in a window (docs/protocol/mirror.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneApp {
    /// Package name.
    pub pkg: String,
    pub label: String,
    /// A small PNG icon (at most 8 KiB).
    pub icon: Option<Vec<u8>>,
    /// The revision of this app's sharper icon (1 to 32 lowercase hex digits):
    /// it changes when the icon does.
    #[uniffi(default = None)]
    pub icon_rev: Option<String>,
    /// Android user profile owning this app (`None` for the main user `0`).
    pub user_id: Option<u32>,
    /// Secondary profile kind (`"work"` or `"clone"`), or `None` for the main user.
    pub profile_kind: Option<String>,
    /// Turned off on the phone (main user only): listed only when the PC
    /// asked for these, to turn them on again (#762).
    #[uniffi(default = false)]
    pub off: bool,
    /// Came with the phone (a system app): only in [`Platform::all_phone_apps`].
    #[uniffi(default = false)]
    pub system: bool,
    /// Removed for the phone's user, still known to it (a preinstalled app,
    /// or one uninstalled with its data kept): only in
    /// [`Platform::all_phone_apps`].
    #[uniffi(default = false)]
    pub removed: bool,
    /// Has no icon on the home screen: only in [`Platform::all_phone_apps`].
    #[uniffi(default = false)]
    pub no_launcher: bool,
}

impl std::fmt::Debug for PhoneApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneApp")
            .field("pkg", &self.pkg)
            .field("user_id", &self.user_id)
            .field("profile_kind", &self.profile_kind)
            .field("off", &self.off)
            .field("system", &self.system)
            .field("removed", &self.removed)
            .field("no_launcher", &self.no_launcher)
            .finish_non_exhaustive()
    }
}

/// One app whose sharper icon a PC asks for (`mirror.apps.icons`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppIconKey {
    /// Package name.
    pub pkg: String,
    /// As [`PhoneApp::user_id`].
    pub user_id: Option<u32>,
}

/// One app's sharper icon.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PhoneAppIcon {
    pub pkg: String,
    /// As [`PhoneApp::user_id`].
    pub user_id: Option<u32>,
    /// The icon's revision, as [`PhoneApp::icon_rev`].
    pub rev: Option<String>,
    /// A PNG, at most 96 px a side and 48 KiB; `None` when there's none to send.
    pub png: Option<Vec<u8>>,
}

impl std::fmt::Debug for PhoneAppIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneAppIcon")
            .field("pkg", &self.pkg)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

/// How a PC's request for one of the phone's apps went
/// (`app_manage_requested`, #762).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppManageResult {
    /// Done, and checked.
    Done,
    /// The phone's "Manage apps from this PC" switch is off for that PC.
    SwitchOff,
    /// The phone never does that to this app.
    Protected,
    /// Not on this phone, or not on its Android.
    Unsupported,
    /// It tried and it didn't work.
    Failed,
}

/// A PC window that can be viewed on the phone.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PcWindow {
    pub id: String,
    pub title: String,
    pub preview: Vec<u8>,
}

/// One of a PC's screens, for picking the one to view (`mirror.displays`, #442).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PcDisplay {
    /// What `start_pc_mirror`'s `display` takes.
    pub id: u32,
    pub width: u32,
    pub height: u32,
    /// The PC's main screen.
    pub primary: bool,
    pub preview: Vec<u8>,
    /// What to call it: the number the PC's own display settings show, or its
    /// place in the list from a PC that doesn't say.
    pub number: u32,
    /// The monitor's name, when the PC says it.
    pub name: Option<String>,
}
