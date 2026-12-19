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
    DeviceId,
    messages::{DeviceInfo, DeviceKind, PowerLevel, platform::ASSIST_BLOCKED},
};

use crate::events::ConnectionPath;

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
}

impl UnsupportedReason {
    /// A stable key for UIs and bindings: `deviceKinds`, `android:<release>`,
    /// `windows:<build>`, `notOnThisDevice`, `harmonyos` or `headless`.
    pub fn describe(self) -> String {
        match self {
            UnsupportedReason::DeviceKinds => "deviceKinds".into(),
            UnsupportedReason::AndroidTooOld { needs } => format!("android:{needs}"),
            UnsupportedReason::WindowsTooOld { needs_build } => format!("windows:{needs_build}"),
            UnsupportedReason::NotOnThisDevice => "notOnThisDevice".into(),
            UnsupportedReason::HarmonyOs => "harmonyos".into(),
            UnsupportedReason::Headless => "headless".into(),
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
}

impl DeviceFacts {
    pub fn new(info: &DeviceInfo, caps: BTreeSet<String>, power: PowerLevel) -> Self {
        DeviceFacts { kind: info.kind, os: info.os.clone(), os_ver: info.os_ver.clone(), caps, power }
    }

    /// Creates baseline [`DeviceFacts`] for a desktop or phone OS.
    pub fn for_os(os: &str) -> Self {
        let (kind, power) = match os {
            "android" => (DeviceKind::Phone, PowerLevel::Basic),
            _ => (DeviceKind::Desktop, PowerLevel::NotApplicable),
        };
        DeviceFacts { kind, os: os.to_owned(), os_ver: String::new(), caps: BTreeSet::new(), power }
    }

    fn role(&self) -> Option<Role> {
        role_from(self.kind, &self.os)
    }

    /// A server without a screen (#731): what it doesn't offer, it never will.
    fn headless(&self) -> bool {
        self.kind == DeviceKind::Server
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
            "android" => Some(Role::Phone),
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
    ("webcam", true),
    // The phone asks its user each time a PC wants its microphone.
    ("mic", true),
    // Browsing the phone's storage on a PC is opt-in.
    ("storage", false),
    // Viewing this PC's screen on a phone is opt-in.
    ("pc_mirror", false),
    // Viewing this PC's webcam on a phone is opt-in, apart from its screen.
    ("pc_camera", false),
    // Controlling this PC's mouse and keyboard is opt-in.
    ("remote_input", false),
    // Running custom Deck commands on this PC is opt-in.
    ("commands", false),
    // Browsing the PC's files from anywhere is opt-in.
    ("remote_files", false),
    // Unlocking the PC with the phone's fingerprint is opt-in on both sides.
    ("unlock", false),
    // Backing up a phone's texts and call history on a PC is opt-in on both sides (#755).
    ("backup", false),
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
/// tablet) and a PC, the second for two Android devices; the other list is
/// Unsupported for the pair.
pub fn compute(device: DeviceId, inputs: MatrixInputs<'_>) -> CapabilityMatrix {
    let (local, peer) = (inputs.local, inputs.peer);
    let pc_pair = match (local.role(), peer.role()) {
        (Some(Role::Phone), Some(Role::Desktop)) => Some((local, peer)),
        (Some(Role::Desktop), Some(Role::Phone)) => Some((peer, local)),
        _ => None,
    };
    let android_pair = local.os == "android" && peer.os == "android";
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
                            phone,
                            desktop,
                            local,
                            peer,
                            paths: inputs.paths,
                            toggles: inputs.toggles,
                            peer_allows: inputs.peer_allows,
                        };
                        evaluate(def, &ctx)
                    }
                    None => FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds },
                };
                (def.id, state)
            })
            .collect::<Vec<_>>()
    };
    // In a pair of Android devices, "phone" requirements are about the
    // other device (and its Android version).
    let mut features = run(FEATURES, pc_pair, true);
    features.extend(run(ANDROID_PAIR_FEATURES, android_pair.then_some((peer, local)), false));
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
    ("clipboard.auto_phone_to_pc", Some("clip.write")),
    ("files.send", None),
];

/// Whether `feature` works with the server `desktop`.
fn headless_allows(feature: &str, desktop: &DeviceFacts) -> bool {
    HEADLESS_FEATURES
        .iter()
        .any(|(id, needs)| *id == feature && needs.is_none_or(|cap| desktop.caps.contains(cap)))
}

struct Context<'a> {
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
            let role = facts.role().unwrap_or(Role::Phone);
            match unlock {
                Unlock::Permission(p) => Check::Unlockable(Upgrade::new(UpgradeAction::GrantPermission(p))),
                Unlock::Addon(addon) => Check::Unlockable(Upgrade::new(UpgradeAction::EnableAddon(addon))),
                Unlock::Power(_) | Unlock::UpdateApp => {
                    Check::Unlockable(Upgrade::new(UpgradeAction::UpdateApp(role)))
                }
            }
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
    (Permission::NotificationAccess, &["notify.mirror", "notify.reply", "media.control"]),
    (Permission::Phone, &["call.state", "call.control", "call.log", "call.dial"]),
    (Permission::Contacts, &["contacts.read"]),
    (Permission::Sms, &["sms.read", "sms.send"]),
    (Permission::Photos, &["photos.read"]),
    (Permission::Storage, &["storage.read", "storage.write"]),
    (Permission::Camera, &["camera.stream"]),
    (Permission::DoNotDisturb, &["toggles.dnd"]),
    (Permission::WriteSettings, &["toggles.brightness"]),
];

/// Each Android permission a phone's features use, and whether the phone
/// has it, read from what it announces. Empty for a device that announced
/// nothing (never connected), so nothing is claimed about it.
pub fn phone_permissions(caps: &BTreeSet<String>) -> Vec<(Permission, bool)> {
    if caps.is_empty() {
        return Vec::new();
    }
    PERMISSION_CAPS.iter().map(|(p, ids)| (*p, ids.iter().any(|id| caps.contains(*id)))).collect()
}

/// Lowest-effort upgrade among unmet requirements, and the first reason the
/// set can't be met at all.
struct Summary {
    met: bool,
    upgrade: Option<Upgrade>,
    impossible: Option<UnsupportedReason>,
}

fn summarize(requires: &[Requirement], ctx: &Context<'_>) -> Summary {
    let mut summary = Summary { met: true, upgrade: None, impossible: None };
    for req in requires {
        match check(req, ctx) {
            Check::Met => {}
            Check::Unlockable(upgrade) => {
                summary.met = false;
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
    summary
}

/// Picks the state (docs/architecture/capabilities.md, "How a state is chosen"):
/// Available if everything holds; else Partial if the weaker set holds (part
/// of the feature works even if the rest never will); else Unsupported if
/// something can't be met on this pair; else Locked with the easiest upgrade.
fn evaluate(def: &FeatureDef, ctx: &Context<'_>) -> FeatureState {
    let requires = if def.id == "device.unlock" && ctx.desktop.os == "linux" {
        LINUX_UNLOCK_REQUIREMENTS
    } else {
        def.requires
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

// ---- The registry ----

use Requirement::{AndroidAtLeast, DeviceToggle, Path, PowerAtLeast, WindowsBuildAtLeast};

const fn phone(id: &'static str, unlock: Unlock) -> Requirement {
    Requirement::Cap { role: Role::Phone, id, unlock }
}

const fn desktop(id: &'static str, unlock: Unlock) -> Requirement {
    Requirement::Cap { role: Role::Desktop, id, unlock }
}

const ELEVATED: Unlock = Unlock::Power(PowerLevel::Elevated);

const fn peer(id: &'static str) -> Requirement {
    Requirement::Peer { id, unlock: Unlock::UpdateApp }
}

const fn here(id: &'static str) -> Requirement {
    Requirement::Here { id, unlock: Unlock::UpdateApp }
}

/// What a phone and a tablet (or two phones) do for each other, from this
/// device's side: the other one's battery, ringing it, its notifications
/// shown here, and sending it the clipboard, files and links.
pub const ANDROID_PAIR_FEATURES: &[FeatureDef] = &[
    FeatureDef {
        id: "pair.battery",
        group: FeatureGroup::Device,
        requires: &[peer("device.battery")],
        partial: None,
    },
    FeatureDef {
        id: "pair.ring",
        group: FeatureGroup::Device,
        requires: &[peer("device.ring")],
        partial: None,
    },
    FeatureDef {
        id: "pair.notifications",
        group: FeatureGroup::Notifications,
        requires: &[
            Requirement::Peer {
                id: "notify.mirror",
                unlock: Unlock::Permission(Permission::NotificationAccess),
            },
            here("notify.show"),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "pair.clipboard",
        group: FeatureGroup::Clipboard,
        requires: &[peer("clip.write"), DeviceToggle("clipboard")],
        partial: None,
    },
    FeatureDef {
        id: "pair.files",
        group: FeatureGroup::Files,
        requires: &[peer("files.transfer"), DeviceToggle("files")],
        partial: None,
    },
    FeatureDef {
        id: "pair.links",
        group: FeatureGroup::Device,
        requires: &[peer("link.open")],
        partial: None,
    },
    // This device as a touchpad and keyboard for the other one, where it
    // takes input (Elevated there) and lets this device in (#651).
    FeatureDef {
        id: "pair.control",
        group: FeatureGroup::Input,
        requires: &[peer(crate::remote::INPUT_INJECT)],
        partial: None,
    },
];
/// What two PCs do for each other (#432), from this PC's side: the other
/// one's battery, ringing it, and sending it the clipboard, files and links
/// (#731). Like [`ANDROID_PAIR_FEATURES`], the requirements name the other PC.
pub const DESKTOP_PAIR_FEATURES: &[FeatureDef] = &[
    FeatureDef {
        id: "pc.battery",
        group: FeatureGroup::Device,
        requires: &[peer("device.battery")],
        partial: None,
    },
    FeatureDef {
        id: "pc.ring",
        group: FeatureGroup::Device,
        requires: &[peer("device.ring")],
        partial: None,
    },
    FeatureDef {
        id: "pc.clipboard",
        group: FeatureGroup::Clipboard,
        requires: &[peer("clip.write"), DeviceToggle("clipboard")],
        partial: None,
    },
    FeatureDef {
        id: "pc.files",
        group: FeatureGroup::Files,
        requires: &[peer("files.transfer"), DeviceToggle("files")],
        partial: None,
    },
    // The other PC opens it in its browser, unless its user turned links
    // off for this PC there (its `links` toggle, checked when it arrives).
    FeatureDef { id: "pc.links", group: FeatureGroup::Device, requires: &[peer("link.open")], partial: None },
];
const ASSIST: Unlock = Unlock::Power(PowerLevel::Assist);
const UPDATE: Unlock = Unlock::UpdateApp;
const LINUX_UNLOCK_REQUIREMENTS: &[Requirement] = &[
    phone(crate::linux_unlock::KEY, UPDATE),
    desktop(crate::linux_unlock::PC, UPDATE),
    Requirement::PhoneAllows(crate::unlock::TOGGLE),
    DeviceToggle(crate::unlock::TOGGLE),
];

/// Every feature, in display order. Capability IDs are listed in
/// docs/protocol/capabilities.md.
pub const FEATURES: &[FeatureDef] = &[
    // Device
    FeatureDef {
        id: "device.find_phone",
        group: FeatureGroup::Device,
        requires: &[phone("device.ring", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.battery",
        group: FeatureGroup::Device,
        requires: &[phone("device.battery", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.unlock",
        group: FeatureGroup::Device,
        requires: &[
            phone("unlock.key", UPDATE),
            desktop("unlock.pc", UPDATE),
            Requirement::PhoneAllows("unlock"),
            DeviceToggle("unlock"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "device.unlock_from_phone",
        group: FeatureGroup::Device,
        requires: &[
            phone("unlock.key", UPDATE),
            desktop("unlock.pc.from-phone", UPDATE),
            Requirement::PhoneAllows("unlock"),
            DeviceToggle("unlock"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_actions",
        group: FeatureGroup::Device,
        requires: &[desktop("pc.power", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_hibernate",
        group: FeatureGroup::Device,
        requires: &[desktop("pc.power.hibernate", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_shutdown",
        group: FeatureGroup::Device,
        requires: &[desktop("pc.power.shutdown", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_restart",
        group: FeatureGroup::Device,
        requires: &[desktop(crate::PC_RESTART, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.pc_screen_off",
        group: FeatureGroup::Device,
        requires: &[desktop(crate::PC_SCREEN_OFF, UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    FeatureDef {
        id: "device.links_to_pc",
        group: FeatureGroup::Device,
        requires: &[desktop("link.open", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "device.links_to_phone",
        group: FeatureGroup::Device,
        requires: &[phone("link.open", UPDATE), Requirement::PhoneAllows("links")],
        partial: None,
    },
    FeatureDef {
        id: "toggles.dnd",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.dnd", Unlock::Permission(Permission::DoNotDisturb)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.ringer",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.ringer", UPDATE),
            phone("toggles.dnd", Unlock::Permission(Permission::DoNotDisturb)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone("toggles.ringer", UPDATE),
                desktop("toggles.show", UPDATE),
                DeviceToggle("toggles"),
            ],
            limit: "toggles.limit.silent",
        }),
    },
    FeatureDef {
        id: "toggles.flashlight",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.flashlight", Unlock::Power(PowerLevel::Basic)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.volume",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.volume", UPDATE),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.brightness",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.brightness", Unlock::Permission(Permission::WriteSettings)),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.wifi",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.wifi", ELEVATED),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.bluetooth",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.bluetooth", ELEVATED),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "toggles.location",
        group: FeatureGroup::Device,
        requires: &[
            phone("toggles.location", ELEVATED),
            desktop("toggles.show", UPDATE),
            DeviceToggle("toggles"),
        ],
        partial: None,
    },
    // Notifications
    FeatureDef {
        id: "notifications.mirror",
        group: FeatureGroup::Notifications,
        requires: &[
            phone("notify.mirror", Unlock::Permission(Permission::NotificationAccess)),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "notifications.reply",
        group: FeatureGroup::Notifications,
        requires: &[
            phone("notify.reply", Unlock::Permission(Permission::NotificationAccess)),
            DeviceToggle("notifications"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "notifications.sensitive",
        group: FeatureGroup::Notifications,
        requires: &[phone("notify.sensitive", ELEVATED), DeviceToggle("notifications")],
        partial: None,
    },
    // Messages & calls
    FeatureDef {
        id: "messages.sms",
        group: FeatureGroup::Messages,
        requires: &[
            phone("sms.read", Unlock::Permission(Permission::Sms)),
            phone("sms.send", Unlock::Permission(Permission::Sms)),
            DeviceToggle("messages"),
        ],
        partial: None,
    },
    // A copy of the phone's texts, picture messages and call history on the PC (#755).
    FeatureDef {
        id: "messages.backup",
        group: FeatureGroup::Messages,
        requires: &[
            phone(crate::backup::READ, UPDATE),
            desktop(crate::backup::SHOW, UPDATE),
            Requirement::PhoneAllows(crate::backup::TOGGLE),
            DeviceToggle(crate::backup::TOGGLE),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.alerts",
        group: FeatureGroup::Calls,
        requires: &[phone("call.state", Unlock::Permission(Permission::Phone)), DeviceToggle("calls")],
        partial: None,
    },
    FeatureDef {
        id: "calls.control",
        group: FeatureGroup::Calls,
        requires: &[
            phone("call.state", Unlock::Permission(Permission::Phone)),
            phone("call.control", Unlock::Permission(Permission::Phone)),
            DeviceToggle("calls"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "calls.log",
        group: FeatureGroup::Calls,
        requires: &[phone("call.log", Unlock::Permission(Permission::Phone)), DeviceToggle("calls")],
        partial: None,
    },
    FeatureDef {
        id: "calls.dial",
        group: FeatureGroup::Calls,
        requires: &[phone("call.dial", Unlock::Permission(Permission::Phone)), DeviceToggle("calls")],
        partial: None,
    },
    FeatureDef {
        id: "calls.audio",
        group: FeatureGroup::Calls,
        requires: &[
            phone("call.control", Unlock::Permission(Permission::Phone)),
            // Android 13 lets the shell take a call's sound; before it, no power level helps (#970).
            AndroidAtLeast(13),
            phone("call.audio", ELEVATED),
            DeviceToggle("calls"),
            DeviceToggle("call_audio"),
        ],
        partial: None,
    },
    // A PC's "Test call audio": no call, nothing the phone has to allow beyond the toggles.
    FeatureDef {
        id: "calls.audio_test",
        group: FeatureGroup::Calls,
        requires: &[phone("call.audio.test", UPDATE), DeviceToggle("calls"), DeviceToggle("call_audio")],
        partial: None,
    },
    FeatureDef {
        id: "contacts.read",
        group: FeatureGroup::Calls,
        requires: &[
            phone("contacts.read", Unlock::Permission(Permission::Contacts)),
            DeviceToggle("contacts"),
        ],
        partial: None,
    },
    // Clipboard
    FeatureDef {
        id: "clipboard.pc_to_phone",
        group: FeatureGroup::Clipboard,
        requires: &[
            phone("clip.write", UPDATE),
            Requirement::PhoneAllows("clipboard"),
            DeviceToggle("clipboard"),
            Requirement::PhoneAllows("clipboard_receive"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "clipboard.auto_phone_to_pc",
        group: FeatureGroup::Clipboard,
        requires: &[
            phone("clip.read.auto", ELEVATED),
            Requirement::PhoneAllows("clipboard"),
            DeviceToggle("clipboard"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone("clip.share", UPDATE),
                Requirement::PhoneAllows("clipboard"),
                DeviceToggle("clipboard"),
            ],
            limit: "clipboard.limit.manual",
        }),
    },
    // Files & photos
    FeatureDef {
        id: "files.send",
        group: FeatureGroup::Files,
        requires: &[
            phone("files.transfer", UPDATE),
            desktop("files.transfer", UPDATE),
            DeviceToggle("files"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "files.recent_photos",
        group: FeatureGroup::Files,
        requires: &[phone("photos.read", Unlock::Permission(Permission::Photos)), DeviceToggle("photos")],
        partial: None,
    },
    FeatureDef {
        id: "files.recordings",
        group: FeatureGroup::Files,
        requires: &[phone("files.transfer", UPDATE), desktop("recorder", UPDATE), DeviceToggle("recordings")],
        partial: None,
    },
    FeatureDef {
        id: "files.storage",
        group: FeatureGroup::Files,
        requires: &[
            phone("storage.read", Unlock::Permission(Permission::Storage)),
            phone("storage.write", Unlock::Permission(Permission::Storage)),
            desktop("storage.mount", UPDATE),
            Requirement::PhoneAllows("storage"),
            DeviceToggle("storage"),
        ],
        partial: None,
    },
    // Choosing a file from the phone's folders in a PC app (the Messages
    // attach picker), without mounting its storage.
    FeatureDef {
        id: "files.browse_phone",
        group: FeatureGroup::Files,
        requires: &[
            phone("storage.read", Unlock::Permission(Permission::Storage)),
            Requirement::PhoneAllows("storage"),
            DeviceToggle("storage"),
        ],
        partial: None,
    },
    // Mirroring
    FeatureDef {
        id: "mirroring.view",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.capture", UPDATE),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirror.windows",
        group: FeatureGroup::Mirroring,
        requires: &[desktop("mirror.windows", UPDATE), phone("mirror.view", UPDATE)],
        partial: None,
    },
    // The PC's webcam in the PC-screen viewer, instead of its screen.
    FeatureDef {
        id: "mirror.camera",
        group: FeatureGroup::Mirroring,
        requires: &[desktop("mirror.camera", UPDATE), phone("mirror.view", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.control",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.capture", UPDATE),
            phone("mirror.input", ASSIST),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.app_windows",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.virtual_display", ELEVATED),
            PowerAtLeast(PowerLevel::Elevated),
            AndroidAtLeast(11),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "mirroring.audio",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.audio", ELEVATED),
            desktop("mirror.listen", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: Some(PartialDef {
            requires: &[
                phone("mirror.audio.playback", UPDATE),
                desktop("mirror.listen", UPDATE),
                DeviceToggle("mirroring"),
            ],
            limit: "mirroring.limit.audio_some_apps",
        }),
    },
    // Uninstalling a phone app from the PC (D349).
    FeatureDef {
        id: "mirroring.app_uninstall",
        group: FeatureGroup::Mirroring,
        requires: &[phone("mirror.apps.uninstall", ELEVATED), DeviceToggle("mirroring")],
        partial: None,
    },
    // Looking after a phone's apps from the PC (#762): App info, force stop,
    // clear storage, turn off and on. No app windows needed (Android Go).
    // Clearing and turning off also wait for the phone's own switch, which
    // the phone checks each time.
    FeatureDef {
        id: "mirroring.app_manage",
        group: FeatureGroup::Mirroring,
        requires: &[phone("mirror.apps.manage", ELEVATED), DeviceToggle("mirroring")],
        partial: None,
    },
    // Every app on the phone, preinstalled ones too, and removing an app for
    // the phone's user (keeping its data or not) and restoring it (#762).
    // The same switch on the phone guards removing and restoring.
    FeatureDef {
        id: "mirroring.app_list_all",
        group: FeatureGroup::Mirroring,
        requires: &[phone("mirror.apps.all", ELEVATED), DeviceToggle("mirroring")],
        partial: None,
    },
    // Keys and mouse buttons as fingers on a mirrored game (#739): several at
    // once, which only the Elevated shell helper can hold down.
    FeatureDef {
        id: "mirroring.key_mapping",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.capture", UPDATE),
            phone("mirror.touch.multi", ELEVATED),
            desktop("mirror.view", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Started from the phone (#398).
    FeatureDef {
        id: "mirroring.sound_from_phone",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.sound", UPDATE),
            desktop("mirror.listen.ask", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // The phone's sound on its own, played by the PC without a window.
    FeatureDef {
        id: "mirroring.sound",
        group: FeatureGroup::Mirroring,
        requires: &[
            phone("mirror.sound", UPDATE),
            desktop("mirror.listen", UPDATE),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    // Media
    FeatureDef {
        id: "media.phone_control",
        group: FeatureGroup::Media,
        requires: &[
            phone("media.control", Unlock::Permission(Permission::NotificationAccess)),
            desktop("media.remote", UPDATE),
            DeviceToggle("media"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.pc_control",
        group: FeatureGroup::Media,
        requires: &[desktop("media.control", UPDATE), phone("media.remote", UPDATE), DeviceToggle("media")],
        partial: None,
    },
    FeatureDef {
        id: "media.play_on_phone",
        group: FeatureGroup::Media,
        requires: &[desktop("media.stream", UPDATE), phone("media.watch", UPDATE), DeviceToggle("media")],
        partial: None,
    },
    FeatureDef {
        id: "media.pc_audio",
        group: FeatureGroup::Media,
        requires: &[desktop("pc.audio", UPDATE), DeviceToggle("pc_actions")],
        partial: None,
    },
    // Camera
    FeatureDef {
        id: "camera.webcam",
        group: FeatureGroup::Camera,
        requires: &[
            phone("camera.stream", Unlock::Permission(Permission::Camera)),
            desktop("camera.virtual", UPDATE),
            desktop("addon.vcam", Unlock::Addon("vcam")),
            WindowsBuildAtLeast(19041),
            DeviceToggle("webcam"),
        ],
        partial: None,
    },
    // Phone screen as webcam (#1351): the PC feeds the phone's screen
    // mirroring stream into its virtual camera. The phone only shares its
    // screen as it does for a mirror window, so any phone that offers
    // `mirror.capture` (0.1.6 too) works with a PC that offers `camera.screen`.
    FeatureDef {
        id: "camera.webcam_screen",
        group: FeatureGroup::Camera,
        requires: &[
            phone("mirror.capture", UPDATE),
            desktop(crate::WEBCAM_SCREEN, UPDATE),
            desktop("camera.virtual", UPDATE),
            desktop("mirror.view", UPDATE),
            DeviceToggle("webcam"),
            DeviceToggle("mirroring"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "media.phone_mic",
        group: FeatureGroup::Media,
        requires: &[
            phone("mic.stream", UPDATE),
            desktop("mic.listen", UPDATE),
            Requirement::PhoneAllows("mic"),
            DeviceToggle("mic"),
        ],
        partial: None,
    },
    FeatureDef {
        id: "camera.continuity",
        group: FeatureGroup::Camera,
        requires: &[
            phone("camera.capture", Unlock::Permission(Permission::Camera)),
            desktop("camera.continuity", UPDATE),
            DeviceToggle("photos"),
        ],
        partial: None,
    },
    // Input
    FeatureDef {
        id: "input.remote",
        group: FeatureGroup::Input,
        requires: &[desktop("input.inject", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.gamepad",
        group: FeatureGroup::Input,
        requires: &[desktop("input.gamepad", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.gestures",
        group: FeatureGroup::Input,
        requires: &[desktop("input.gestures", UPDATE)],
        partial: None,
    },
    // The PC's screen magnifier, zoomed from the phone's remote.
    FeatureDef {
        id: "input.magnifier",
        group: FeatureGroup::Input,
        requires: &[desktop("input.magnifier", UPDATE)],
        partial: None,
    },
    FeatureDef {
        id: "input.deck",
        group: FeatureGroup::Input,
        requires: &[desktop("deck.actions", UPDATE)],
        partial: None,
    },
    // A phone's stylus drawing on the PC's screen it is viewing.
    FeatureDef {
        id: "input.pen",
        group: FeatureGroup::Input,
        requires: &[desktop("mirror.pen", UPDATE)],
        partial: None,
    },
    // Away
    FeatureDef {
        id: "remote.pc_files",
        group: FeatureGroup::Remote,
        requires: &[
            desktop("files.browse", UPDATE),
            Path(ConnectionPath::Relay),
            DeviceToggle("remote_files"),
        ],
        partial: None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(kind: DeviceKind, os: &str, os_ver: &str, power: PowerLevel, caps: &[&str]) -> DeviceFacts {
        DeviceFacts {
            kind,
            os: os.into(),
            os_ver: os_ver.into(),
            caps: caps.iter().map(|c| (*c).to_owned()).collect(),
            power,
        }
    }

    /// What a phone at Basic offers with every Basic permission granted.
    const BASIC_PHONE: &[&str] = &[
        "device.ring",
        "device.battery",
        "notify.mirror",
        "notify.reply",
        "sms.read",
        "sms.send",
        "call.state",
        "call.log",
        "call.dial",
        "contacts.read",
        "clip.write",
        "clip.share",
        "files.transfer",
        "photos.read",
        "mirror.capture",
        "mirror.audio.playback",
        "media.control",
        "media.remote",
        "camera.stream",
        "camera.capture",
        "toggles.read",
        "toggles.ringer",
        "toggles.volume",
        "toggles.flashlight",
        "toggles.dnd",
        "toggles.brightness",
    ];
    const PC: &[&str] = &[
        "pc.power",
        "pc.audio",
        "files.transfer",
        "files.browse",
        "recorder",
        "toggles.show",
        "media.control",
        "media.remote",
        "input.inject",
        "deck.actions",
        "mirror.view",
        "mirror.listen",
        "camera.virtual",
        "camera.continuity",
    ];

    fn pc() -> DeviceFacts {
        facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, PC)
    }

    fn matrix_with(
        phone: &DeviceFacts,
        pc: &DeviceFacts,
        toggles: &HashMap<String, bool>,
    ) -> CapabilityMatrix {
        let paths = [ConnectionPath::Lan];
        compute(
            DeviceId([7; 32]),
            MatrixInputs { local: pc, peer: phone, paths: &paths, toggles, peer_allows: None },
        )
    }

    fn matrix(phone: &DeviceFacts) -> CapabilityMatrix {
        matrix_with(phone, &pc(), &HashMap::new())
    }

    fn locked(action: UpgradeAction, effort: Effort) -> FeatureState {
        FeatureState::Locked { upgrade: Upgrade { action, effort } }
    }

    #[test]
    fn basic_phone_matches_the_documented_examples() {
        let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE));
        assert_eq!(m.state("clipboard.pc_to_phone"), Some(FeatureState::Available));
        assert_eq!(m.state("camera.continuity"), Some(FeatureState::Available));
        assert_eq!(
            m.state("clipboard.auto_phone_to_pc"),
            Some(FeatureState::Partial {
                limit: "clipboard.limit.manual",
                upgrade: Some(Upgrade {
                    action: UpgradeAction::RaisePower(PowerLevel::Elevated),
                    effort: Effort::Minutes(2)
                }),
            })
        );
        assert_eq!(
            m.state("notifications.sensitive"),
            Some(locked(UpgradeAction::RaisePower(PowerLevel::Elevated), Effort::Minutes(2)))
        );
        assert_eq!(
            m.state("mirroring.control"),
            Some(locked(UpgradeAction::RaisePower(PowerLevel::Assist), Effort::Minutes(1)))
        );
        assert_eq!(
            m.state("camera.webcam"),
            Some(locked(UpgradeAction::EnableAddon("vcam"), Effort::Minutes(1)))
        );
        // Away mode is off and remote files are opt-in: both are instant fixes,
        // the first one listed is offered.
        assert_eq!(
            m.state("remote.pc_files"),
            Some(locked(UpgradeAction::EnablePath(ConnectionPath::Relay), Effort::Instant))
        );
    }

    #[test]
    fn elevated_phone_unlocks_everything_it_offers() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.extend([
            "notify.sensitive",
            "clip.read.auto",
            "mirror.input",
            "mirror.virtual_display",
            "mirror.audio",
            "toggles.wifi",
            "toggles.bluetooth",
            "toggles.location",
        ]);
        let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, &caps));
        for id in [
            "notifications.sensitive",
            "clipboard.auto_phone_to_pc",
            "mirroring.control",
            "mirroring.app_windows",
            "mirroring.audio",
            "toggles.wifi",
            "toggles.bluetooth",
            "toggles.location",
        ] {
            assert_eq!(m.state(id), Some(FeatureState::Available), "{id}");
        }
    }

    #[test]
    fn phone_toggles_reflect_permissions_hardware_and_power() {
        // Basic phone without DND access, WriteSettings, or flash hardware (e.g. emulator).
        let minimal = facts(
            DeviceKind::Phone,
            "android",
            "16",
            PowerLevel::Basic,
            &["toggles.read", "toggles.ringer", "toggles.volume"],
        );
        let m = matrix(&minimal);
        assert_eq!(m.state("toggles.volume"), Some(FeatureState::Available));
        assert_eq!(
            m.state("toggles.ringer"),
            Some(FeatureState::Partial {
                limit: "toggles.limit.silent",
                upgrade: Some(Upgrade {
                    action: UpgradeAction::GrantPermission(Permission::DoNotDisturb),
                    effort: Effort::Instant,
                }),
            })
        );
        assert_eq!(
            m.state("toggles.dnd"),
            Some(locked(UpgradeAction::GrantPermission(Permission::DoNotDisturb), Effort::Instant))
        );
        assert_eq!(
            m.state("toggles.brightness"),
            Some(locked(UpgradeAction::GrantPermission(Permission::WriteSettings), Effort::Instant))
        );
        assert_eq!(
            m.state("toggles.flashlight"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
        );
        for id in ["toggles.wifi", "toggles.bluetooth", "toggles.location"] {
            assert_eq!(
                m.state(id),
                Some(locked(UpgradeAction::RaisePower(PowerLevel::Elevated), Effort::Minutes(2))),
                "{id}"
            );
        }

        // Turning off the `toggles` device toggle locks them behind the toggle.
        let toggles = HashMap::from([("toggles".to_owned(), false)]);
        let m_off = matrix_with(
            &facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE),
            &pc(),
            &toggles,
        );
        assert_eq!(
            m_off.state("toggles.volume"),
            Some(locked(UpgradeAction::EnableDeviceToggle("toggles"), Effort::Instant))
        );
    }

    #[test]
    fn missing_capability_at_the_right_power_is_unsupported() {
        // Elevated, but this phone can't do auto clipboard: manual still works.
        let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE));
        assert_eq!(
            m.state("clipboard.auto_phone_to_pc"),
            Some(FeatureState::Partial { limit: "clipboard.limit.manual", upgrade: None })
        );
        assert_eq!(
            m.state("notifications.sensitive"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
        );
    }

    #[test]
    fn missing_permission_offers_the_permission() {
        let caps: Vec<&str> = BASIC_PHONE.iter().copied().filter(|c| *c != "notify.mirror").collect();
        let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps));
        assert_eq!(
            m.state("notifications.mirror"),
            Some(locked(UpgradeAction::GrantPermission(Permission::NotificationAccess), Effort::Instant))
        );
    }

    #[test]
    fn the_easiest_upgrade_is_offered_first() {
        // Webcam needs the camera permission (instant) and the add-on (~1 min).
        let caps: Vec<&str> = BASIC_PHONE.iter().copied().filter(|c| *c != "camera.stream").collect();
        let m = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps));
        assert_eq!(
            m.state("camera.webcam"),
            Some(locked(UpgradeAction::GrantPermission(Permission::Camera), Effort::Instant))
        );
    }

    #[test]
    fn toggles_lock_features_and_default_sensibly() {
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        let toggles = HashMap::from([("notifications".to_owned(), false)]);
        let m = matrix_with(&phone, &pc(), &toggles);
        assert_eq!(
            m.state("notifications.mirror"),
            Some(locked(UpgradeAction::EnableDeviceToggle("notifications"), Effort::Instant))
        );
        assert_eq!(m.state("messages.sms"), Some(FeatureState::Available));
    }

    #[test]
    fn texts_backup_is_off_until_turned_on_and_needs_both_apps_to_offer_it() {
        let mut phone_caps = BASIC_PHONE.to_vec();
        phone_caps.push("backup.read");
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &phone_caps);
        let mut pc_caps = PC.to_vec();
        pc_caps.push("backup.show");
        let desk = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &pc_caps);
        assert_eq!(toggle_default("backup"), Some(false));
        assert_eq!(
            matrix_with(&phone, &desk, &HashMap::new()).state("messages.backup"),
            Some(locked(UpgradeAction::EnableDeviceToggle("backup"), Effort::Instant))
        );
        let on = HashMap::from([("backup".to_owned(), true)]);
        assert_eq!(matrix_with(&phone, &desk, &on).state("messages.backup"), Some(FeatureState::Available));
        // A phone or a PC from before it gets nothing new.
        let older_phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        assert_ne!(
            matrix_with(&older_phone, &desk, &on).state("messages.backup"),
            Some(FeatureState::Available)
        );
        assert_ne!(matrix_with(&phone, &pc(), &on).state("messages.backup"), Some(FeatureState::Available));
    }

    #[test]
    fn app_management_needs_the_phones_offer_and_mirroring() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("mirror.apps.manage");
        // Android 9, and no app windows (an Android Go phone): still there.
        let phone = facts(DeviceKind::Phone, "android", "9", PowerLevel::Elevated, &caps);
        let m = matrix(&phone);
        assert_eq!(m.state("mirroring.app_manage"), Some(FeatureState::Available));
        assert_ne!(m.state("mirroring.app_windows"), Some(FeatureState::Available));

        let off = HashMap::from([("mirroring".to_owned(), false)]);
        assert_eq!(
            matrix_with(&phone, &pc(), &off).state("mirroring.app_manage"),
            Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
        );

        // A phone that doesn't offer it (before 0.1.7, or Elevated through the
        // system service) gets nothing new.
        let older = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE);
        assert_ne!(matrix(&older).state("mirroring.app_manage"), Some(FeatureState::Available));
    }

    #[test]
    fn the_full_app_list_needs_the_phones_offer_and_mirroring() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("mirror.apps.manage");
        // A phone from before #762's second part: management, no full list.
        let first = facts(DeviceKind::Phone, "android", "14", PowerLevel::Elevated, &caps);
        assert_eq!(matrix(&first).state("mirroring.app_manage"), Some(FeatureState::Available));
        assert_ne!(matrix(&first).state("mirroring.app_list_all"), Some(FeatureState::Available));

        caps.push("mirror.apps.all");
        let phone = facts(DeviceKind::Phone, "android", "9", PowerLevel::Elevated, &caps);
        assert_eq!(matrix(&phone).state("mirroring.app_list_all"), Some(FeatureState::Available));
        let off = HashMap::from([("mirroring".to_owned(), false)]);
        assert_eq!(
            matrix_with(&phone, &pc(), &off).state("mirroring.app_list_all"),
            Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
        );
    }

    #[test]
    fn key_mapping_needs_several_fingers_from_the_phone() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("mirror.touch.multi");
        let phone = facts(DeviceKind::Phone, "android", "14", PowerLevel::Elevated, &caps);
        assert_eq!(matrix(&phone).state("mirroring.key_mapping"), Some(FeatureState::Available));

        let off = HashMap::from([("mirroring".to_owned(), false)]);
        assert_eq!(
            matrix_with(&phone, &pc(), &off).state("mirroring.key_mapping"),
            Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
        );

        // Elevated through the system service, Assist, or a phone before 0.1.7:
        // no extra fingers, so no key mapping.
        let older = facts(DeviceKind::Phone, "android", "14", PowerLevel::Elevated, BASIC_PHONE);
        assert_ne!(matrix(&older).state("mirroring.key_mapping"), Some(FeatureState::Available));
    }

    #[test]
    fn old_systems_are_unsupported() {
        let phone =
            facts(DeviceKind::Phone, "android", "10", PowerLevel::Elevated, &["mirror.virtual_display"]);
        let old_windows = facts(
            DeviceKind::Desktop,
            "windows",
            "10.0.18363",
            PowerLevel::NotApplicable,
            &["camera.virtual", "addon.vcam"],
        );
        let m = matrix_with(&phone, &old_windows, &HashMap::new());
        assert_eq!(
            m.state("mirroring.app_windows"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::AndroidTooOld { needs: 11 } })
        );
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("camera.stream");
        let m = matrix_with(
            &facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps),
            &old_windows,
            &HashMap::new(),
        );
        assert_eq!(
            m.state("camera.webcam"),
            Some(FeatureState::Unsupported {
                reason: UnsupportedReason::WindowsTooOld { needs_build: 19041 }
            })
        );
    }

    #[test]
    fn call_sound_says_what_android_it_needs() {
        let pc = pc();
        for (release, power) in [("12", PowerLevel::Elevated), ("12", PowerLevel::Basic)] {
            let phone = facts(DeviceKind::Phone, "android", release, power, BASIC_PHONE);
            assert_eq!(
                matrix_with(&phone, &pc, &HashMap::new()).state("calls.audio"),
                Some(FeatureState::Unsupported { reason: UnsupportedReason::AndroidTooOld { needs: 13 } }),
                "Android {release} at {power:?}"
            );
        }
        // Android 13 with Elevated, where the phone's audio still refuses.
        let phone = facts(DeviceKind::Phone, "android", "13", PowerLevel::Elevated, BASIC_PHONE);
        assert_eq!(
            matrix_with(&phone, &pc, &HashMap::new()).state("calls.audio"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::NotOnThisDevice })
        );
    }

    #[test]
    fn windows_10_webcam_uses_the_addon_capability() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("camera.stream");
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps);
        for addon in [false, true] {
            let caps: &[&str] = if addon { &["camera.virtual", "addon.vcam"] } else { &["camera.virtual"] };
            let desktop =
                facts(DeviceKind::Desktop, "windows", "10.0.19045", PowerLevel::NotApplicable, caps);
            let matrix = matrix_with(&phone, &desktop, &HashMap::new());
            let expected = if addon {
                FeatureState::Available
            } else {
                locked(UpgradeAction::EnableAddon("vcam"), Effort::Minutes(1))
            };
            assert_eq!(matrix.state("camera.webcam"), Some(expected));
        }
    }

    #[test]
    fn same_on_both_devices() {
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        let pc = pc();
        let paths = [ConnectionPath::Lan];
        let toggles = HashMap::new();
        let on_pc = compute(
            DeviceId([1; 32]),
            MatrixInputs { local: &pc, peer: &phone, paths: &paths, toggles: &toggles, peer_allows: None },
        );
        let on_phone = compute(
            DeviceId([1; 32]),
            MatrixInputs { local: &phone, peer: &pc, paths: &paths, toggles: &toggles, peer_allows: None },
        );
        assert_eq!(on_pc, on_phone);
    }

    #[test]
    fn two_pcs_get_only_the_pc_pair_features() {
        let m = matrix_with(&pc(), &pc(), &HashMap::new());
        assert!(
            m.features
                .iter()
                .filter(|(id, _)| !id.starts_with("pc."))
                .all(|(_, s)| *s == FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
        );
    }

    #[test]
    fn unknown_kinds_fall_back_to_the_os() {
        let phone = facts(DeviceKind::Unknown, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        assert_eq!(matrix(&phone).state("device.find_phone"), Some(FeatureState::Available));

        let linux_unknown = facts(DeviceKind::Unknown, "linux", "6.12", PowerLevel::NotApplicable, PC);
        assert_eq!(linux_unknown.role(), Some(Role::Desktop));
        assert_eq!(
            matrix_with(&phone, &linux_unknown, &HashMap::new()).state("device.find_phone"),
            Some(FeatureState::Available)
        );
    }

    /// What `nectarlink daemon` offers with the clipboard kept (#731).
    const SERVER: &[&str] = &["core.ping", "device.ring", "files.transfer", "clip.write"];

    fn server(caps: &[&str]) -> DeviceFacts {
        facts(DeviceKind::Server, "linux", "6.12", PowerLevel::NotApplicable, caps)
    }

    #[test]
    fn a_phone_and_a_server_get_only_what_a_server_does() {
        assert_eq!(server(SERVER).role(), Some(Role::Desktop));
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, BASIC_PHONE);
        // From either side the answer is the same.
        let on_server = matrix_with(&phone, &server(SERVER), &HashMap::new());
        let on_phone = compute(
            DeviceId([7; 32]),
            MatrixInputs {
                local: &phone,
                peer: &server(SERVER),
                paths: &[ConnectionPath::Lan],
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        for m in [&on_server, &on_phone] {
            for id in ["device.find_phone", "device.battery", "clipboard.pc_to_phone", "files.send"] {
                assert_eq!(m.state(id), Some(FeatureState::Available), "{id}");
            }
            // Needs the phone's own Elevated clipboard reading, not the server.
            assert!(!matches!(
                m.state("clipboard.auto_phone_to_pc"),
                Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless })
            ));
            // Screens, sound, notifications, add-ons and updates: never on a
            // server, so the apps hide them instead of offering an install.
            for id in [
                "notifications.mirror",
                "messages.sms",
                "mirroring.view",
                "camera.webcam",
                "device.unlock",
                "device.pc_actions",
                "device.links_to_pc",
                "media.pc_control",
                "input.remote",
                "calls.audio",
            ] {
                assert_eq!(
                    m.state(id),
                    Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless }),
                    "{id}"
                );
            }
        }
        // A server that keeps no clipboard doesn't take the phone's copies.
        let no_clip = server(&["core.ping", "device.ring", "files.transfer"]);
        assert_eq!(
            matrix_with(&phone, &no_clip, &HashMap::new()).state("clipboard.auto_phone_to_pc"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless })
        );
        // Its files switch still locks files as for any PC.
        let off = HashMap::from([("files".to_owned(), false)]);
        assert!(matches!(
            matrix_with(&phone, &server(SERVER), &off).state("files.send"),
            Some(FeatureState::Locked { .. })
        ));
    }

    #[test]
    fn a_pc_and_a_server_share_files_and_the_clipboard() {
        let caps: Vec<&str> =
            PC.iter().copied().chain(["device.battery", "device.ring", "clip.write", "link.open"]).collect();
        let windows = facts(DeviceKind::Desktop, "windows", "10.0.26200", PowerLevel::NotApplicable, &caps);
        let paths = [ConnectionPath::Lan];
        let toggles = HashMap::new();
        let on_pc = compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &windows,
                peer: &server(SERVER),
                paths: &paths,
                toggles: &toggles,
                peer_allows: None,
            },
        );
        for id in ["pc.ring", "pc.clipboard", "pc.files"] {
            assert_eq!(on_pc.state(id), Some(FeatureState::Available), "{id}");
        }
        // A server has no battery and no browser: hidden, not "update the app".
        for id in ["pc.battery", "pc.links"] {
            assert_eq!(
                on_pc.state(id),
                Some(FeatureState::Unsupported { reason: UnsupportedReason::Headless }),
                "{id}"
            );
        }
        // The server itself can still open a link on the PC and read its battery.
        let on_server = compute(
            DeviceId([4; 32]),
            MatrixInputs {
                local: &server(SERVER),
                peer: &windows,
                paths: &paths,
                toggles: &toggles,
                peer_allows: None,
            },
        );
        for id in ["pc.battery", "pc.ring", "pc.clipboard", "pc.files", "pc.links"] {
            assert_eq!(on_server.state(id), Some(FeatureState::Available), "{id}");
        }
        assert_eq!(UnsupportedReason::Headless.describe(), "headless");
    }

    #[test]
    fn linux_desktop_maps_to_desktop_role_and_matches_windows_feature_matrix() {
        let mut linux_pc = DeviceFacts::for_os("linux");
        assert_eq!(linux_pc.kind, DeviceKind::Desktop);
        assert_eq!(linux_pc.role(), Some(Role::Desktop));
        linux_pc.os_ver = "6.12".into();
        linux_pc.caps = PC.iter().map(|c| (*c).to_owned()).collect();

        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        let toggles = HashMap::new();
        let m_linux = matrix_with(&phone, &linux_pc, &toggles);
        let m_win = matrix_with(&phone, &pc(), &toggles);
        assert_eq!(m_linux, m_win);
    }

    #[test]
    fn os_versions_parse() {
        let f = facts(DeviceKind::Desktop, "windows", "10.0.26200.6584", PowerLevel::NotApplicable, &[]);
        assert_eq!(f.windows_build(), Some(26200));
        let f = facts(DeviceKind::Phone, "android", "12L", PowerLevel::Basic, &[]);
        assert_eq!(f.android_release(), Some(12));
        let f = facts(DeviceKind::Phone, "android", "beta", PowerLevel::Basic, &[]);
        assert_eq!(f.android_release(), None);
    }

    #[test]
    fn linux_unlock_requires_linux_capabilities_and_local_consent() {
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &[crate::linux_unlock::KEY]);
        let linux = facts(
            DeviceKind::Desktop,
            "linux",
            "test",
            PowerLevel::NotApplicable,
            &[crate::linux_unlock::PC],
        );
        let legacy = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &[crate::unlock::KEY]);
        let status = |peer, toggles| {
            compute(
                DeviceId([0; 32]),
                MatrixInputs {
                    local: &linux,
                    peer,
                    paths: &[ConnectionPath::Lan],
                    toggles,
                    peer_allows: None,
                },
            )
            .features["device.unlock"]
        };
        let disabled = HashMap::new();
        let enabled = HashMap::from([(crate::unlock::TOGGLE.to_owned(), true)]);

        assert!(matches!(status(&phone, &enabled), FeatureState::Available));
        assert!(matches!(status(&phone, &disabled), FeatureState::Locked { .. }));
        assert!(matches!(status(&legacy, &enabled), FeatureState::Locked { .. }));
    }

    #[test]
    fn sanitizes_announced_capabilities() {
        let caps = sanitize_capabilities(
            ["clip.write", "", "Bad.Upper", "has space", "a,b", "mirror.audio-v2_x", &"x".repeat(65)]
                .map(str::to_owned),
        );
        assert_eq!(caps.into_iter().collect::<Vec<_>>(), ["clip.write", "mirror.audio-v2_x"]);
        assert_eq!(sanitize_capabilities((0..1000).map(|i| format!("c{i}"))).len(), MAX_CAPABILITIES);
    }

    #[test]
    fn registry_is_consistent() {
        let mut ids = BTreeSet::new();
        for def in FEATURES {
            assert!(ids.insert(def.id), "duplicate feature {}", def.id);
            let partial = def.partial.map(|p| p.requires).unwrap_or(&[]);
            for req in def.requires.iter().chain(partial) {
                if let Requirement::DeviceToggle(t) = req {
                    assert!(toggle_default(t).is_some(), "{}: unknown toggle {t}", def.id);
                }
                if let Requirement::Cap { role: Role::Desktop, unlock: Unlock::Power(_), .. } = req {
                    panic!("{}: power levels only apply to phones", def.id);
                }
            }
        }
    }

    #[test]
    fn a_phone_and_a_tablet_get_the_android_pair_features() {
        let phone = facts(
            DeviceKind::Phone,
            "android",
            "16",
            PowerLevel::Basic,
            &[
                "device.ring",
                "device.battery",
                "notify.mirror",
                "notify.show",
                "clip.write",
                "files.transfer",
                "link.open",
            ],
        );
        let tablet = facts(
            DeviceKind::Tablet,
            "android",
            "15",
            PowerLevel::Basic,
            &["device.ring", "device.battery", "notify.show", "clip.write", "files.transfer", "link.open"],
        );
        let toggles = HashMap::new();
        let paths = [ConnectionPath::Lan];
        // On the tablet: the phone's notifications show here.
        let on_tablet = compute(
            DeviceId([1; 32]),
            MatrixInputs {
                local: &tablet,
                peer: &phone,
                paths: &paths,
                toggles: &toggles,
                peer_allows: None,
            },
        );
        for id in
            ["pair.battery", "pair.ring", "pair.notifications", "pair.clipboard", "pair.files", "pair.links"]
        {
            assert_eq!(on_tablet.state(id), Some(FeatureState::Available), "{id}");
        }
        // PC features don't apply to two Android devices.
        assert_eq!(
            on_tablet.state("device.find_phone"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
        );
        // On the phone: the tablet doesn't share its notifications (no notification
        // access there), so they can't show here until it's granted on the tablet.
        let on_phone = compute(
            DeviceId([2; 32]),
            MatrixInputs {
                local: &phone,
                peer: &tablet,
                paths: &paths,
                toggles: &toggles,
                peer_allows: None,
            },
        );
        assert!(matches!(
            on_phone.state("pair.notifications"),
            Some(FeatureState::Locked { upgrade }) if upgrade.action == UpgradeAction::GrantPermission(Permission::NotificationAccess)
        ));
        // Off for the device: locked behind its toggle.
        let off = HashMap::from([("clipboard".to_owned(), false)]);
        let no_clip = compute(
            DeviceId([1; 32]),
            MatrixInputs { local: &tablet, peer: &phone, paths: &paths, toggles: &off, peer_allows: None },
        );
        assert!(matches!(no_clip.state("pair.clipboard"), Some(FeatureState::Locked { .. })));

        // Control (#651): only a tablet that takes input (Elevated there).
        assert!(matches!(on_phone.state("pair.control"), Some(FeatureState::Locked { .. })));
        let elevated_tablet = facts(
            DeviceKind::Tablet,
            "android",
            "15",
            PowerLevel::Elevated,
            &[
                "device.ring",
                "device.battery",
                "notify.show",
                "clip.write",
                "files.transfer",
                "link.open",
                "input.inject",
            ],
        );
        let controls = compute(
            DeviceId([2; 32]),
            MatrixInputs {
                local: &phone,
                peer: &elevated_tablet,
                paths: &paths,
                toggles: &toggles,
                peer_allows: None,
            },
        );
        assert_eq!(controls.state("pair.control"), Some(FeatureState::Available));
    }

    #[test]
    fn two_pcs_get_the_pc_pair_features() {
        // What every PC offers (BASE_CAPABILITIES and the desktop app's own).
        let caps: Vec<&str> =
            PC.iter().copied().chain(["device.battery", "device.ring", "clip.write", "link.open"]).collect();
        let windows = facts(DeviceKind::Desktop, "windows", "10.0.26200", PowerLevel::NotApplicable, &caps);
        let mac = facts(DeviceKind::Laptop, "macos", "15.0", PowerLevel::NotApplicable, &caps);
        let paths = [ConnectionPath::Lan];
        let on_windows = compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &windows,
                peer: &mac,
                paths: &paths,
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        for id in ["pc.battery", "pc.ring", "pc.clipboard", "pc.files", "pc.links"] {
            assert_eq!(on_windows.state(id), Some(FeatureState::Available), "{id}");
        }
        // Phone features and phone-pair features don't apply between PCs.
        for id in ["device.find_phone", "clipboard.pc_to_phone", "pair.clipboard"] {
            assert_eq!(
                on_windows.state(id),
                Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds }),
                "{id}"
            );
        }
        // Off for the other PC: locked behind its toggle.
        let off = HashMap::from([("clipboard".to_owned(), false)]);
        let no_clip = compute(
            DeviceId([3; 32]),
            MatrixInputs { local: &windows, peer: &mac, paths: &paths, toggles: &off, peer_allows: None },
        );
        assert!(matches!(no_clip.state("pc.clipboard"), Some(FeatureState::Locked { .. })));
        // An older PC that doesn't take clipboards yet: an update unlocks it.
        let old: Vec<&str> = caps.iter().copied().filter(|c| *c != "clip.write").collect();
        let old_mac = facts(DeviceKind::Laptop, "macos", "15.0", PowerLevel::NotApplicable, &old);
        let with_old = compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &windows,
                peer: &old_mac,
                paths: &paths,
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        assert!(matches!(
            with_old.state("pc.clipboard"),
            Some(FeatureState::Locked { upgrade }) if upgrade.action == UpgradeAction::UpdateApp(Role::Desktop)
        ));
        // Links (#731): what the other PC offers decides, not a switch here.
        // Its own `links` switch for this PC is checked when a link arrives.
        let off = HashMap::from([("links".to_owned(), false)]);
        let links_off_here = compute(
            DeviceId([3; 32]),
            MatrixInputs { local: &windows, peer: &mac, paths: &paths, toggles: &off, peer_allows: None },
        );
        assert_eq!(links_off_here.state("pc.links"), Some(FeatureState::Available));
        let no_links: Vec<&str> = caps.iter().copied().filter(|c| *c != "link.open").collect();
        let no_links_mac = facts(DeviceKind::Laptop, "macos", "15.0", PowerLevel::NotApplicable, &no_links);
        let without_links = compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &windows,
                peer: &no_links_mac,
                paths: &paths,
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        assert!(matches!(
            without_links.state("pc.links"),
            Some(FeatureState::Locked { upgrade }) if upgrade.action == UpgradeAction::UpdateApp(Role::Desktop)
        ));
        // A phone paired with a PC has no PC-pair links: it uses its own.
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        let with_phone = compute(
            DeviceId([3; 32]),
            MatrixInputs {
                local: &windows,
                peer: &phone,
                paths: &paths,
                toggles: &HashMap::new(),
                peer_allows: None,
            },
        );
        assert_eq!(
            with_phone.state("pc.links"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
        );
    }

    #[test]
    fn a_phone_and_a_pc_have_no_pc_pair_features() {
        let matrix = matrix(&facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE));
        assert_eq!(
            matrix.state("pc.files"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
        );
    }

    #[test]
    fn a_phone_and_a_pc_have_no_android_pair_features() {
        let matrix = matrix_with(
            &facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE),
            &pc(),
            &HashMap::new(),
        );
        assert_eq!(
            matrix.state("pair.ring"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds })
        );
        assert_eq!(matrix.state("device.find_phone"), Some(FeatureState::Available));
    }

    #[test]
    fn macos_desktop_matrix_reflects_supported_and_unsupported_features() {
        const MAC_DESKTOP: &[&str] = &[
            "core.ping",
            "device.battery",
            "device.ring",
            "files.transfer",
            "clip.image",
            "media.remote",
            "link.open",
            "task.notify",
            "camera.continuity",
            "pc.power",
            "photos.show",
            "calls.show",
            "contacts.show",
            "sms.show",
            "toggles.show",
        ];
        let mac = facts(DeviceKind::Desktop, "macos", "15.0", PowerLevel::NotApplicable, MAC_DESKTOP);
        let mut phone_caps = BASIC_PHONE.to_vec();
        phone_caps.extend(["link.open", "storage.read", "storage.write"]);
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Elevated, &phone_caps);
        let m = matrix_with(&phone, &mac, &HashMap::new());

        // Supported macOS features are Available:
        assert_eq!(m.state("device.find_phone"), Some(FeatureState::Available));
        assert_eq!(m.state("device.battery"), Some(FeatureState::Available));
        assert_eq!(m.state("device.pc_actions"), Some(FeatureState::Available));
        assert_eq!(m.state("device.links_to_pc"), Some(FeatureState::Available));
        assert_eq!(m.state("device.links_to_phone"), Some(FeatureState::Available));
        assert_eq!(m.state("camera.continuity"), Some(FeatureState::Available));
        assert_eq!(m.state("files.send"), Some(FeatureState::Available));
        assert_eq!(m.state("files.recent_photos"), Some(FeatureState::Available));
        assert_eq!(m.state("calls.alerts"), Some(FeatureState::Available));
        assert_eq!(m.state("contacts.read"), Some(FeatureState::Available));
        assert_eq!(m.state("toggles.volume"), Some(FeatureState::Available));
        assert_eq!(m.state("clipboard.pc_to_phone"), Some(FeatureState::Available));

        // Unsupported macOS features are NOT Available:
        assert_eq!(
            m.state("mirroring.view"),
            Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
        );
        assert_ne!(m.state("mirroring.control"), Some(FeatureState::Available));
        assert_ne!(m.state("mirroring.app_windows"), Some(FeatureState::Available));
        assert_ne!(m.state("mirroring.audio"), Some(FeatureState::Available));
        assert_eq!(
            m.state("media.pc_control"),
            Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
        );
        // With default toggles, storage is opt-in (toggle off):
        assert_eq!(
            m.state("files.storage"),
            Some(locked(UpgradeAction::EnableDeviceToggle("storage"), Effort::Instant))
        );
        // With storage toggle enabled, missing desktop("storage.mount") locks behind UpdateApp:
        let toggles_with_storage = HashMap::from([("storage".to_owned(), true)]);
        let m_storage = matrix_with(&phone, &mac, &toggles_with_storage);
        assert_eq!(
            m_storage.state("files.storage"),
            Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
        );
        // Browsing the phone's folders needs only the phone's side and the toggle.
        assert_eq!(
            m.state("files.browse_phone"),
            Some(locked(UpgradeAction::EnableDeviceToggle("storage"), Effort::Instant))
        );
        assert_eq!(m_storage.state("files.browse_phone"), Some(FeatureState::Available));
        assert_eq!(
            m.state("camera.webcam"),
            Some(locked(UpgradeAction::EnableAddon("vcam"), Effort::Minutes(1)))
        );
    }

    #[test]
    fn a_phone_switch_locks_the_pc_side_only_once_the_phone_says_so() {
        let mut phone_caps = BASIC_PHONE.to_vec();
        phone_caps.extend(["storage.read", "storage.write", "mic.stream", "link.open"]);
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &phone_caps);
        let mut pc_caps = PC.to_vec();
        pc_caps.extend(["storage.mount", "mic.listen"]);
        let pc = facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &pc_caps);
        let toggles: HashMap<String, bool> = [("storage".to_owned(), true)].into();
        let paths = [ConnectionPath::Lan];
        let on_pc = |allows: Option<&BTreeSet<String>>| {
            compute(
                DeviceId([7; 32]),
                MatrixInputs {
                    local: &pc,
                    peer: &phone,
                    paths: &paths,
                    toggles: &toggles,
                    peer_allows: allows,
                },
            )
        };
        // A 0.1.6 phone never says: nothing is claimed.
        assert_eq!(on_pc(None).state("files.storage"), Some(FeatureState::Available));
        // A 0.1.7 phone that hasn't allowed this PC to browse its storage.
        let allows: BTreeSet<String> = ["mic".to_owned(), "links".to_owned()].into();
        let m = on_pc(Some(&allows));
        assert_eq!(
            m.state("files.storage"),
            Some(locked(UpgradeAction::AllowOnPhone("storage"), Effort::Instant))
        );
        assert_eq!(
            m.state("files.browse_phone"),
            Some(locked(UpgradeAction::AllowOnPhone("storage"), Effort::Instant))
        );
        assert_eq!(m.state("media.phone_mic"), Some(FeatureState::Available));
        assert_eq!(m.state("device.links_to_phone"), Some(FeatureState::Available));
        assert_eq!(UpgradeAction::AllowOnPhone("storage").describe(), ("allowOnPhone", "storage".to_owned()));
        // Waiting on the phone comes first, whether this PC's switch is on or off.
        let off: HashMap<String, bool> = HashMap::new();
        let m = compute(
            DeviceId([7; 32]),
            MatrixInputs {
                local: &pc,
                peer: &phone,
                paths: &paths,
                toggles: &off,
                peer_allows: Some(&allows),
            },
        );
        assert_eq!(
            m.state("files.storage"),
            Some(locked(UpgradeAction::AllowOnPhone("storage"), Effort::Instant))
        );
        // On the phone, the phone's own switch decides, whatever the PC says.
        let phone_side = compute(
            DeviceId([7; 32]),
            MatrixInputs {
                local: &phone,
                peer: &pc,
                paths: &paths,
                toggles: &toggles,
                peer_allows: Some(&BTreeSet::new()),
            },
        );
        assert_eq!(phone_side.state("media.phone_mic"), Some(FeatureState::Available));
    }

    #[test]
    fn announced_allows_keep_known_switches_only() {
        let kept =
            sanitize_allows(["storage".to_owned(), "nope".to_owned(), String::new(), "mic".to_owned()]);
        assert_eq!(kept.into_iter().collect::<Vec<_>>(), ["mic", "storage"]);
    }

    #[test]
    fn a_phone_permission_counts_as_allowed_from_its_capabilities() {
        assert!(phone_permissions(&BTreeSet::new()).is_empty(), "never connected: nothing claimed");
        let caps: BTreeSet<String> =
            ["notify.mirror", "call.state", "photos.read"].iter().map(|c| (*c).to_owned()).collect();
        let perms: HashMap<Permission, bool> = phone_permissions(&caps).into_iter().collect();
        assert_eq!(perms.get(&Permission::NotificationAccess), Some(&true));
        assert_eq!(perms.get(&Permission::Phone), Some(&true));
        assert_eq!(perms.get(&Permission::Contacts), Some(&false));
        assert_eq!(perms.get(&Permission::Sms), Some(&false));
        assert_eq!(perms.len(), PERMISSION_CAPS.len());
    }

    /// Every capability named in PERMISSION_CAPS unlocks with that
    /// permission somewhere in the registry, so the two can't drift apart.
    #[test]
    fn permission_caps_match_the_registry() {
        for (perm, ids) in PERMISSION_CAPS {
            for id in *ids {
                let unlocked_by = FEATURES.iter().flat_map(|f| f.requires.iter()).find_map(|r| match r {
                    Requirement::Cap { role: Role::Phone, id: cap, unlock: Unlock::Permission(p) }
                        if cap == id =>
                    {
                        Some(*p)
                    }
                    _ => None,
                });
                assert_eq!(unlocked_by, Some(*perm), "{id}");
            }
        }
    }

    /// A HarmonyOS 5+ phone whose system won't run Assist (#541): control
    /// from the PC is explained, not offered as an upgrade.
    #[test]
    fn assist_blocked_phone_says_why_it_cant_be_controlled() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.extend(["os.harmony", "input.assist_blocked"]);
        let m = matrix(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps));
        assert_eq!(
            m.state("mirroring.control"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::HarmonyOs })
        );
        assert_eq!(UnsupportedReason::HarmonyOs.describe(), "harmonyos");
        // Viewing still works, and features that don't need Assist are untouched.
        assert_eq!(m.state("mirroring.view"), Some(FeatureState::Available));
        assert_eq!(
            m.state("mirroring.app_windows"),
            Some(locked(UpgradeAction::RaisePower(PowerLevel::Elevated), Effort::Minutes(2)))
        );
        // The phone's own matrix agrees.
        let phone = facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps);
        let paths = [ConnectionPath::Lan];
        let toggles = HashMap::new();
        let own = compute(
            DeviceId([8; 32]),
            MatrixInputs { local: &phone, peer: &pc(), paths: &paths, toggles: &toggles, peer_allows: None },
        );
        assert_eq!(own.state("mirroring.control"), m.state("mirroring.control"));
    }

    /// The HarmonyOS cap alone changes nothing (HarmonyOS 4 runs Assist as
    /// Android does), and input that works anyway (Elevated) wins.
    #[test]
    fn harmony_phone_keeps_control_where_it_works() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("os.harmony");
        let m = matrix(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps));
        assert_eq!(
            m.state("mirroring.control"),
            Some(locked(UpgradeAction::RaisePower(PowerLevel::Assist), Effort::Minutes(1)))
        );

        caps.extend(["input.assist_blocked", "mirror.input"]);
        let m = matrix(&facts(DeviceKind::Phone, "android", "12", PowerLevel::Elevated, &caps));
        assert_eq!(m.state("mirroring.control"), Some(FeatureState::Available));
    }

    /// Mirroring switched off for the phone: still Unsupported, since turning
    /// the switch on wouldn't make control work.
    #[test]
    fn assist_blocked_wins_over_a_switch_that_is_off() {
        let mut caps = BASIC_PHONE.to_vec();
        caps.push("input.assist_blocked");
        let toggles = HashMap::from([("mirroring".to_owned(), false)]);
        let m = matrix_with(
            &facts(DeviceKind::Phone, "android", "12", PowerLevel::Basic, &caps),
            &pc(),
            &toggles,
        );
        assert_eq!(
            m.state("mirroring.control"),
            Some(FeatureState::Unsupported { reason: UnsupportedReason::HarmonyOs })
        );
    }

    #[test]
    fn restart_and_screen_off_work_only_with_a_pc_that_offers_them() {
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);
        let older = facts(DeviceKind::Desktop, "linux", "6.12", PowerLevel::NotApplicable, &["pc.power"]);
        let m = matrix_with(&phone, &older, &HashMap::new());
        assert_eq!(m.state("device.pc_actions"), Some(FeatureState::Available));
        for id in ["device.pc_restart", "device.pc_screen_off"] {
            assert_eq!(
                m.state(id),
                Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2))),
                "{id}"
            );
        }

        let offers = facts(
            DeviceKind::Desktop,
            "linux",
            "6.12",
            PowerLevel::NotApplicable,
            &["pc.power", crate::PC_RESTART, crate::PC_SCREEN_OFF],
        );
        let m = matrix_with(&phone, &offers, &HashMap::new());
        assert_eq!(m.state("device.pc_restart"), Some(FeatureState::Available));
        assert_eq!(m.state("device.pc_screen_off"), Some(FeatureState::Available));

        // PC actions turned off for this phone turn both off too.
        let off = HashMap::from([("pc_actions".to_owned(), false)]);
        let m = matrix_with(&phone, &offers, &off);
        for id in ["device.pc_restart", "device.pc_screen_off"] {
            assert_eq!(
                m.state(id),
                Some(locked(UpgradeAction::EnableDeviceToggle("pc_actions"), Effort::Instant)),
                "{id}"
            );
        }
    }

    #[test]
    fn phone_screen_as_webcam_needs_a_pc_with_camera_screen_and_both_toggles() {
        let mut new_pc_caps = PC.to_vec();
        new_pc_caps.push(crate::WEBCAM_SCREEN);
        let new_pc =
            facts(DeviceKind::Laptop, "windows", "10.0.26200", PowerLevel::NotApplicable, &new_pc_caps);
        // A 0.1.6 phone: it shares its screen (`mirror.capture`) and knows
        // nothing of `camera.screen`, which it doesn't need.
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, BASIC_PHONE);

        // A PC without `camera.screen` (0.1.6) doesn't offer it.
        let m = matrix_with(&phone, &pc(), &HashMap::new());
        assert_eq!(
            m.state("camera.webcam_screen"),
            Some(locked(UpgradeAction::UpdateApp(Role::Desktop), Effort::Minutes(2)))
        );

        let m = matrix_with(&phone, &new_pc, &HashMap::new());
        assert_eq!(m.state("camera.webcam_screen"), Some(FeatureState::Available));

        // A phone that can't share its screen.
        let caps: Vec<&str> = BASIC_PHONE.iter().copied().filter(|c| *c != "mirror.capture").collect();
        let no_capture = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps);
        let m = matrix_with(&no_capture, &new_pc, &HashMap::new());
        assert_eq!(
            m.state("camera.webcam_screen"),
            Some(locked(UpgradeAction::UpdateApp(Role::Phone), Effort::Minutes(2)))
        );

        let webcam_off = HashMap::from([("webcam".to_owned(), false)]);
        let m = matrix_with(&phone, &new_pc, &webcam_off);
        assert_eq!(
            m.state("camera.webcam_screen"),
            Some(locked(UpgradeAction::EnableDeviceToggle("webcam"), Effort::Instant))
        );

        let mirroring_off = HashMap::from([("mirroring".to_owned(), false)]);
        let m = matrix_with(&phone, &new_pc, &mirroring_off);
        assert_eq!(
            m.state("camera.webcam_screen"),
            Some(locked(UpgradeAction::EnableDeviceToggle("mirroring"), Effort::Instant))
        );
    }

    // ---- Pins (W0-CAP-PIN): the exact capability IDs as of this version ----
    //
    // Golden lists, written out by hand, of what the core announces for each
    // kind of device and what the registry asks of each side. Renaming,
    // adding, dropping or moving one ID fails them. None of these lists
    // depends on the OS the core is built for (no `cfg(target_os)` touches
    // them), so the same lists hold on Windows, macOS, Linux and Android; what
    // differs by OS is the peer's OS at run time, pinned below per PC OS.

    /// Fails with the actual lines, ready to paste, when they differ.
    fn assert_lines(what: &str, actual: &[String], expected: &[&str]) {
        if actual != expected {
            let pasted: String = actual.iter().map(|l| format!("            {l:?},\n")).collect();
            panic!("{what} changed; it is now:\n{pasted}");
        }
    }

    fn local_state(kind: DeviceKind, os: &str, adb: bool, extra: &[&str]) -> crate::node::LocalState {
        crate::node::LocalState {
            app_version: "0.0.0-test".into(),
            device: DeviceInfo {
                name: "Test".into(),
                kind,
                os: os.into(),
                os_ver: String::new(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            install_key: None,
            power: PowerLevel::NotApplicable,
            extra_capabilities: extra.iter().map(|c| (*c).to_owned()).collect(),
            battery: None,
            adb,
        }
    }

    #[test]
    fn pinned_capabilities_each_kind_of_device_announces() {
        const PHONE: &[&str] = &[
            "core.ping",
            "device.battery",
            "device.ring",
            "files.transfer",
            "clip.image",
            "clip.no_history",
            "media.remote",
            "link.open",
            "task.notify",
            "update.hint",
            "mirror.pace",
            "diag.report",
            "diag.link",
            "notify.hide",
            "notify.posted.same_pictures",
            "chat.messages",
            "beacon.rotating",
            "proximity",
            "beacon.proximity",
            "beacon.uuid",
            "proximity.ask",
        ];
        const PC: &[&str] = &[
            "core.ping",
            "device.battery",
            "device.ring",
            "files.transfer",
            "clip.image",
            "clip.no_history",
            "media.remote",
            "link.open",
            "task.notify",
            "update.hint",
            "mirror.pace",
            "diag.report",
            "diag.link",
            "notify.hide",
            "notify.posted.same_pictures",
            "chat.messages",
            "camera.continuity",
            "proximity",
        ];
        const SERVER: &[&str] = &["core.ping", "device.ring", "files.transfer", "update.hint", "diag.link"];
        let with = |base: &[&str], more: &[&str]| -> Vec<String> {
            base.iter().chain(more).map(|c| (*c).to_owned()).collect()
        };
        // (case, kind, os, adb, extras, expected)
        type Case<'a> = (&'a str, DeviceKind, &'a str, bool, &'a [&'a str], Vec<String>);
        let cases: &[Case<'_>] = &[
            ("phone", DeviceKind::Phone, "android", false, &[], with(PHONE, &[])),
            ("tablet", DeviceKind::Tablet, "android", false, &[], with(PHONE, &[])),
            ("unknown kind on android", DeviceKind::Unknown, "android", false, &[], with(PC, &[])),
            ("windows desktop", DeviceKind::Desktop, "windows", false, &[], with(PC, &[])),
            ("macos laptop", DeviceKind::Laptop, "macos", false, &[], with(PC, &[])),
            ("linux desktop", DeviceKind::Desktop, "linux", false, &[], with(PC, &[])),
            ("unknown kind on linux", DeviceKind::Unknown, "linux", false, &[], with(PC, &[])),
            ("linux server", DeviceKind::Server, "linux", false, &[], with(SERVER, &[])),
            // Watching adb for USB phones adds the Elevated-over-USB capability.
            ("pc watching adb", DeviceKind::Desktop, "windows", true, &[], with(PC, &["elevated.usb"])),
            // The app's own extras follow, once each.
            (
                "pc with extras",
                DeviceKind::Desktop,
                "windows",
                false,
                &["camera.continuity", "media.control", "media.control"],
                with(PC, &["media.control"]),
            ),
        ];
        for (what, kind, os, adb, extra, expected) in cases {
            let state = local_state(*kind, os, *adb, extra);
            let caps = state.capabilities();
            let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
            assert_lines(what, &caps, &expected);
            for cap in &caps {
                assert!(state.offers(cap), "{what}: offers {cap}");
            }
        }
        // What a node starts with unless the app says otherwise (`NodeConfig::new`).
        let config = crate::NodeConfig::new(
            "data",
            local_state(DeviceKind::Desktop, "windows", false, &[]).device,
            "0",
        );
        assert_lines("NodeConfig default extras", &config.capabilities, &["camera.continuity"]);
    }

    /// One line per feature: the capability IDs it asks of each side, and of
    /// its weaker partial set after `|`.
    fn registry_lines(list: &[FeatureDef]) -> Vec<String> {
        list.iter()
            .map(|def| {
                let mut line = format!("{}:{}", def.id, requirement_caps(def.requires));
                if let Some(partial) = def.partial {
                    line.push_str(&format!(" | {}:{}", partial.limit, requirement_caps(partial.requires)));
                }
                line
            })
            .collect()
    }

    fn requirement_caps(requires: &[Requirement]) -> String {
        requires
            .iter()
            .filter_map(|req| match *req {
                Requirement::Cap { role: Role::Phone, id, .. } => Some(format!(" phone={id}")),
                Requirement::Cap { role: Role::Desktop, id, .. } => Some(format!(" desktop={id}")),
                Requirement::Peer { id, .. } => Some(format!(" peer={id}")),
                Requirement::Here { id, .. } => Some(format!(" here={id}")),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn pinned_capabilities_the_registry_asks_of_each_side() {
        assert_lines(
            "FEATURES",
            &registry_lines(FEATURES),
            &[
                "device.find_phone: phone=device.ring",
                "device.battery: phone=device.battery",
                "device.unlock: phone=unlock.key desktop=unlock.pc",
                "device.unlock_from_phone: phone=unlock.key desktop=unlock.pc.from-phone",
                "device.pc_actions: desktop=pc.power",
                "device.pc_hibernate: desktop=pc.power.hibernate",
                "device.pc_shutdown: desktop=pc.power.shutdown",
                "device.pc_restart: desktop=pc.power.restart",
                "device.pc_screen_off: desktop=pc.power.screen-off",
                "device.links_to_pc: desktop=link.open",
                "device.links_to_phone: phone=link.open",
                "toggles.dnd: phone=toggles.dnd desktop=toggles.show",
                "toggles.ringer: phone=toggles.ringer phone=toggles.dnd desktop=toggles.show | toggles.limit.silent: phone=toggles.ringer desktop=toggles.show",
                "toggles.flashlight: phone=toggles.flashlight desktop=toggles.show",
                "toggles.volume: phone=toggles.volume desktop=toggles.show",
                "toggles.brightness: phone=toggles.brightness desktop=toggles.show",
                "toggles.wifi: phone=toggles.wifi desktop=toggles.show",
                "toggles.bluetooth: phone=toggles.bluetooth desktop=toggles.show",
                "toggles.location: phone=toggles.location desktop=toggles.show",
                "notifications.mirror: phone=notify.mirror",
                "notifications.reply: phone=notify.reply",
                "notifications.sensitive: phone=notify.sensitive",
                "messages.sms: phone=sms.read phone=sms.send",
                "messages.backup: phone=backup.read desktop=backup.show",
                "calls.alerts: phone=call.state",
                "calls.control: phone=call.state phone=call.control",
                "calls.log: phone=call.log",
                "calls.dial: phone=call.dial",
                "calls.audio: phone=call.control phone=call.audio",
                "calls.audio_test: phone=call.audio.test",
                "contacts.read: phone=contacts.read",
                "clipboard.pc_to_phone: phone=clip.write",
                "clipboard.auto_phone_to_pc: phone=clip.read.auto | clipboard.limit.manual: phone=clip.share",
                "files.send: phone=files.transfer desktop=files.transfer",
                "files.recent_photos: phone=photos.read",
                "files.recordings: phone=files.transfer desktop=recorder",
                "files.storage: phone=storage.read phone=storage.write desktop=storage.mount",
                "files.browse_phone: phone=storage.read",
                "mirroring.view: phone=mirror.capture desktop=mirror.view",
                "mirror.windows: desktop=mirror.windows phone=mirror.view",
                "mirror.camera: desktop=mirror.camera phone=mirror.view",
                "mirroring.control: phone=mirror.capture phone=mirror.input desktop=mirror.view",
                "mirroring.app_windows: phone=mirror.virtual_display desktop=mirror.view",
                "mirroring.audio: phone=mirror.audio desktop=mirror.listen | mirroring.limit.audio_some_apps: phone=mirror.audio.playback desktop=mirror.listen",
                "mirroring.app_uninstall: phone=mirror.apps.uninstall",
                "mirroring.app_manage: phone=mirror.apps.manage",
                "mirroring.app_list_all: phone=mirror.apps.all",
                "mirroring.key_mapping: phone=mirror.capture phone=mirror.touch.multi desktop=mirror.view",
                "mirroring.sound_from_phone: phone=mirror.sound desktop=mirror.listen.ask",
                "mirroring.sound: phone=mirror.sound desktop=mirror.listen",
                "media.phone_control: phone=media.control desktop=media.remote",
                "media.pc_control: desktop=media.control phone=media.remote",
                "media.play_on_phone: desktop=media.stream phone=media.watch",
                "media.pc_audio: desktop=pc.audio",
                "camera.webcam: phone=camera.stream desktop=camera.virtual desktop=addon.vcam",
                "camera.webcam_screen: phone=mirror.capture desktop=camera.screen desktop=camera.virtual desktop=mirror.view",
                "media.phone_mic: phone=mic.stream desktop=mic.listen",
                "camera.continuity: phone=camera.capture desktop=camera.continuity",
                "input.remote: desktop=input.inject",
                "input.gamepad: desktop=input.gamepad",
                "input.gestures: desktop=input.gestures",
                "input.magnifier: desktop=input.magnifier",
                "input.deck: desktop=deck.actions",
                "input.pen: desktop=mirror.pen",
                "remote.pc_files: desktop=files.browse",
            ],
        );
        // `device.unlock` with a Linux PC asks these instead (`evaluate`).
        let linux_unlock =
            vec![format!("device.unlock on linux:{}", requirement_caps(LINUX_UNLOCK_REQUIREMENTS))];
        assert_lines(
            "LINUX_UNLOCK_REQUIREMENTS",
            &linux_unlock,
            &["device.unlock on linux: phone=unlock.linux.key desktop=unlock.linux.pc"],
        );
        assert_lines(
            "ANDROID_PAIR_FEATURES",
            &registry_lines(ANDROID_PAIR_FEATURES),
            &[
                "pair.battery: peer=device.battery",
                "pair.ring: peer=device.ring",
                "pair.notifications: peer=notify.mirror here=notify.show",
                "pair.clipboard: peer=clip.write",
                "pair.files: peer=files.transfer",
                "pair.links: peer=link.open",
                "pair.control: peer=input.inject",
            ],
        );
        assert_lines(
            "DESKTOP_PAIR_FEATURES",
            &registry_lines(DESKTOP_PAIR_FEATURES),
            &[
                "pc.battery: peer=device.battery",
                "pc.ring: peer=device.ring",
                "pc.clipboard: peer=clip.write",
                "pc.files: peer=files.transfer",
                "pc.links: peer=link.open",
            ],
        );
        let headless: Vec<String> = HEADLESS_FEATURES
            .iter()
            .map(|(id, cap)| format!("{id}: server={}", cap.unwrap_or("-")))
            .collect();
        assert_lines(
            "HEADLESS_FEATURES",
            &headless,
            &[
                "device.find_phone: server=-",
                "device.battery: server=-",
                "device.links_to_phone: server=-",
                "clipboard.pc_to_phone: server=-",
                "clipboard.auto_phone_to_pc: server=clip.write",
                "files.send: server=-",
            ],
        );
        let permissions: Vec<String> =
            PERMISSION_CAPS.iter().map(|(p, ids)| format!("{}: {}", p.as_str(), ids.join(","))).collect();
        assert_lines(
            "PERMISSION_CAPS",
            &permissions,
            &[
                "notification_access: notify.mirror,notify.reply,media.control",
                "phone: call.state,call.control,call.log,call.dial",
                "contacts: contacts.read",
                "sms: sms.read,sms.send",
                "photos: photos.read",
                "storage: storage.read,storage.write",
                "camera: camera.stream",
                "dnd_access: toggles.dnd",
                "write_settings: toggles.brightness",
            ],
        );
    }

    /// The states of `list`'s features, one line per state with its features.
    fn state_lines(m: &CapabilityMatrix, list: &[FeatureDef]) -> Vec<String> {
        let mut by_state: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for def in list {
            let state = match m.state(def.id).expect("every feature has a state") {
                FeatureState::Available => "available".to_owned(),
                FeatureState::Partial { limit, upgrade } => {
                    format!("partial {limit} {:?}", upgrade.map(|u| u.action))
                }
                FeatureState::Locked { upgrade } => format!("locked {:?}", upgrade.action),
                FeatureState::Unsupported { reason } => format!("unsupported {reason:?}"),
            };
            by_state.entry(state).or_default().push(def.id);
        }
        by_state.into_iter().map(|(state, ids)| format!("{state}: {}", ids.join(" "))).collect()
    }

    /// A peer that announced no capabilities at all (an old app, or one not
    /// heard from yet): nothing is claimed for it, and each PC OS shows the
    /// same phone the states below.
    #[test]
    fn pinned_states_for_a_peer_that_announced_nothing() {
        assert!(sanitize_capabilities(Vec::<String>::new()).is_empty());
        assert!(phone_permissions(&BTreeSet::new()).is_empty());

        // The same on every PC OS.
        const SILENT_PHONE_ON_A_PC: &[&str] = &[
            "available: device.links_to_pc",
            "locked EnableDeviceToggle(\"backup\"): messages.backup",
            "locked EnableDeviceToggle(\"unlock\"): device.unlock device.unlock_from_phone",
            "locked EnablePath(Relay): remote.pc_files",
            "locked GrantPermission(Camera): camera.webcam camera.continuity",
            "locked GrantPermission(Contacts): contacts.read",
            "locked GrantPermission(DoNotDisturb): toggles.dnd toggles.ringer",
            "locked GrantPermission(NotificationAccess): notifications.mirror notifications.reply media.phone_control",
            "locked GrantPermission(Phone): calls.alerts calls.control calls.log calls.dial calls.audio",
            "locked GrantPermission(Photos): files.recent_photos",
            "locked GrantPermission(Sms): messages.sms",
            "locked GrantPermission(Storage): files.storage files.browse_phone",
            "locked GrantPermission(WriteSettings): toggles.brightness",
            "locked RaisePower(Assist): mirroring.control",
            "locked RaisePower(Elevated): toggles.wifi toggles.bluetooth toggles.location notifications.sensitive clipboard.auto_phone_to_pc mirroring.app_windows mirroring.audio mirroring.app_uninstall mirroring.app_manage mirroring.app_list_all",
            "locked UpdateApp(Desktop): device.pc_actions device.pc_hibernate device.pc_shutdown device.pc_restart device.pc_screen_off mirror.windows mirror.camera media.pc_control media.play_on_phone media.pc_audio input.remote input.gamepad input.gestures input.magnifier input.deck input.pen",
            "locked UpdateApp(Phone): device.find_phone device.battery device.links_to_phone toggles.volume calls.audio_test clipboard.pc_to_phone files.send files.recordings mirroring.view mirroring.key_mapping mirroring.sound_from_phone mirroring.sound camera.webcam_screen media.phone_mic",
            "unsupported NotOnThisDevice: toggles.flashlight",
        ];
        let silent_phone = facts(DeviceKind::Phone, "android", "", PowerLevel::Basic, &[]);
        for (os, os_ver) in [("windows", "10.0.26200"), ("macos", "15.0"), ("linux", "6.12")] {
            let kind = if os == "macos" { DeviceKind::Laptop } else { DeviceKind::Desktop };
            let announced = local_state(kind, os, false, &[]).capabilities();
            let caps: Vec<&str> = announced.iter().map(String::as_str).collect();
            let pc = facts(kind, os, os_ver, PowerLevel::NotApplicable, &caps);
            let m = matrix_with(&silent_phone, &pc, &HashMap::new());
            assert_lines(
                &format!("a silent phone seen from {os}"),
                &state_lines(&m, FEATURES),
                SILENT_PHONE_ON_A_PC,
            );
        }

        let announced = local_state(DeviceKind::Phone, "android", false, &[]).capabilities();
        let caps: Vec<&str> = announced.iter().map(String::as_str).collect();
        let phone = facts(DeviceKind::Phone, "android", "16", PowerLevel::Basic, &caps);
        // The same whatever OS the silent PC says it runs.
        const SILENT_PC_ON_A_PHONE: &[&str] = &[
            "available: device.find_phone device.battery device.links_to_phone",
            "locked EnableDeviceToggle(\"backup\"): messages.backup",
            "locked EnableDeviceToggle(\"unlock\"): device.unlock device.unlock_from_phone",
            "locked EnablePath(Relay): remote.pc_files",
            "locked GrantPermission(Camera): camera.webcam camera.continuity",
            "locked GrantPermission(Contacts): contacts.read",
            "locked GrantPermission(DoNotDisturb): toggles.dnd toggles.ringer",
            "locked GrantPermission(NotificationAccess): notifications.mirror notifications.reply media.phone_control",
            "locked GrantPermission(Phone): calls.alerts calls.control calls.log calls.dial calls.audio",
            "locked GrantPermission(Photos): files.recent_photos",
            "locked GrantPermission(Sms): messages.sms",
            "locked GrantPermission(Storage): files.storage files.browse_phone",
            "locked GrantPermission(WriteSettings): toggles.brightness",
            "locked RaisePower(Assist): mirroring.control",
            "locked RaisePower(Elevated): toggles.wifi toggles.bluetooth toggles.location notifications.sensitive clipboard.auto_phone_to_pc mirroring.app_windows mirroring.audio mirroring.app_uninstall mirroring.app_manage mirroring.app_list_all",
            "locked UpdateApp(Desktop): device.pc_actions device.pc_hibernate device.pc_shutdown device.pc_restart device.pc_screen_off device.links_to_pc files.send files.recordings mirror.windows mirror.camera media.pc_control media.play_on_phone media.pc_audio input.remote input.gamepad input.gestures input.magnifier input.deck input.pen",
            "locked UpdateApp(Phone): toggles.volume calls.audio_test clipboard.pc_to_phone mirroring.view mirroring.key_mapping mirroring.sound_from_phone mirroring.sound camera.webcam_screen media.phone_mic",
            "unsupported NotOnThisDevice: toggles.flashlight",
        ];
        for os in ["windows", "macos", "linux"] {
            let silent_pc = facts(DeviceKind::Desktop, os, "", PowerLevel::NotApplicable, &[]);
            let paths = [ConnectionPath::Lan];
            let m = compute(
                DeviceId([8; 32]),
                MatrixInputs {
                    local: &phone,
                    peer: &silent_pc,
                    paths: &paths,
                    toggles: &HashMap::new(),
                    peer_allows: None,
                },
            );
            assert_lines(
                &format!("a silent {os} PC seen from a phone"),
                &state_lines(&m, FEATURES),
                SILENT_PC_ON_A_PHONE,
            );
        }
    }
}
