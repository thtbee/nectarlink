// SPDX-License-Identifier: MPL-2.0
//! The capability matrix (docs/architecture/capabilities.md): for every
//! feature and paired device, whether the feature is available, partly
//! available, locked behind something the user can do, or unsupported.
//!
//! Requirements name the **phone** and the **desktop**, never "local" and
//! "peer", so both apps compute the same matrix for a pair and can never
//! disagree about what works. Everything here is pure; [`crate::Node`]
//! gathers the inputs and emits the result.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nectarlink_protocol::{
    DeviceId, capabilities as cap,
    messages::{BridgePart, BridgeState, DeviceInfo, DeviceKind, PowerLevel, platform::ASSIST_BLOCKED},
};

use crate::events::ConnectionPath;

/// The [`UpgradeAction::EnableAddon`] for a PC that lacks what it takes to show its screen: on
/// Linux with Wayland, GStreamer's PipeWire plugin.
pub const PC_SCREEN: &str = "pc_screen";

/// Which device of a pair a requirement is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Phone,
    Desktop,
}

/// An Android runtime permission (or special access) a feature needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    NotificationAccess,
    DoNotDisturb,
    WriteSettings,
    Sms,
    Phone,
    Contacts,
    Photos,
    Storage,
    Camera,
    Microphone,
}

impl Permission {
    pub const fn as_str(self) -> &'static str {
        match self {
            Permission::NotificationAccess => "notification_access",
            Permission::DoNotDisturb => "dnd_access",
            Permission::WriteSettings => "write_settings",
            Permission::Sms => "sms",
            Permission::Phone => "phone",
            Permission::Contacts => "contacts",
            Permission::Photos => "photos",
            Permission::Storage => "storage",
            Permission::Camera => "camera",
            Permission::Microphone => "microphone",
        }
    }
}

/// How a missing capability can be obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    /// The phone offers it from this power level on.
    Power(PowerLevel),
    /// The phone offers it once this permission is granted.
    Permission(Permission),
    /// The desktop offers it once this add-on is installed.
    Addon(&'static str),
    /// Every current app version offers it, so the device's app is too old.
    UpdateApp,
}

/// One condition a feature depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    /// The device in `role` announces capability `id` (protocol §6).
    Cap { role: Role, id: &'static str, unlock: Unlock },
    /// The other device of the pair announces capability `id` (for pairs of
    /// Android devices, where both are phones).
    Peer { id: &'static str, unlock: Unlock },
    /// This device announces capability `id`.
    Here { id: &'static str, unlock: Unlock },
    /// The phone runs at this power level or higher.
    PowerAtLeast(PowerLevel),
    /// The phone runs this Android release or newer.
    AndroidAtLeast(u32),
    /// The desktop runs this Windows build or newer.
    WindowsBuildAtLeast(u32),
    /// This connection path is enabled (e.g. Away mode for relays).
    Path(ConnectionPath),
    /// The user allows this for the device (see [`DEVICE_TOGGLES`]).
    DeviceToggle(&'static str),
    /// The phone's own switch of that name for the desktop: on the phone it
    /// is checked like [`Requirement::DeviceToggle`]; on the desktop it is
    /// what the phone last announced (`hello.update.allows`), and met while
    /// that's unknown (a phone app before 0.1.7). Put it before the matching
    /// `DeviceToggle`: while the phone hasn't allowed it, the PC's switch
    /// stays greyed, whether it's on or off.
    PhoneAllows(&'static str),
}

/// A weaker set of requirements that still gives a useful, limited feature.
#[derive(Debug, Clone, Copy)]
pub struct PartialDef {
    pub requires: &'static [Requirement],
    /// Translation key describing the limitation, e.g. `clipboard.limit.manual`.
    pub limit: &'static str,
}

/// UI grouping of features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FeatureGroup {
    Device,
    Notifications,
    Messages,
    Calls,
    Clipboard,
    Files,
    Mirroring,
    Media,
    Camera,
    Input,
    Remote,
}

/// A feature, declared once and shared by both apps.
#[derive(Debug, Clone, Copy)]
pub struct FeatureDef {
    /// Stable ID, e.g. `clipboard.auto_phone_to_pc`.
    pub id: &'static str,
    pub group: FeatureGroup,
    /// Every requirement must hold for the feature to be available.
    pub requires: &'static [Requirement],
    pub partial: Option<PartialDef>,
}

/// What the user can do to unlock a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeAction {
    /// Open "Choose your power" at this level.
    RaisePower(PowerLevel),
    /// Ask for a permission on the phone.
    GrantPermission(Permission),
    /// Install a desktop add-on (e.g. the virtual camera).
    EnableAddon(&'static str),
    /// Turn on a connection path (e.g. Away mode).
    EnablePath(ConnectionPath),
    /// Allow something for this device.
    EnableDeviceToggle(&'static str),
    /// The phone has to allow something for this desktop, on the phone.
    AllowOnPhone(&'static str),
    /// Update the app on that device.
    UpdateApp(Role),
    /// Set the iPhone up on this PC over Bluetooth: what it gives comes that
    /// way, with no app open.
    SetUpBluetooth,
}

impl UpgradeAction {
    /// A stable `(action, target)` pair for UIs and bindings, e.g.
    /// `("raisePower", "elevated")` or `("enableToggle", "clipboard")`.
    pub fn describe(self) -> (&'static str, String) {
        match self {
            UpgradeAction::RaisePower(level) => (
                "raisePower",
                match level {
                    PowerLevel::Assist => "assist",
                    PowerLevel::Elevated => "elevated",
                    _ => "basic",
                }
                .into(),
            ),
            UpgradeAction::GrantPermission(p) => ("grantPermission", p.as_str().into()),
            UpgradeAction::EnableAddon(addon) => ("enableAddon", addon.into()),
            UpgradeAction::EnablePath(ConnectionPath::Relay) => ("enablePath", "relay".into()),
            UpgradeAction::EnablePath(ConnectionPath::Lan) => ("enablePath", "lan".into()),
            UpgradeAction::EnablePath(ConnectionPath::Usb) => ("enablePath", "usb".into()),
            UpgradeAction::EnablePath(ConnectionPath::Bluetooth) => ("enablePath", "bluetooth".into()),
            UpgradeAction::EnablePath(ConnectionPath::UsbNetwork) => ("enablePath", "usbnet".into()),
            UpgradeAction::EnableDeviceToggle(toggle) => ("enableToggle", toggle.into()),
            UpgradeAction::AllowOnPhone(toggle) => ("allowOnPhone", toggle.into()),
            UpgradeAction::UpdateApp(Role::Phone) => ("updateApp", "phone".into()),
            UpgradeAction::UpdateApp(Role::Desktop) => ("updateApp", "desktop".into()),
            UpgradeAction::SetUpBluetooth => ("setUpBluetooth", String::new()),
        }
    }
}

/// Roughly how long an upgrade takes, so the UI can say "~2 min".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effort {
    Instant,
    Minutes(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upgrade {
    pub action: UpgradeAction,
    pub effort: Effort,
}

impl Upgrade {
    fn new(action: UpgradeAction) -> Self {
        let effort = match action {
            UpgradeAction::RaisePower(PowerLevel::Elevated) => Effort::Minutes(2),
            UpgradeAction::RaisePower(_) => Effort::Minutes(1),
            UpgradeAction::EnableAddon(_) => Effort::Minutes(1),
            UpgradeAction::UpdateApp(_) => Effort::Minutes(2),
            UpgradeAction::SetUpBluetooth => Effort::Minutes(5),
            UpgradeAction::GrantPermission(_)
            | UpgradeAction::EnablePath(_)
            | UpgradeAction::EnableDeviceToggle(_)
            | UpgradeAction::AllowOnPhone(_) => Effort::Instant,
        };
        Upgrade { action, effort }
    }
}

/// Why a feature can't work on this pair. Explained, not actionable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedReason {
    /// Features need one phone and one desktop.
    DeviceKinds,
    AndroidTooOld {
        needs: u32,
    },
    WindowsTooOld {
        needs_build: u32,
    },
    /// The phone has the needed power level but still doesn't offer the
    /// capability (hardware or OEM limitation).
    NotOnThisDevice,
    /// The phone runs on HarmonyOS 5 or later, which doesn't let Android apps
    /// control its screen: it announces `input.assist_blocked` (#541).
    HarmonyOs,
    /// The PC is a server without a screen (`nectarlink daemon`, #731): it
    /// only does what it offers, and nothing installs the rest.
    Headless,
    /// The phone is an iPhone (or iPad), and iOS lets no app do this.
    NotOnIphone,
    /// The phone is an iPhone (or iPad), and its app doesn't do this yet.
    /// There's no newer app to offer.
    NotYetOnIphone,
}

impl UnsupportedReason {
    /// A stable key for UIs and bindings: `deviceKinds`, `android:<release>`,
    /// `windows:<build>`, `notOnThisDevice`, `harmonyos`, `headless`, `iphone`
    /// (never) or `iphoneLater` (not yet).
    pub fn describe(self) -> String {
        match self {
            UnsupportedReason::DeviceKinds => "deviceKinds".into(),
            UnsupportedReason::AndroidTooOld { needs } => format!("android:{needs}"),
            UnsupportedReason::WindowsTooOld { needs_build } => format!("windows:{needs_build}"),
            UnsupportedReason::NotOnThisDevice => "notOnThisDevice".into(),
            UnsupportedReason::HarmonyOs => "harmonyos".into(),
            UnsupportedReason::Headless => "headless".into(),
            UnsupportedReason::NotOnIphone => "iphone".into(),
            UnsupportedReason::NotYetOnIphone => "iphoneLater".into(),
        }
    }
}

impl Effort {
    /// Whole minutes (0 for instant).
    pub fn minutes(self) -> u8 {
        match self {
            Effort::Instant => 0,
            Effort::Minutes(m) => m,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureState {
    Available,
    /// Works, with a limitation shown inline, and how to remove it if possible.
    Partial {
        limit: &'static str,
        upgrade: Option<Upgrade>,
    },
    /// Doesn't work yet, but the user can unlock it.
    Locked {
        upgrade: Upgrade,
    },
    Unsupported {
        reason: UnsupportedReason,
    },
}

/// Every feature's state for one paired device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityMatrix {
    pub device: DeviceId,
    pub features: BTreeMap<&'static str, FeatureState>,
}

impl CapabilityMatrix {
    pub fn state(&self, feature: &str) -> Option<FeatureState> {
        self.features.get(feature).copied()
    }
}

/// What the matrix knows about one device of the pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFacts {
    pub kind: DeviceKind,
    pub os: String,
    pub os_ver: String,
    pub caps: BTreeSet<String>,
    pub power: PowerLevel,
    /// On an iPhone: how the PC's Bluetooth bridge to it stands.
    pub bridge: BridgeState,
}

impl DeviceFacts {
    pub fn new(info: &DeviceInfo, caps: BTreeSet<String>, power: PowerLevel) -> Self {
        DeviceFacts {
            kind: info.kind,
            os: info.os.clone(),
            os_ver: info.os_ver.clone(),
            caps,
            power,
            bridge: BridgeState::default(),
        }
    }

    /// Creates baseline [`DeviceFacts`] for a desktop or phone OS.
    pub fn for_os(os: &str) -> Self {
        let (kind, power) = match os {
            "android" => (DeviceKind::Phone, PowerLevel::Basic),
            iphone::OS => (DeviceKind::Phone, PowerLevel::NotApplicable),
            _ => (DeviceKind::Desktop, PowerLevel::NotApplicable),
        };
        DeviceFacts {
            kind,
            os: os.to_owned(),
            os_ver: String::new(),
            caps: BTreeSet::new(),
            power,
            bridge: BridgeState::default(),
        }
    }

    fn role(&self) -> Option<Role> {
        role_from(self.kind, &self.os)
    }

    /// A server without a screen (#731): what it doesn't offer, it never will.
    fn headless(&self) -> bool {
        self.kind == DeviceKind::Server
    }

    /// An iPhone or iPad.
    fn iphone(&self) -> bool {
        self.os == iphone::OS
    }

    /// The Android release (`"16"` → 16), if this is an Android device.
    fn android_release(&self) -> Option<u32> {
        (self.os == "android").then(|| leading_number(&self.os_ver)).flatten()
    }

    /// The Windows build (`"10.0.26200"` → 26200), if this is a Windows device.
    fn windows_build(&self) -> Option<u32> {
        (self.os == "windows").then(|| self.os_ver.split('.').nth(2).and_then(leading_number)).flatten()
    }
}

/// Which role a device plays in a pair, from its kind (or OS when the kind
/// is unknown to this version).
pub(crate) fn role_of(info: &DeviceInfo) -> Option<Role> {
    role_from(info.kind, &info.os)
}

fn role_from(kind: DeviceKind, os: &str) -> Option<Role> {
    match kind {
        DeviceKind::Phone | DeviceKind::Tablet => Some(Role::Phone),
        DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Server => Some(Role::Desktop),
        DeviceKind::Unknown => match os {
            "android" | iphone::OS => Some(Role::Phone),
            "windows" | "macos" | "linux" => Some(Role::Desktop),
            _ => None,
        },
    }
}

fn leading_number(s: &str) -> Option<u32> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s[..end].parse().ok()
}

/// Most capabilities a device may announce; extra ones are ignored.
const MAX_CAPABILITIES: usize = 256;
const MAX_CAPABILITY_LEN: usize = 64;

/// Keeps the well-formed capability IDs a peer announced (`[a-z0-9._-]`,
/// bounded in length and count), so stored and displayed data stays sane.
pub(crate) fn sanitize_capabilities(caps: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    caps.into_iter()
        .filter(|c| {
            (1..=MAX_CAPABILITY_LEN).contains(&c.len())
                && c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        })
        .take(MAX_CAPABILITIES)
        .collect()
}

/// Per-device permissions the user can switch, with their defaults.
pub const DEVICE_TOGGLES: &[(&str, bool)] = &[
    ("notifications", true),
    ("messages", true),
    ("calls", true),
    // A call's sound on a PC (`call.audio`), with `calls` on too.
    ("call_audio", true),
    ("contacts", true),
    ("clipboard", true),
    // Taking that device's clipboard here, with `clipboard` on too (#453).
    ("clipboard_receive", true),
    ("files", true),
    // Opening the web links that device sends (`link.open`) in this device's browser.
    ("links", true),
    ("media", true),
    ("photos", true),
    ("recordings", true),
    ("toggles", true),
    ("pc_actions", true),
    ("mirroring", true),
    // Another phone or tablet may ask for this one's screen: its user still
    // answers each time, and `mirroring` says nothing about a phone.
    ("phone_screen", true),
    ("webcam", true),
    // The phone asks its user each time a PC wants its microphone.
    ("mic", true),
    // Browsing the phone's storage on a PC is opt-in.
    ("storage", false),
    // Viewing this PC's screen on a phone is opt-in.
    ("pc_mirror", false),
    // Viewing this PC's webcam on a phone is opt-in, apart from its screen.
    ("pc_camera", false),
    // Another PC viewing this PC's screen is opt-in, by a switch of its own:
    // what a phone was allowed (`pc_mirror`) never counts for a PC.
    ("pc_screen", false),
    // Controlling this PC's mouse and keyboard is opt-in.
    ("remote_input", false),
    // Running custom Deck commands on this PC is opt-in.
    ("commands", false),
    // Browsing the PC's files from anywhere is opt-in.
    ("remote_files", false),
    // Looking at this PC's shared folders is opt-in.
    ("pc_folders", false),
    // Unlocking the PC with the phone's fingerprint is opt-in on both sides.
    ("unlock", false),
    // Backing up a phone's texts and call history on a PC is opt-in on both sides (#755).
    ("backup", false),
    // Backing up a phone's contacts on a PC is opt-in on both sides (#1591).
    ("contacts_backup", false),
    // Giving that device one Wi-Fi network, or taking one from it (#1781): each needs a
    // tap on both devices.
    ("wifi_share", true),
];

/// The default for a toggle, or `None` if no such toggle exists.
pub fn toggle_default(toggle: &str) -> Option<bool> {
    DEVICE_TOGGLES.iter().find(|(name, _)| *name == toggle).map(|(_, on)| *on)
}

/// Inputs for one pair.
#[derive(Debug, Clone, Copy)]
pub struct MatrixInputs<'a> {
    pub local: &'a DeviceFacts,
    pub peer: &'a DeviceFacts,
    /// Connection paths that are enabled on this device.
    pub paths: &'a [ConnectionPath],
    /// The user's per-device toggles; missing ones use their default.
    pub toggles: &'a HashMap<String, bool>,
    /// The toggles the peer has on for this device, as it last announced
    /// them (`hello.update.allows`), or `None` while unknown.
    pub peer_allows: Option<&'a BTreeSet<String>>,
}

/// Computes the state of every feature in [`FEATURES`] and
/// [`ANDROID_PAIR_FEATURES`] for one pair: the first for a phone (or
/// tablet) and a PC, the second for two phones; the other list is
/// Unsupported for the pair.
pub fn compute(device: DeviceId, inputs: MatrixInputs<'_>) -> CapabilityMatrix {
    let (local, peer) = (inputs.local, inputs.peer);
    let pc_pair = match (local.role(), peer.role()) {
        (Some(Role::Phone), Some(Role::Desktop)) => Some((local, peer)),
        (Some(Role::Desktop), Some(Role::Phone)) => Some((peer, local)),
        _ => None,
    };
    let phone_pair = local.role() == Some(Role::Phone) && peer.role() == Some(Role::Phone);
    let desktop_pair = local.role() == Some(Role::Desktop) && peer.role() == Some(Role::Desktop);
    let run = |list: &'static [FeatureDef], applies: Option<(&DeviceFacts, &DeviceFacts)>, gated: bool| {
        list.iter()
            .map(|def| {
                let state = match applies {
                    // Showing things on a screen, controlling it, its sound:
                    // a server does none of it, whatever its capabilities.
                    Some((_, desktop))
                        if gated && desktop.headless() && !headless_allows(def.id, desktop) =>
                    {
                        FeatureState::Unsupported { reason: UnsupportedReason::Headless }
                    }
                    Some((phone, desktop)) => {
                        let ctx = Context {
                            feature: def.id,
                            phone,
                            desktop,
                            local,
                            peer,
                            paths: inputs.paths,
                            toggles: inputs.toggles,
                            peer_allows: inputs.peer_allows,
                        };
                        match (bridged(def, &ctx), iphone_blocks(def.id, phone, desktop)) {
                            // What an iPhone gives over Bluetooth, not through its app.
                            (Some(state), _) => state,
                            // What iOS doesn't allow, or its app doesn't do yet:
                            // never something to unlock or update.
                            (None, Some(reason)) => FeatureState::Unsupported { reason },
                            (None, None) => evaluate(def, &ctx),
                        }
                    }
                    None => FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds },
                };
                (def.id, state)
            })
            .collect::<Vec<_>>()
    };
    // In a pair of phones, "phone" requirements are about the other device
    // (and its Android version).
    let mut features = run(FEATURES, pc_pair, true);
    features.extend(run(ANDROID_PAIR_FEATURES, phone_pair.then_some((peer, local)), false));
    features.extend(run(DESKTOP_PAIR_FEATURES, desktop_pair.then_some((peer, local)), false));
    let features = features.into_iter().collect();
    CapabilityMatrix { device, features }
}

/// The phone and PC features that work with a server (#731), each with the
/// capability the server must offer for it beyond the feature's own
/// requirements: ringing and reading the phone, sending it text, links and
/// files, and taking the phone's copies and files.
const HEADLESS_FEATURES: &[(&str, Option<&str>)] = &[
    ("device.find_phone", None),
    ("device.battery", None),
    ("device.links_to_phone", None),
    ("clipboard.pc_to_phone", None),
    ("clipboard.auto_phone_to_pc", Some(cap::CLIP_WRITE)),
    ("files.send", None),
];

/// Whether `feature` works with the server `desktop`.
fn headless_allows(feature: &str, desktop: &DeviceFacts) -> bool {
    HEADLESS_FEATURES
        .iter()
        .any(|(id, needs)| *id == feature && needs.is_none_or(|cap| desktop.caps.contains(cap)))
}

/// Why an iPhone rules `feature` out, whatever else holds. `phone` and
/// `other` are as [`compute`] hands them out: in a pair of phones, the other
/// phone and this one.
fn iphone_blocks(feature: &str, phone: &DeviceFacts, other: &DeviceFacts) -> Option<UnsupportedReason> {
    if other.role() == Some(Role::Phone) {
        return iphone::blocks_pair(feature, other.iphone(), phone.iphone());
    }
    phone.iphone().then(|| iphone::blocks(feature, |cap| phone.caps.contains(cap))).flatten()
}

/// The state of a feature an iPhone gives over Bluetooth ("An iPhone's
/// notifications" in docs/protocol/bluetooth.md); `None` when it isn't one, or
/// this PC has no such bridge.
fn bridged(def: &FeatureDef, ctx: &Context<'_>) -> Option<FeatureState> {
    if !ctx.phone.iphone() || !ctx.desktop.caps.contains(iphone::bridge_cap(def.id)) {
        return None;
    }
    let (part, limit) = iphone::over_bluetooth(def.id, &ctx.phone.bridge)?;
    if part != BridgePart::On {
        return Some(FeatureState::Locked { upgrade: Upgrade::new(UpgradeAction::SetUpBluetooth) });
    }
    // Only the PC's own switch decides: the iPhone's app has no part in it.
    let off = def.requires.iter().find_map(|req| match req {
        Requirement::DeviceToggle(toggle) => match local_toggle(toggle, ctx) {
            Check::Unlockable(upgrade) => Some(upgrade),
            _ => None,
        },
        _ => None,
    });
    Some(match off {
        Some(upgrade) => FeatureState::Locked { upgrade },
        None => FeatureState::Partial { limit, upgrade: None },
    })
}

struct Context<'a> {
    /// The feature being worked out.
    feature: &'a str,
    phone: &'a DeviceFacts,
    desktop: &'a DeviceFacts,
    local: &'a DeviceFacts,
    peer: &'a DeviceFacts,
    paths: &'a [ConnectionPath],
    toggles: &'a HashMap<String, bool>,
    peer_allows: Option<&'a BTreeSet<String>>,
}

/// The outcome of checking one requirement.
enum Check {
    Met,
    Unlockable(Upgrade),
    Impossible(UnsupportedReason),
}

/// Basic < Assist < Elevated. Desktops and unknown values count as Basic.
fn power_rank(level: PowerLevel) -> u8 {
    match level {
        PowerLevel::Assist => 1,
        PowerLevel::Elevated => 2,
        PowerLevel::Basic | PowerLevel::NotApplicable | PowerLevel::Unknown => 0,
    }
}

fn check(req: &Requirement, ctx: &Context<'_>) -> Check {
    match *req {
        Requirement::Cap { role, id, unlock } => {
            let facts = match role {
                Role::Phone => ctx.phone,
                Role::Desktop => ctx.desktop,
            };
            if facts.caps.contains(id) {
                return Check::Met;
            }
            // Nothing a server lacks can be installed or turned on there.
            if facts.headless() {
                return Check::Impossible(UnsupportedReason::Headless);
            }
            if role == Role::Phone
                && facts.iphone()
                && let Some(reason) = iphone_lacks(unlock, ctx)
            {
                return Check::Impossible(reason);
            }
            // Offered while a lock screen waits for the phone: until then
            // there's nothing to unlock, and no update would bring it.
            if id == cap::UNLOCK_LINUX_FROM_PHONE {
                return Check::Impossible(UnsupportedReason::NotOnThisDevice);
            }
            match unlock {
                // Assist is the phone's accessibility service, which the
                // phone says its system won't run (HarmonyOS 5 and later).
                Unlock::Power(PowerLevel::Assist) if ctx.phone.caps.contains(ASSIST_BLOCKED) => {
                    Check::Impossible(UnsupportedReason::HarmonyOs)
                }
                Unlock::Power(level) if power_rank(ctx.phone.power) < power_rank(level) => {
                    Check::Unlockable(Upgrade::new(UpgradeAction::RaisePower(level)))
                }
                Unlock::Power(_) => Check::Impossible(UnsupportedReason::NotOnThisDevice),
                Unlock::Permission(p) => Check::Unlockable(Upgrade::new(UpgradeAction::GrantPermission(p))),
                Unlock::Addon(addon) => Check::Unlockable(Upgrade::new(UpgradeAction::EnableAddon(addon))),
                Unlock::UpdateApp => Check::Unlockable(Upgrade::new(UpgradeAction::UpdateApp(role))),
            }
        }
        Requirement::Peer { id, unlock } | Requirement::Here { id, unlock } => {
            let facts = if matches!(req, Requirement::Peer { .. }) { ctx.peer } else { ctx.local };
            if facts.caps.contains(id) {
                return Check::Met;
            }
            if facts.headless() {
                return Check::Impossible(UnsupportedReason::Headless);
            }
            if facts.iphone()
                && let Some(reason) = iphone_lacks(unlock, ctx)
            {
                return Check::Impossible(reason);
            }
            let role = facts.role().unwrap_or(Role::Phone);
            match unlock {
                // The other capability came to PCs in the same version, and needs nothing
                // there: that app is new enough, and something of its system is missing.
                Unlock::UpdateApp
                    if id == cap::MIRROR_CAPTURE_PC && facts.caps.contains(cap::BACKUP_CONTACTS_SHOW) =>
                {
                    Check::Unlockable(Upgrade::new(UpgradeAction::EnableAddon(PC_SCREEN)))
                }
                Unlock::Permission(p) => Check::Unlockable(Upgrade::new(UpgradeAction::GrantPermission(p))),
                Unlock::Addon(addon) => Check::Unlockable(Upgrade::new(UpgradeAction::EnableAddon(addon))),
                Unlock::Power(_) | Unlock::UpdateApp => {
                    Check::Unlockable(Upgrade::new(UpgradeAction::UpdateApp(role)))
                }
            }
        }
        Requirement::PowerAtLeast(_) | Requirement::AndroidAtLeast(_) if ctx.phone.iphone() => {
            Check::Impossible(UnsupportedReason::NotOnIphone)
        }
        Requirement::PowerAtLeast(level) => {
            if power_rank(ctx.phone.power) >= power_rank(level) {
                Check::Met
            } else {
                Check::Unlockable(Upgrade::new(UpgradeAction::RaisePower(level)))
            }
        }
        // An unparseable version doesn't block a feature: the phone only
        // advertises capabilities it can actually provide.
        Requirement::AndroidAtLeast(needs) => match ctx.phone.android_release() {
            Some(release) if release < needs => Check::Impossible(UnsupportedReason::AndroidTooOld { needs }),
            _ => Check::Met,
        },
        Requirement::WindowsBuildAtLeast(needs_build) => match ctx.desktop.windows_build() {
            Some(build) if build < needs_build => {
                Check::Impossible(UnsupportedReason::WindowsTooOld { needs_build })
            }
            _ => Check::Met,
        },
        Requirement::Path(path) => {
            if ctx.paths.contains(&path) {
                Check::Met
            } else {
                Check::Unlockable(Upgrade::new(UpgradeAction::EnablePath(path)))
            }
        }
        Requirement::DeviceToggle(toggle) => local_toggle(toggle, ctx),
        Requirement::PhoneAllows(toggle) if std::ptr::eq(ctx.phone, ctx.local) => local_toggle(toggle, ctx),
        Requirement::PhoneAllows(toggle) => match ctx.peer_allows {
            Some(allows) if !allows.contains(toggle) => {
                Check::Unlockable(Upgrade::new(UpgradeAction::AllowOnPhone(toggle)))
            }
            _ => Check::Met,
        },
    }
}

/// Why nothing gives an iPhone a capability it doesn't announce: iOS has no
/// power levels and only some of Android's permissions, and no update brings
/// what its app doesn't do yet. `None` when `unlock` is worth offering.
fn iphone_lacks(unlock: Unlock, ctx: &Context<'_>) -> Option<UnsupportedReason> {
    if unlock == Unlock::UpdateApp && iphone::needs_hardware(ctx.feature) {
        return Some(UnsupportedReason::NotOnThisDevice);
    }
    let offered = match unlock {
        Unlock::Power(_) => false,
        Unlock::Permission(p) => iphone::has_permission(p),
        Unlock::UpdateApp => !iphone::is_later(ctx.feature),
        Unlock::Addon(_) => true,
    };
    match offered {
        true => None,
        false if iphone::is_later(ctx.feature) => Some(UnsupportedReason::NotYetOnIphone),
        false => Some(UnsupportedReason::NotOnIphone),
    }
}

/// This device's own switch for the peer.
fn local_toggle(toggle: &'static str, ctx: &Context<'_>) -> Check {
    let on = ctx.toggles.get(toggle).copied().or_else(|| toggle_default(toggle)).unwrap_or(false);
    if on { Check::Met } else { Check::Unlockable(Upgrade::new(UpgradeAction::EnableDeviceToggle(toggle))) }
}

/// The toggles a peer may announce in `hello.update.allows`: known names
/// only, so stored and displayed data stays sane.
pub(crate) fn sanitize_allows(allows: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    allows.into_iter().filter(|name| toggle_default(name).is_some()).collect()
}

/// The capabilities a phone announces only once the user grants each
/// Android permission (docs/protocol/capabilities.md). A permission counts
/// as allowed when the phone announces any of them.
pub const PERMISSION_CAPS: &[(Permission, &[&str])] = &[
    (Permission::NotificationAccess, &[cap::NOTIFY_MIRROR, cap::NOTIFY_REPLY, cap::MEDIA_CONTROL]),
    (Permission::Phone, &[cap::CALL_STATE, cap::CALL_CONTROL, cap::CALL_LOG, cap::CALL_DIAL]),
    (Permission::Contacts, &[cap::CONTACTS_READ]),
    (Permission::Sms, &[cap::SMS_READ, cap::SMS_SEND]),
    (Permission::Photos, &[cap::PHOTOS_READ]),
    (Permission::Storage, &[cap::STORAGE_READ, cap::STORAGE_WRITE]),
    (Permission::Camera, &[cap::CAMERA_STREAM]),
    (Permission::DoNotDisturb, &[cap::TOGGLES_DND]),
    (Permission::WriteSettings, &[cap::TOGGLES_BRIGHTNESS]),
];

/// Each permission the features of a phone running `os` use, and whether the
/// phone has it, read from what it announces. Empty for a device that
/// announced nothing (never connected), so nothing is claimed about it. An
/// iPhone has only the ones iOS knows, and of those it doesn't have only the
/// ones its app asks for: another may be for something it doesn't do yet.
pub fn phone_permissions(os: &str, caps: &BTreeSet<String>) -> Vec<(Permission, bool)> {
    if caps.is_empty() {
        return Vec::new();
    }
    let iphone = os == iphone::OS;
    PERMISSION_CAPS
        .iter()
        .map(|(p, ids)| (*p, ids.iter().any(|id| caps.contains(*id))))
        .filter(|(p, has)| !iphone || iphone::asks_for(*p) || (*has && iphone::has_permission(*p)))
        .collect()
}

/// Lowest-effort upgrade among unmet requirements, and the first reason the
/// set can't be met at all.
struct Summary {
    met: bool,
    upgrade: Option<Upgrade>,
    impossible: Option<UnsupportedReason>,
}

/// Switches that came in the same version as what they're for, after 0.1.7. Only for these does
/// a phone that doesn't offer it have no switch either: any other may leave something out for
/// its own reasons, as unlocking without a fingerprint set up, and still has the switch.
const NEWER_THAN_SOME_APPS: &[&str] = &[crate::backup::CONTACTS_TOGGLE, crate::wifi_share::TOGGLE];

fn summarize(requires: &[Requirement], ctx: &Context<'_>) -> Summary {
    let mut summary = Summary { met: true, upgrade: None, impossible: None };
    let update_phone = UpgradeAction::UpdateApp(Role::Phone);
    let mut phone_too_old = false;
    for req in requires {
        match check(req, ctx) {
            Check::Met => {}
            Check::Unlockable(upgrade) => {
                summary.met = false;
                phone_too_old |= upgrade.action == update_phone;
                // Keep the first of equally easy upgrades (declaration order).
                if summary.upgrade.is_none_or(|best| upgrade.effort < best.effort) {
                    summary.upgrade = Some(upgrade);
                }
            }
            Check::Impossible(reason) => {
                summary.met = false;
                summary.impossible.get_or_insert(reason);
            }
        }
    }
    // An app too old for the feature has no switch for it to turn on.
    if phone_too_old
        && let Some(Upgrade { action: UpgradeAction::AllowOnPhone(toggle), .. }) = summary.upgrade
        && NEWER_THAN_SOME_APPS.contains(&toggle)
    {
        summary.upgrade = Some(Upgrade::new(update_phone));
    }
    summary
}

/// Picks the state (docs/architecture/capabilities.md, "How a state is chosen"):
/// Available if everything holds; else Partial if the weaker set holds (part
/// of the feature works even if the rest never will); else Unsupported if
/// something can't be met on this pair; else Locked with the easiest upgrade.
fn evaluate(def: &FeatureDef, ctx: &Context<'_>) -> FeatureState {
    let requires = match def.id {
        "device.unlock" if ctx.desktop.os == "linux" => LINUX_UNLOCK_REQUIREMENTS,
        "device.unlock_from_phone" if ctx.desktop.os == "linux" && ctx.phone.iphone() => {
            LINUX_UNLOCK_FROM_PHONE_REQUIREMENTS
        }
        _ => def.requires,
    };
    let full = summarize(requires, ctx);
    if full.met {
        return FeatureState::Available;
    }
    if let Some(partial) = def.partial
        && summarize(partial.requires, ctx).met
    {
        let upgrade = if full.impossible.is_some() { None } else { full.upgrade };
        return FeatureState::Partial { limit: partial.limit, upgrade };
    }
    match (full.impossible, full.upgrade) {
        (Some(reason), _) => FeatureState::Unsupported { reason },
        (None, Some(upgrade)) => FeatureState::Locked { upgrade },
        // Unreachable: an unmet set has an upgrade or a reason.
        (None, None) => FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice },
    }
}

mod iphone;
mod registry;
mod roles;

pub use registry::*;
pub(crate) use roles::*;

#[cfg(test)]
mod iphone_tests;
#[cfg(test)]
mod tests;
