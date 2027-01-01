// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Connection Doctor: why a phone can't reach this PC, in plain words,
//! and a button to fix what can be fixed from here (the firewall, the
//! network's profile, reconnecting).
//!
//! Checks run on a worker thread (they ask the OS a few slow questions)
//! and come back as a list for the UI.

use crate::i18n::tr;
use nectarlink_core::{ConnectionPath, LinkState, LinkTest, ThroughputSkipped};
use serde::Serialize;

use crate::{
    core_host,
    phone_install::{self, Cable, PhoneState},
    platform::doctor as windows_checks,
};

/// How a check came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok,
    /// Nothing's wrong: something the user may not need, or turned off.
    Info,
    Warn,
    Fail,
}

/// One finding, as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: String,
    pub outcome: Outcome,
    pub title: String,
    pub detail: String,
    /// What the fix button does (see [`fix`]), if there's one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<&'static str>,
}

/// One paired device's connection state and discovery diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFact {
    pub name: String,
    /// Another PC: what's said about the phone's app and battery settings isn't for it.
    pub is_pc: bool,
    pub model: Option<String>,
    pub os: String,
    pub link: LinkState,
    pub mdns_seen_ago_secs: Option<u64>,
    /// The addresses it last announced over mDNS.
    pub mdns_addrs: Vec<std::net::SocketAddr>,
    pub dial_failures: u32,
    /// Whether this PC reconnects to it by itself (off after Disconnect or
    /// Stop reconnecting on Home).
    pub reconnect: bool,
    /// The phone turned this PC away the last time it dialed: reconnecting
    /// to this PC is off on the phone.
    pub declined_by_peer: bool,
    /// It turned this PC away because this PC was removed there.
    pub removed_by_peer: bool,
    /// Whether it's only reached over Bluetooth, here or as it's set there.
    pub bluetooth_only: crate::state::BluetoothOnly,
    /// Whether it sleeps whenever its app isn't open, as an iPhone does, and
    /// whether it's asleep now.
    pub sleeps: bool,
    pub asleep: bool,
    /// It's this PC's router: the PC is on its hotspot, with no router in
    /// between that could keep the two apart.
    pub is_router: bool,
    /// It announces itself at an address this PC has been connected to it at,
    /// so the network lets the two through.
    pub reached_here_before: bool,
}

/// Whether this PC can reach phones on a USB cable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdbFact {
    /// adb was found, in an SDK folder or on `PATH`.
    pub installed: bool,
    /// An adb server answers.
    pub running: bool,
}

/// What the OS said, gathered first so the wording can be tested.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub local_address: bool,
    /// The name of a VPN that's up.
    pub vpn: Option<String>,
    /// Connected networks: name, and whether it's private or domain.
    pub networks: Vec<(String, bool)>,
    /// See [`only_public_networks`].
    pub only_public: bool,
    /// This PC's address on a network that NectarLink's own firewall rules aren't for, with
    /// the port to open there. Only on Linux, whose rules go by address.
    pub closed_elsewhere: Option<(String, u16)>,
    /// `None` when the firewall couldn't be read.
    pub firewall: Option<windows_checks::Firewall>,
    /// Paired devices: link and discovery diagnostics.
    pub devices: Vec<DeviceFact>,
    /// adb, which phones on a USB cable connect through; `None` when USB is off.
    pub adb: Option<AdbFact>,
    /// What the running adb sees on the cable; `None` when it didn't say.
    pub cable: Option<Cable>,
    pub usb_debugging_off: bool,
    /// macOS doesn't let NectarLink reach the devices on its networks.
    pub local_network_refused: bool,
    /// The graphics driver didn't work, and the processor draws the windows.
    pub graphics_failed: bool,
    /// Optional helper tools missing from `PATH` on Linux.
    #[cfg(target_os = "linux")]
    pub missing_tools: Vec<&'static str>,
    /// Linux-specific system readiness checks: `(id, title, ok, detail, fix)`.
    #[cfg(target_os = "linux")]
    pub linux_checks: Vec<(String, String, bool, String, Option<&'static str>)>,
}

/// Asks the OS and the core (blocking; call on a worker thread).
pub fn gather() -> Facts {
    let adapters = windows_checks::adapters();
    let networks = windows_checks::networks()
        .map(|list| list.into_iter().map(|n| (network_name(&n.name), n.trusted)).collect())
        .unwrap_or_default();
    let firewall = std::env::current_exe().ok().and_then(|exe| windows_checks::firewall(&exe).ok());
    let node = core_host::node();
    // Asked before the lock below: it can take seconds, and the core waits for that lock.
    let ids: Vec<_> = core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id).collect());
    let mut diagnostics: std::collections::HashMap<_, _> = node
        .map(|node| ids.into_iter().map(|id| (id, node.peer_diagnostics(&id))).collect())
        .unwrap_or_default();
    let devices = core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .map(|d| {
                let diag = diagnostics.remove(&d.id).unwrap_or_default();
                DeviceFact {
                    name: s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone()),
                    is_pc: d.is_pc(),
                    model: d.info.model.clone(),
                    os: d.info.os.clone(),
                    link: d.link.clone(),
                    mdns_seen_ago_secs: diag.mdns_seen_ago_secs,
                    mdns_addrs: diag.mdns_addrs,
                    dial_failures: diag.dial_failures,
                    reconnect: d.reconnect,
                    declined_by_peer: diag.declined_by_peer,
                    removed_by_peer: d.removed_by_peer,
                    bluetooth_only: d.bluetooth_only,
                    sleeps: d.sleeps,
                    asleep: d.asleep,
                    is_router: diag.is_router,
                    reached_here_before: diag.reached_here_before,
                }
            })
            .collect()
    });
    let adb = core_host::adb_enabled().then(|| AdbFact {
        installed: nectarlink_core::locate_adb().is_some(),
        running: nectarlink_core::adb_server_answers(nectarlink_core::configured_adb_server()),
    });
    let cable = adb.filter(|adb| adb.running).and_then(|_| phone_install::on_cable());
    Facts {
        local_address: adapters.local_address,
        vpn: adapters.vpn,
        networks,
        only_public: only_public_networks(),
        closed_elsewhere: closed_elsewhere(),
        firewall,
        devices,
        adb,
        cable,
        usb_debugging_off: !crate::settings::usb_debugging(),
        #[cfg(target_os = "macos")]
        local_network_refused: windows_checks::local_network_refused(),
        #[cfg(not(target_os = "macos"))]
        local_network_refused: false,
        graphics_failed: crate::graphics::drawing() == crate::graphics::Drawing::DriverFailed,
        #[cfg(target_os = "linux")]
        missing_tools: windows_checks::missing_tools(),
        #[cfg(target_os = "linux")]
        linux_checks: windows_checks::linux_checks(),
    }
}

/// What this PC itself knows keeps a phone from pairing with it, for the
/// pairing screen: a phone that can't get in only sees nothing answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingBlocker {
    NoNetwork,
    /// The firewall is on, and lets NectarLink in nowhere on this network.
    Firewall,
    /// The same, because Windows has the network as a public one, where
    /// NectarLink's rule doesn't count.
    PublicNetwork,
    /// The same on Linux, on a network NectarLink's rules aren't for.
    OtherNetwork,
}

impl PairingBlocker {
    pub fn as_str(self) -> &'static str {
        match self {
            PairingBlocker::NoNetwork => "network",
            PairingBlocker::Firewall => "firewall",
            PairingBlocker::PublicNetwork => "public",
            PairingBlocker::OtherNetwork => "elsewhere",
        }
    }
}

/// What the pairing screen says about getting in.
#[derive(Debug, Clone, Default)]
pub struct Reach {
    pub blocker: Option<PairingBlocker>,
    /// The name of a VPN that's up.
    pub vpn: Option<String>,
    /// The network to set to Private, by its name and its ID for [`set_private`].
    pub public_network: Option<(String, String)>,
}

/// Sets the network `id` ([`Reach::public_network`]) to Private (blocking: it waits for the
/// administrator's question). Where that didn't work, Windows' settings open instead.
pub fn set_private(id: &str) {
    #[cfg(windows)]
    if windows_checks::set_private(id) == Some(false) {
        fix("network-settings");
    }
    #[cfg(not(windows))]
    let _ = id;
}

/// What keeps a phone out, if anything does (blocking; call on a worker thread).
pub fn pairing_reach() -> Reach {
    let adapters = windows_checks::adapters();
    let firewall = std::env::current_exe().ok().and_then(|exe| windows_checks::firewall(&exe).ok());
    let kept_out = pairing_blocker(adapters.local_address, firewall, only_public_networks(), || {
        closed_elsewhere().is_some()
    });
    #[cfg(windows)]
    let public_network = (kept_out == Some(PairingBlocker::PublicNetwork))
        .then(windows_checks::public_network)
        .flatten()
        .map(|(name, id)| (network_name(&name), id));
    #[cfg(not(windows))]
    let public_network = None;
    Reach { blocker: kept_out, vpn: adapters.vpn, public_network }
}

/// What can't be read blocks nothing, as in [`diagnose`].
fn pairing_blocker(
    local_address: bool,
    firewall: Option<windows_checks::Firewall>,
    only_public: bool,
    closed_elsewhere: impl FnOnce() -> bool,
) -> Option<PairingBlocker> {
    if !local_address {
        return Some(PairingBlocker::NoNetwork);
    }
    let firewall = firewall.filter(|f| f.on && (f.blocked || !f.allowed))?;
    // A rule that blocks NectarLink goes first: it would on a private network too.
    Some(if only_public && !firewall.blocked {
        PairingBlocker::PublicNetwork
    } else if !firewall.blocked && closed_elsewhere() {
        PairingBlocker::OtherNetwork
    } else {
        PairingBlocker::Firewall
    })
}

/// See [`Facts::closed_elsewhere`].
fn closed_elsewhere() -> Option<(String, u16)> {
    #[cfg(target_os = "linux")]
    {
        windows_checks::closed_elsewhere().map(|(address, port)| (address.to_string(), port))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// What to do on a network that NectarLink's rules aren't for.
pub(crate) fn closed_network(address: &str, protocol: &str, port: u16) -> String {
    tr!(
        "Doctor",
        "NectarLink only opens the firewall to home networks, and this PC's address, %1, isn't on one. If you trust this network, open %2 port %3 for it in the firewall's settings.",
        address,
        protocol,
        port
    )
}

/// Whether Windows has every network this PC is on as a public one, where
/// NectarLink's firewall rule never lets devices in. The rules on Linux go by
/// address instead, so it's never so there.
fn only_public_networks() -> bool {
    cfg!(windows)
        && windows_checks::networks().is_ok_and(|list| !list.is_empty() && list.iter().all(|n| !n.trusted))
}

/// A network's name as people say it. While Windows is still identifying
/// a network it calls it "Loading..." (or "Identifying..."), which says
/// nothing.
fn network_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() || name.ends_with("...") || name.ends_with('…') {
        tr!("Doctor", "This network")
    } else {
        name.to_owned()
    }
}

fn check(
    id: &str,
    outcome: Outcome,
    title: impl Into<String>,
    detail: impl Into<String>,
    fix: Option<&'static str>,
) -> Check {
    Check { id: id.into(), outcome, title: title.into(), detail: detail.into(), fix }
}

fn contains_word(haystack: &str, word: &str) -> bool {
    haystack.match_indices(word).any(|(start, _)| {
        let before = haystack[..start].chars().next_back();
        let after = haystack[start + word.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_alphanumeric())
            && !after.is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

fn match_oem(raw: &str) -> Option<(&'static str, String)> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("samsung") || lower.contains("galaxy") || lower.contains("sm-") {
        Some((
            "Samsung",
            tr!(
                "Doctor",
                "Open Settings → Apps → NectarLink → Battery and choose Unrestricted, then in Device care → Battery → Background usage limits make sure NectarLink is never put to sleep."
            ),
        ))
    } else if lower.contains("xiaomi") || lower.contains("redmi") || lower.contains("poco") {
        Some((
            "Xiaomi",
            tr!(
                "Doctor",
                "Open Settings → Apps → Manage apps → NectarLink, turn on Autostart, and set Battery saver to No restrictions."
            ),
        ))
    } else if lower.contains("oneplus") {
        Some((
            "OnePlus",
            tr!(
                "Doctor",
                "Open Settings → Apps → App management → NectarLink → Battery usage and turn on Allow background activity and Allow auto-launch."
            ),
        ))
    } else if lower.contains("oppo") || lower.contains("realme") || lower.contains("rmx") {
        Some((
            "Oppo / Realme",
            tr!(
                "Doctor",
                "Open Settings → Apps → App management → NectarLink → Battery usage and turn on Allow background activity and Allow auto-launch."
            ),
        ))
    } else if lower.contains("vivo") || lower.contains("iqoo") {
        Some((
            "Vivo",
            tr!(
                "Doctor",
                "Open Settings → Battery → Background power consumption management → NectarLink and choose Unrestricted, and allow Autostart."
            ),
        ))
    } else if lower.contains("huawei") || lower.contains("honor") {
        Some((
            "Huawei",
            tr!(
                "Doctor",
                "Open Settings → Battery → App launch, turn off Manage automatically for NectarLink, and keep Auto-launch, Secondary launch, and Run in background on."
            ),
        ))
    } else if lower.contains("transsion")
        || lower.contains("infinix")
        || lower.contains("tecno")
        || contains_word(&lower, "itel")
    {
        Some((
            "Infinix / Tecno / itel",
            tr!(
                "Doctor",
                "Open Settings → Apps → NectarLink → Battery and choose Unrestricted, then open Settings → Battery → Power Consumption Ranking → NectarLink and choose No Restrictions under Power Consumption Behavior Control."
            ),
        ))
    } else if lower.contains("pixel") || lower.contains("google") {
        Some((
            "Pixel",
            tr!(
                "Doctor",
                "Open Settings → Apps → See all apps → NectarLink → App battery usage, tap Allow background usage, and choose Unrestricted."
            ),
        ))
    } else {
        None
    }
}

/// Returns the `(oem_label, guide_text)` for a phone's manufacturer when recognized.
pub fn oem_battery_guide(model: Option<&str>, name: &str) -> Option<(&'static str, String)> {
    model.and_then(match_oem).or_else(|| match_oem(name))
}

/// The findings, most important first.
pub fn diagnose(facts: &Facts, now_secs: i64) -> Vec<Check> {
    let mut checks = Vec::new();

    // The network itself.
    if !facts.local_address {
        checks.push(check(
            "network",
            Outcome::Fail,
            tr!("Doctor", "This PC isn't on a network"),
            tr!("Doctor", "Connect it to the same Wi-Fi or wired network as your phone."),
            None,
        ));
    } else {
        let title = match facts.networks.first() {
            Some((name, _)) if *name != tr!("Doctor", "This network") => {
                tr!("Doctor", "Connected to %1", name)
            }
            _ => tr!("Doctor", "Connected to a network"),
        };
        checks.push(check("network", Outcome::Ok, title, "", None));
    }
    if facts.local_network_refused {
        checks.push(check(
            "local-network",
            Outcome::Fail,
            tr!("Doctor", "macOS doesn't let NectarLink find devices on your network"),
            tr!("Doctor", "Turn on System Settings › Privacy & Security › Local Network › NectarLink."),
            Some("local-network-settings"),
        ));
    }
    if let Some((name, _)) = facts.networks.iter().find(|(_, trusted)| !trusted) {
        #[cfg(target_os = "linux")]
        let profile_detail = tr!(
            "Doctor",
            "On public networks, other devices can't find this PC. If it's your home or work network, set its firewall zone to Home or Trusted."
        );
        #[cfg(not(target_os = "linux"))]
        let profile_detail = tr!(
            "Doctor",
            "On public networks, other devices can't find this PC. If it's your home or work network, set it to Private."
        );
        checks.push(check(
            "profile",
            Outcome::Warn,
            tr!("Doctor", "%1 is set as a public network", name),
            profile_detail,
            Some("network-settings"),
        ));
    }

    // The firewall.
    match facts.firewall {
        None => {}
        Some(f) if !f.on => {
            #[cfg(target_os = "linux")]
            let title = tr!("Doctor", "The firewall is off for this network");
            #[cfg(not(target_os = "linux"))]
            let title = tr!("Doctor", "Windows Firewall is off for this network");
            checks.push(check("firewall", Outcome::Ok, title, "", None));
        }
        Some(f) if f.blocked => {
            #[cfg(target_os = "linux")]
            let (title, detail) = (
                tr!("Doctor", "The firewall blocks NectarLink"),
                tr!("Doctor", "Allow it, and your phone can connect."),
            );
            #[cfg(not(target_os = "linux"))]
            let (title, detail) = (
                tr!("Doctor", "Windows Firewall blocks NectarLink"),
                tr!("Doctor", "Allow it, and your phone can connect."),
            );
            checks.push(check("firewall", Outcome::Fail, title, detail, Some("firewall")));
        }
        // NectarLink's rule doesn't count on public networks, and the warning
        // about the network above says what to do.
        Some(f) if !f.allowed && facts.only_public => {}
        Some(f) if !f.allowed && facts.closed_elsewhere.is_some() => {
            let (address, port) = facts.closed_elsewhere.clone().unwrap_or_default();
            checks.push(check(
                "firewall",
                Outcome::Warn,
                tr!("Doctor", "NectarLink isn't allowed through the firewall"),
                closed_network(&address, "UDP", port),
                Some("firewall-settings"),
            ));
        }
        Some(f) if !f.allowed => {
            #[cfg(target_os = "linux")]
            let title = tr!("Doctor", "NectarLink isn't allowed through the firewall");
            #[cfg(not(target_os = "linux"))]
            let title = tr!("Doctor", "NectarLink isn't allowed through Windows Firewall");
            checks.push(check(
                "firewall",
                Outcome::Warn,
                title,
                tr!("Doctor", "Your phone may not connect until you allow it."),
                Some("firewall"),
            ));
        }
        Some(_) => {
            #[cfg(target_os = "linux")]
            let title = tr!("Doctor", "The firewall lets your phone connect");
            #[cfg(not(target_os = "linux"))]
            let title = tr!("Doctor", "Windows Firewall lets your phone connect");
            checks.push(check("firewall", Outcome::Ok, title, "", None));
        }
    }

    if let Some(name) = &facts.vpn {
        checks.push(check(
            "vpn",
            Outcome::Warn,
            tr!("Doctor", "A VPN is on: %1", name),
            tr!("Doctor", "If your phone can't connect, try turning the VPN off."),
            None,
        ));
    }

    // A working Wi-Fi link doesn't tell us whether the cable will work (#1370).
    match facts.adb {
        Some(AdbFact { running: true, .. }) => checks.push(cable_check(facts)),
        Some(AdbFact { installed: true, running: false }) => checks.push(check(
            "adb",
            Outcome::Info,
            tr!("Doctor", "adb isn't running"),
            tr!("Doctor", "Start it if a phone on a cable doesn't show up."),
            Some("start-adb"),
        )),
        Some(AdbFact { installed: false, .. }) => checks.push(check(
            "adb",
            Outcome::Info,
            tr!("Doctor", "Android's USB tools aren't installed"),
            tr!("Doctor", "Needed to connect by USB cable."),
            Some("get-adb"),
        )),
        None if facts.usb_debugging_off => checks.push(check(
            "adb",
            Outcome::Info,
            tr!("Doctor", "Use USB debugging is off"),
            tr!("Doctor", "Turn it on in Settings › Connection, then restart NectarLink."),
            None,
        )),
        None => {}
    }

    if facts.graphics_failed {
        checks.push(check(
            "graphics",
            Outcome::Warn,
            tr!("Doctor", "NectarLink runs without your graphics card"),
            tr!(
                "Doctor",
                "Its driver didn't work, so everything draws slower. Restart your PC to try again."
            ),
            None,
        ));
    }

    #[cfg(target_os = "linux")]
    if !facts.missing_tools.is_empty() {
        let list = facts.missing_tools.join(", ");
        checks.push(check(
            "linux-tools",
            Outcome::Warn,
            tr!("Doctor", "Optional helper tools not found: %1", list),
            tr!(
                "Doctor",
                "Install %1 with your package manager for background clipboard sync and opening files or links.",
                list
            ),
            None,
        ));
    }

    #[cfg(target_os = "linux")]
    for (id, title, ok, detail, fix) in &facts.linux_checks {
        checks.push(check(
            id,
            if *ok { Outcome::Ok } else { Outcome::Warn },
            title.clone(),
            detail.clone(),
            *fix,
        ));
    }

    // Each phone.
    for (i, d) in facts.devices.iter().enumerate() {
        let name = &d.name;
        let suffix = if i == 0 { String::new() } else { format!("-{i}") };
        let online = matches!(d.link, LinkState::Online { .. });
        // Kept apart on purpose, on this PC or on the phone: the network isn't
        // what's in the way, whatever earlier dials ran into (#964). The row
        // that says so is the only one: the others are about getting through.
        let reconnect_off = !online && !d.reconnect;
        let removed_there = !online && d.reconnect && d.removed_by_peer;
        let phone_declined = !online && d.reconnect && d.declined_by_peer;
        if reconnect_off {
            checks.push(check(
                &format!("reconnect-off{suffix}"),
                Outcome::Warn,
                tr!("Doctor", "Not reconnecting to %1", name),
                tr!("Doctor", "It was disconnected on this PC. Select Reconnect on Home."),
                None,
            ));
            continue;
        }
        if removed_there {
            checks.push(check(
                &format!("removed-there{suffix}"),
                Outcome::Fail,
                tr!("Doctor", "This PC was removed on %1", name),
                tr!("Doctor", "Pair them again, or remove %1 here too.", name),
                None,
            ));
            continue;
        }
        // The network isn't what's in the way here either.
        if !online && d.reconnect && (d.bluetooth_only.on || d.bluetooth_only.there) {
            checks.push(check(
                &format!("bluetooth-only{suffix}"),
                Outcome::Warn,
                tr!("Doctor", "%1 connects only over Bluetooth", name),
                if d.bluetooth_only.on {
                    tr!("Doctor", "Keep it near, with Bluetooth on. Or turn off Bluetooth only under Settings › Devices.")
                } else {
                    tr!("Doctor", "Keep it near, with Bluetooth on. Or turn off Bluetooth only for this PC on the phone.")
                },
                None,
            ));
            continue;
        }
        if phone_declined {
            checks.push(check(
                &format!("phone-declined{suffix}"),
                Outcome::Fail,
                tr!("Doctor", "%1 is turning this PC away", name),
                if d.is_pc {
                    String::new()
                } else {
                    tr!("Doctor", "On the phone, open NectarLink and tap Reconnect for this PC.")
                },
                None,
            ));
            continue;
        }
        // An iPhone's app only runs while it's open. Nothing is in the way, and
        // no router or battery setting changes it.
        if d.sleeps && matches!(d.link, LinkState::Offline { .. }) {
            checks.push(if d.asleep {
                check(
                    &format!("device{i}"),
                    Outcome::Info,
                    tr!("Doctor", "%1 is asleep, which is normal", name),
                    tr!(
                        "Doctor",
                        "It's only connected while NectarLink is open on it. What you send waits until then."
                    ),
                    None,
                )
            } else {
                let seen = match &d.link {
                    LinkState::Offline { last_seen: Some(at) } => {
                        tr!("Doctor", "Last seen %1.", ago(now_secs - at))
                    }
                    _ => tr!("Doctor", "It hasn't connected yet."),
                };
                check(
                    &format!("device{i}"),
                    Outcome::Warn,
                    tr!("Doctor", "%1 isn't connected", name),
                    tr!("Doctor", "%1 Open NectarLink on it and keep both on the same network.", seen),
                    Some("reconnect"),
                )
            });
            continue;
        }
        let relayed = matches!(d.link, LinkState::Online { path: ConnectionPath::Relay, .. });
        let heard_here = d.mdns_seen_ago_secs.is_some_and(|s| s <= 120);
        let ap_isolated = (!online || relayed) && heard_here && d.dial_failures >= 1;
        // A network numbered outside the private ranges (#131): NectarLink
        // before 0.1.5 refused it without Connect over mobile data, which
        // looks the same from here as a router keeping devices apart.
        let direct = matches!(d.link, LinkState::Online { path, .. } if path == ConnectionPath::Lan || path.is_cable());
        let outside_private = !direct
            && d.mdns_seen_ago_secs.is_some_and(|s| s <= 120)
            && !d.mdns_addrs.is_empty()
            && d.mdns_addrs.iter().all(|a| !nectarlink_core::is_lan_ip(a.ip()));
        if outside_private {
            let id = if i == 0 { "outside-private".to_owned() } else { format!("outside-private-{i}") };
            let outcome =
                if matches!(d.link, LinkState::Online { .. }) { Outcome::Warn } else { Outcome::Fail };
            checks.push(check(
                &id,
                outcome,
                tr!("Doctor", "%1 is on this Wi-Fi, at an unusual address: %2", name, d.mdns_addrs[0].ip()),
                tr!(
                    "Doctor",
                    "Update NectarLink on both. Until then, turn on Connect over mobile data on both, or use a USB cable."
                ),
                Some("reconnect"),
            ));
        } else if (ap_isolated || (relayed && heard_here)) && d.is_router {
            // On the phone's own hotspot there's no router in between to keep
            // them apart, so it isn't AP isolation. Something on this PC is in
            // the way, often another adapter such as its own Mobile Hotspot (#1418).
            let outcome =
                if matches!(d.link, LinkState::Online { .. }) { Outcome::Warn } else { Outcome::Fail };
            checks.push(check(
                &format!("hotspot-unreachable{suffix}"),
                outcome,
                tr!("Doctor", "This PC is on %1's hotspot but can't reach it", name),
                tr!(
                    "Doctor",
                    "Another network on this PC may be in the way, such as its own hotspot. Turn that off, or use a USB cable."),
                Some("reconnect"),
            ));
        } else if ap_isolated && !online && d.reached_here_before {
            // The router let the two through at this very address, so it isn't what's
            // in the way: phones that freeze apps go quiet just like this, often as
            // soon as the screen turns off (#1555, #1587). A PC was most likely turned
            // off or went to sleep: that it isn't connected, below, says enough.
            if !d.is_pc {
                checks.push(check(
                    &format!("not-answering{suffix}"),
                    Outcome::Fail,
                    tr!("Doctor", "%1 is on this network but stopped answering", name),
                    tr!(
                        "Doctor",
                        "Open NectarLink on the phone. If that helps, allow it to run in the background in the phone's battery settings."),
                    Some("reconnect"),
                ));
            }
        } else if ap_isolated {
            let ap_id = if i == 0 { "ap-isolation".to_owned() } else { format!("ap-isolation-{i}") };
            let outcome =
                if matches!(d.link, LinkState::Online { .. }) { Outcome::Warn } else { Outcome::Fail };
            checks.push(check(
                &ap_id,
                outcome,
                tr!(
                    "Doctor",
                    "The router keeps %1 and this PC apart",
                    name
                ),
                tr!(
                    "Doctor",
                    "Leave the guest Wi-Fi if you're on one, turn off AP isolation in the router, or use a USB cable."),
                Some("reconnect"),
            ));
        } else if relayed {
            // Connecting forgets the dials that failed, so this is all that's known of a
            // phone that came up over the internet: the Doctor had nothing to say to
            // someone at home with a slow connection (#1592, #1662).
            let (outcome, detail) = if heard_here {
                (
                    Outcome::Warn,
                    tr!("Doctor", "It works, but slower. A VPN or a guest Wi-Fi often causes this."),
                )
            } else {
                (
                    Outcome::Info,
                    tr!(
                        "Doctor",
                        "Normal while it's away. If it's here, this is slower than it needs to be: put both on the same Wi-Fi, not a guest network, and turn off any VPN."
                    ),
                )
            };
            checks.push(check(
                &format!("relay{suffix}"),
                outcome,
                tr!("Doctor", "%1 is connected over the internet, not directly", name),
                detail,
                None,
            ));
        }

        let id = format!("device{i}");
        let finding = match &d.link {
            LinkState::Online { path, rtt_ms } => check(
                &id,
                Outcome::Ok,
                tr!("Doctor", "%1 is connected", name),
                tr!("Doctor", "%1 · %2 ms", path_label(*path), rtt_ms),
                None,
            ),
            LinkState::Connecting => {
                check(&id, Outcome::Warn, tr!("Doctor", "Connecting to %1…", name), String::new(), None)
            }
            LinkState::Offline { last_seen } => {
                let seen = last_seen.map_or_else(
                    || tr!("Doctor", "It hasn't connected yet."),
                    |at| tr!("Doctor", "Last seen %1.", ago(now_secs - at)),
                );
                check(
                    &id,
                    Outcome::Warn,
                    tr!("Doctor", "%1 isn't connected", name),
                    if d.is_pc {
                        seen
                    } else {
                        tr!("Doctor", "%1 Open NectarLink on the phone, with both on the same network.", seen)
                    },
                    Some("reconnect"),
                )
            }
        };
        checks.push(finding);

        if matches!(d.link, LinkState::Offline { .. })
            && !d.is_pc
            && (d.os.eq_ignore_ascii_case("android") || d.os.is_empty())
            && let Some((oem, guide)) = oem_battery_guide(d.model.as_deref(), name)
        {
            checks.push(check(
                &format!("oem-battery-{i}"),
                Outcome::Warn,
                tr!("Doctor", "Keep %1 reachable in the background (%2)", name, oem),
                guide,
                None,
            ));
        }
    }

    // Failures first, then warnings, then what's fine, then what's only worth
    // knowing (stable within each).
    checks.sort_by_key(|c| match c.outcome {
        Outcome::Fail => 0,
        Outcome::Warn => 1,
        Outcome::Ok => 2,
        Outcome::Info => 3,
    });
    checks
}

/// What's on the USB cable, once adb runs.
fn cable_check(facts: &Facts) -> Check {
    let ready = |detail| check("adb", Outcome::Ok, tr!("Doctor", "Ready for a USB cable"), detail, None);
    let (detail, fix) = match &facts.cable {
        None | Some(Cable::Ready | Cable::NotReady { state: PhoneState::Ready, .. }) => {
            return ready(String::new());
        }
        // Nothing wrong: most phones connect over Wi-Fi.
        Some(Cable::Empty) => {
            return ready(tr!(
                "Doctor",
                "No phone on a cable right now. If one is plugged in, turn on USB debugging on it, or try another cable."
            ));
        }
        Some(Cable::NoDriver) => (
            tr!(
                "PhoneInstallPane",
                "Windows sees the phone but has no driver for its USB debugging. Install your phone maker's USB driver, then plug the phone in again."
            ),
            Some("get-driver"),
        ),
        Some(Cable::NotReady { state: PhoneState::Unauthorized, .. }) => (
            tr!(
                "Doctor",
                "Unlock it and tap Allow when it asks about USB debugging. If it doesn't ask, unplug it and plug it in again."
            ),
            None,
        ),
        Some(Cable::NotReady { name, state: PhoneState::NoPermissions }) => (
            tr!(
                "PhoneInstallPane",
                "Linux needs Android's USB rules to reach %1. Install your distribution's android-udev-rules package (on Debian and Ubuntu: android-sdk-platform-tools-common), then plug the phone in again.",
                name
            ),
            None,
        ),
        Some(Cable::NotReady { name, state: PhoneState::Offline }) => {
            (tr!("PhoneInstallPane", "%1 isn't answering. Unplug it and plug it back in.", name), None)
        }
    };
    // With a phone connected already, the cable isn't what keeps one from connecting.
    let connected = facts.devices.iter().any(|d| !d.is_pc && matches!(d.link, LinkState::Online { .. }));
    let id = if connected { "adb-cable" } else { "adb" };
    check(id, Outcome::Warn, tr!("Doctor", "The phone on the USB cable isn't ready yet"), detail, fix)
}

/// How a device is connected, as the Doctor says it.
fn path_label(path: ConnectionPath) -> String {
    match path {
        ConnectionPath::Lan => tr!("Doctor", "On this network"),
        ConnectionPath::Usb => tr!("Doctor", "On USB"),
        ConnectionPath::Relay => tr!("Doctor", "While away"),
        ConnectionPath::Bluetooth => tr!("Doctor", "Over Bluetooth"),
        ConnectionPath::UsbNetwork => tr!("Doctor", "On a USB network"),
    }
}

/// One device's link test, as the Doctor shows it under **Test the connection**.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkTestRow {
    pub title: String,
    pub detail: String,
    /// Measured in full, nothing lost.
    pub ok: bool,
}

/// What a link test with the device called `name` came to (#726).
pub fn link_test_row(name: &str, result: &nectarlink_core::Result<LinkTest>) -> LinkTestRow {
    let test = match result {
        Ok(test) => test,
        Err(e) => {
            let detail = match e {
                nectarlink_core::Error::Offline => tr!("Doctor", "Not connected right now."),
                nectarlink_core::Error::Timeout => {
                    tr!("Doctor", "No answer. The connection may have just dropped.")
                }
                _ => tr!("Doctor", "The test couldn't run. Try again."),
            };
            return LinkTestRow { title: name.to_owned(), detail, ok: false };
        }
    };
    let mut parts =
        vec![tr!("Doctor", "%1 · round trip %2 ms", path_label(test.path), short_number(test.rtt_p50_ms))];
    match (test.up_mbps, test.down_mbps, test.skipped) {
        (Some(up), Some(down), None) => {
            parts.push(tr!("Doctor", "%1 Mbit/s up, %2 Mbit/s down", short_number(up), short_number(down)))
        }
        (_, _, Some(ThroughputSkipped::Relay)) => {
            parts.push(tr!("Doctor", "Speed not tested through a relay, to save mobile data"))
        }
        (_, _, Some(ThroughputSkipped::Internet)) => {
            parts.push(tr!("Doctor", "Speed not tested over the internet, to save mobile data"))
        }
        (_, _, Some(ThroughputSkipped::Bluetooth)) => {
            parts.push(tr!("Doctor", "Speed not tested over Bluetooth"))
        }
        (_, _, Some(ThroughputSkipped::Unsupported)) => {
            parts.push(tr!("Doctor", "Testing the speed needs a newer NectarLink on %1", name))
        }
        (_, _, Some(ThroughputSkipped::Busy)) => {
            parts.push(tr!("Doctor", "Speed not tested: a test is already running"))
        }
        (_, _, Some(ThroughputSkipped::Failed) | None) => {
            parts.push(tr!("Doctor", "The speed test broke off. Try again."))
        }
    }
    if test.lost > 0 {
        parts.push(tr!("Doctor", "%1 of %2 pings lost", test.lost, test.lost + test.samples));
    }
    let ok =
        test.lost == 0 && !matches!(test.skipped, Some(ThroughputSkipped::Failed | ThroughputSkipped::Busy));
    LinkTestRow { title: name.to_owned(), detail: parts.join(" · "), ok }
}

/// The row when no paired device is connected to test.
pub fn no_device_to_test() -> LinkTestRow {
    LinkTestRow {
        title: tr!("Doctor", "No phone is connected"),
        detail: tr!("Doctor", "Connect your phone, then test again."),
        ok: false,
    }
}

/// `1.2` under ten, `48` from ten up: as precise as the number needs.
fn short_number(value: f64) -> String {
    if value < 10.0 { format!("{value:.1}") } else { format!("{value:.0}") }
}

fn ago(seconds: i64) -> String {
    let minutes = seconds / 60;
    match minutes {
        ..=0 => tr!("Doctor", "just now"),
        1 => tr!("Doctor", "a minute ago"),
        2..=59 => tr!("Doctor", "%1 minutes ago", minutes),
        60..=119 => tr!("Doctor", "an hour ago"),
        120..=1439 => tr!("Doctor", "%1 hours ago", minutes / 60),
        _ => tr!("Doctor", "%1 days ago", minutes / 1440),
    }
}

/// Runs a fix (blocking: the firewall one waits for the elevation prompt).
/// Returns whether anything was done.
pub fn fix(id: &str) -> bool {
    match id {
        "firewall" => {
            let Ok(exe) = std::env::current_exe() else {
                return windows_checks::open_firewall_settings();
            };
            let fixed = match windows_checks::fix_firewall(&exe) {
                // On a public network the rule is there but doesn't count.
                Ok(true) => windows_checks::firewall(&exe)
                    .map(|f| !f.blocked && (f.allowed || only_public_networks()))
                    .unwrap_or(true),
                Ok(false) => false,
                Err(e) => {
                    tracing::warn!(error = %e, "can't change the firewall");
                    false
                }
            };
            if !fixed {
                let _ = windows_checks::open_firewall_settings();
            }
            true
        }
        "firewall-settings" => windows_checks::open_firewall_settings(),
        #[cfg(target_os = "macos")]
        "local-network-settings" => windows_checks::open_local_network_settings(),
        #[cfg(target_os = "linux")]
        "network-settings" => windows_checks::open_network_settings(),
        #[cfg(not(target_os = "linux"))]
        "network-settings" => crate::platform::shell::open_url("ms-settings:network-status").is_ok(),
        // The USB watcher wakes immediately once adb answers, or falls back within seconds.
        "start-adb" => {
            let adb_addr = nectarlink_core::configured_adb_server();
            nectarlink_core::start_adb_server(adb_addr);
            let up = nectarlink_core::adb_server_answers(adb_addr);
            if up && let Some(node) = core_host::node() {
                node.poke_usb();
            }
            up
        }
        "reconnect" => {
            if let Some(node) = core_host::node() {
                core_host::spawn(async move { node.refresh().await });
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device_fact(name: &str, link: LinkState) -> DeviceFact {
        DeviceFact {
            name: name.into(),
            is_pc: false,
            model: None,
            os: "android".into(),
            link,
            mdns_seen_ago_secs: None,
            mdns_addrs: Vec::new(),
            dial_failures: 0,
            reconnect: true,
            declined_by_peer: false,
            removed_by_peer: false,
            bluetooth_only: Default::default(),
            sleeps: false,
            asleep: false,
            is_router: false,
            reached_here_before: false,
        }
    }

    fn facts() -> Facts {
        Facts {
            local_address: true,
            vpn: None,
            networks: vec![("Home".into(), true)],
            only_public: false,
            closed_elsewhere: None,
            firewall: Some(windows_checks::Firewall { on: true, allowed: true, blocked: false }),
            devices: vec![device_fact("Pixel", LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 })],
            adb: None,
            cable: None,
            usb_debugging_off: false,
            local_network_refused: false,
            graphics_failed: false,
            #[cfg(target_os = "linux")]
            missing_tools: Vec::new(),
            #[cfg(target_os = "linux")]
            linux_checks: Vec::new(),
        }
    }

    fn outcomes(checks: &[Check]) -> Vec<(&str, Outcome)> {
        checks.iter().map(|c| (c.id.as_str(), c.outcome)).collect()
    }

    #[test]
    fn usb_setup_is_reported_even_when_connected_over_wifi() {
        let adb = |installed, running| {
            let mut f = facts();
            f.adb = Some(AdbFact { installed, running });
            f
        };
        let find = |f: &Facts| diagnose(f, 0).into_iter().find(|c| c.id == "adb");

        let ready = find(&adb(true, true)).unwrap();
        assert_eq!(ready.outcome, Outcome::Ok);
        assert_eq!(ready.fix, None);

        let stopped = find(&adb(true, false)).unwrap();
        assert_eq!(stopped.outcome, Outcome::Info);
        assert_eq!(stopped.fix, Some("start-adb"));

        assert_eq!(find(&adb(false, false)).unwrap().fix, Some("get-adb"));
        let mut offline = adb(false, false);
        offline.devices = vec![device_fact("Pixel", LinkState::Offline { last_seen: None })];
        let missing = find(&offline).unwrap();
        assert_eq!(missing.outcome, Outcome::Info);
        assert_eq!(missing.fix, Some("get-adb"));
        // Not a warning, and below everything else.
        assert_eq!(diagnose(&adb(false, false), 0).last().unwrap().id, "adb");

        // Suppressing adb in a development copy isn't a user setting.
        let mut off = facts();
        assert!(find(&off).is_none());
        off.usb_debugging_off = true;
        let disabled = find(&off).unwrap();
        assert_eq!(disabled.outcome, Outcome::Info);
        assert_eq!(disabled.title, "Use USB debugging is off");
        assert_eq!(disabled.fix, None);
    }

    #[test]
    fn a_phone_on_the_cable_that_cant_be_used_is_said() {
        let with = |cable: Cable, online: bool| {
            let mut f = facts();
            f.adb = Some(AdbFact { installed: true, running: true });
            f.cable = Some(cable);
            if !online {
                f.devices.clear();
            }
            diagnose(&f, 0).into_iter().find(|c| c.id.starts_with("adb")).unwrap()
        };
        let not_ready = |state| Cable::NotReady { name: "SERIAL1".into(), state };

        let ready = with(Cable::Ready, false);
        assert_eq!((ready.outcome, ready.detail.as_str()), (Outcome::Ok, ""));
        let empty = with(Cable::Empty, false);
        assert_eq!(empty.outcome, Outcome::Ok);
        assert!(empty.detail.starts_with("No phone on a cable"), "{}", empty.detail);

        let ask = with(not_ready(PhoneState::Unauthorized), false);
        assert_eq!((ask.id.as_str(), ask.outcome), ("adb", Outcome::Warn));
        assert!(ask.detail.contains("tap Allow"), "{}", ask.detail);
        let silent = with(not_ready(PhoneState::Offline), false);
        assert_eq!(silent.outcome, Outcome::Warn);
        assert!(silent.detail.contains("SERIAL1"), "{}", silent.detail);
        assert_eq!(with(not_ready(PhoneState::NoPermissions), false).outcome, Outcome::Warn);
        let driver = with(Cable::NoDriver, false);
        assert_eq!((driver.outcome, driver.fix), (Outcome::Warn, Some("get-driver")));

        // The sheet doesn't blame the cable while a phone is connected.
        let beside = with(not_ready(PhoneState::Unauthorized), true);
        assert_eq!((beside.id.as_str(), beside.outcome), ("adb-cable", Outcome::Warn));
    }

    #[test]
    fn all_well() {
        let checks = diagnose(&facts(), 0);
        assert!(checks.iter().all(|c| c.outcome == Outcome::Ok), "{checks:?}");
        assert_eq!(checks[0].title, "Connected to Home");
        assert_eq!(checks.last().unwrap().detail, "On this network · 4 ms");
    }

    #[test]
    fn problems_come_first_with_fixes() {
        let mut f = facts();
        f.networks = vec![("Cafe".into(), false)];
        f.firewall = Some(windows_checks::Firewall { on: true, allowed: true, blocked: true });
        f.vpn = Some("Tailscale".into());
        f.devices = vec![device_fact("Phone", LinkState::Offline { last_seen: Some(1_000) })];
        let checks = diagnose(&f, 1_000 + 3 * 3600);
        assert_eq!(
            outcomes(&checks),
            [
                ("firewall", Outcome::Fail),
                ("profile", Outcome::Warn),
                ("vpn", Outcome::Warn),
                ("device0", Outcome::Warn),
                ("network", Outcome::Ok)
            ]
        );
        assert_eq!(checks[0].fix, Some("firewall"));
        assert_eq!(checks[1].fix, Some("network-settings"));
        assert_eq!(checks[2].title, "A VPN is on: Tailscale", "it says which one");
        assert!(checks[3].detail.starts_with("Last seen 3 hours ago."), "{}", checks[3].detail);
        assert_eq!(checks[3].fix, Some("reconnect"));
    }

    /// An iPhone leaves whenever its app isn't open: no fault, and nothing
    /// about routers, batteries or background settings.
    #[test]
    fn a_phone_thats_asleep_is_fine() {
        let mut f = facts();
        let mut phone = device_fact("Anna's iPhone", LinkState::Offline { last_seen: Some(1_000) });
        phone.os = "ios".into();
        phone.model = Some("Samsung".into());
        (phone.sleeps, phone.asleep, phone.dial_failures) = (true, true, 3);
        f.devices = vec![phone];
        let about = |checks: &[Check]| {
            checks.iter().filter(|c| c.title.contains("Anna's iPhone")).cloned().collect::<Vec<_>>()
        };
        let asleep = about(&diagnose(&f, 1_000 + 3 * 3600));
        assert_eq!(asleep.len(), 1, "{asleep:?}");
        assert_eq!((asleep[0].id.as_str(), asleep[0].outcome), ("device0", Outcome::Info));
        assert_eq!(asleep[0].title, "Anna's iPhone is asleep, which is normal");

        // Not opened for half a day: not connected, still without a word on Android.
        f.devices[0].asleep = false;
        let gone = about(&diagnose(&f, 1_000 + 13 * 3600));
        assert_eq!(gone.len(), 1, "{gone:?}");
        assert_eq!(gone[0].outcome, Outcome::Warn);
        assert!(gone[0].detail.starts_with("Last seen 13 hours ago."), "{}", gone[0].detail);
        assert!(!gone[0].detail.contains("background"), "{}", gone[0].detail);

        // Connected, it's like any other phone.
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        assert_eq!(about(&diagnose(&f, 1_000))[0].title, "Anna's iPhone is connected");
    }

    #[test]
    fn a_mac_that_keeps_nectarlink_from_the_network_says_so_first() {
        let mut f = facts();
        f.devices = vec![device_fact("Phone", LinkState::Offline { last_seen: None })];
        assert!(diagnose(&f, 0).iter().all(|c| c.id != "local-network"));
        f.local_network_refused = true;
        let checks = diagnose(&f, 0);
        assert_eq!((checks[0].id.as_str(), checks[0].outcome), ("local-network", Outcome::Fail));
        assert_eq!(checks[0].fix, Some("local-network-settings"));
        assert!(checks[0].detail.contains("Local Network"), "{}", checks[0].detail);
    }

    #[test]
    fn a_graphics_driver_that_failed_has_a_row_and_a_working_one_none() {
        let mut f = facts();
        assert!(diagnose(&f, 0).iter().all(|c| c.id != "graphics"));
        f.graphics_failed = true;
        let checks = diagnose(&f, 0);
        assert_eq!(checks.iter().find(|c| c.id == "graphics").map(|c| c.outcome), Some(Outcome::Warn));
    }

    #[test]
    fn ap_isolation_detected_when_mdns_seen_and_direct_dial_fails() {
        let mut f = facts();
        f.devices = vec![DeviceFact {
            name: "Galaxy S24".into(),
            is_pc: false,
            model: Some("SM-S921B".into()),
            os: "android".into(),
            link: LinkState::Offline { last_seen: Some(900) },
            mdns_seen_ago_secs: Some(15),
            mdns_addrs: vec!["192.168.1.55:4242".parse().unwrap()],
            dial_failures: 2,
            reconnect: true,
            declined_by_peer: false,
            removed_by_peer: false,
            bluetooth_only: Default::default(),
            sleeps: false,
            asleep: false,
            is_router: false,
            reached_here_before: false,
        }];
        let checks = diagnose(&f, 1_000);
        let ap = checks.iter().find(|c| c.id == "ap-isolation").expect("ap-isolation check present");
        assert_eq!(ap.outcome, Outcome::Fail);
        assert!(ap.title.contains("keeps"), "{}", ap.title);
        assert!(ap.detail.contains("AP isolation"), "{}", ap.detail);
        assert_eq!(ap.fix, Some("reconnect"));

        // Relay-connected with recent mDNS and failed direct dial warns about AP isolation.
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 48 };
        let checks_relay = diagnose(&f, 1_000);
        let ap_relay =
            checks_relay.iter().find(|c| c.id == "ap-isolation").expect("ap-isolation warn on relay");
        assert_eq!(ap_relay.outcome, Outcome::Warn);

        // A phone announcing only a public address is a network outside the
        // private ranges (#131), not AP isolation.
        f.devices[0].link = LinkState::Offline { last_seen: Some(900) };
        f.devices[0].mdns_addrs = vec!["192.1.1.208:49806".parse().unwrap()];
        let checks_public = diagnose(&f, 1_000);
        assert!(!checks_public.iter().any(|c| c.id == "ap-isolation"));
        let outside =
            checks_public.iter().find(|c| c.id == "outside-private").expect("outside-private check present");
        assert_eq!(outside.outcome, Outcome::Fail);
        assert!(outside.title.contains("192.1.1.208"), "{}", outside.title);
        // Once it's connected on this network, there's nothing to report.
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        assert!(!diagnose(&f, 1_000).iter().any(|c| c.id == "outside-private"));
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 48 };
        f.devices[0].mdns_addrs = vec!["192.168.1.55:4242".parse().unwrap()];

        // Stale mDNS (> 120s) does not trigger AP isolation.
        f.devices[0].mdns_seen_ago_secs = Some(121);
        let checks_stale = diagnose(&f, 1_000);
        assert!(!checks_stale.iter().any(|c| c.id == "ap-isolation"));
    }

    /// A phone kept apart on purpose isn't AP isolation, even with earlier
    /// failed dials and a fresh mDNS sighting (#964).
    #[test]
    fn reconnecting_off_on_either_side_is_reported_instead_of_ap_isolation() {
        let mut f = facts();
        let mut phone = device_fact("Tab M8", LinkState::Offline { last_seen: Some(900) });
        phone.mdns_seen_ago_secs = Some(10);
        phone.mdns_addrs = vec!["192.168.1.55:4242".parse().unwrap()];
        phone.dial_failures = 3;
        f.devices = vec![phone];
        assert!(diagnose(&f, 1_000).iter().any(|c| c.id == "ap-isolation"), "the baseline is AP isolation");

        // Stop reconnecting on this PC.
        f.devices[0].reconnect = false;
        let checks = diagnose(&f, 1_000);
        assert!(!checks.iter().any(|c| c.id == "ap-isolation"), "{checks:?}");
        let off = checks.iter().find(|c| c.id == "reconnect-off").expect("reconnect-off check present");
        assert_eq!(off.outcome, Outcome::Warn);
        assert_eq!(off.title, "Not reconnecting to Tab M8");
        assert!(off.detail.contains("Reconnect on Home"), "{}", off.detail);
        let about = |checks: &[Check]| checks.iter().filter(|c| c.title.contains("Tab M8")).count();
        assert_eq!(about(&checks), 1, "one row says it all: {checks:?}");
        assert!(!checks.iter().any(|c| c.id == "phone-declined"));

        // Reconnecting off on the phone: it answered and turned this PC away.
        f.devices[0].reconnect = true;
        f.devices[0].declined_by_peer = true;
        let checks = diagnose(&f, 1_000);
        assert!(!checks.iter().any(|c| c.id == "ap-isolation"), "{checks:?}");
        let declined =
            checks.iter().find(|c| c.id == "phone-declined").expect("phone-declined check present");
        assert_eq!(declined.outcome, Outcome::Fail);
        assert_eq!(declined.title, "Tab M8 is turning this PC away");
        assert!(declined.detail.contains("tap Reconnect"), "{}", declined.detail);
        assert_eq!(about(&checks), 1, "{checks:?}");
        assert!(!checks.iter().any(|c| c.id == "reconnect-off"));

        // Only over Bluetooth, here or as it's set on the phone: the network isn't asked about.
        f.devices[0].declined_by_peer = false;
        for (on, where_to) in [(true, "Settings › Devices"), (false, "on the phone")] {
            f.devices[0].bluetooth_only = crate::state::BluetoothOnly { on, there: !on, possible: true };
            let checks = diagnose(&f, 1_000);
            let only =
                checks.iter().find(|c| c.id == "bluetooth-only").expect("bluetooth-only check present");
            assert_eq!(only.title, "Tab M8 connects only over Bluetooth");
            assert!(only.detail.contains(where_to), "{}", only.detail);
            assert_eq!(about(&checks), 1, "{checks:?}");
        }
        f.devices[0].bluetooth_only = Default::default();

        // Removed on the phone: that says it all.
        f.devices[0].removed_by_peer = true;
        let checks = diagnose(&f, 1_000);
        let removed = checks.iter().find(|c| c.id == "removed-there").expect("removed-there check present");
        assert_eq!(removed.outcome, Outcome::Fail);
        assert_eq!(removed.title, "This PC was removed on Tab M8");
        assert!(!checks.iter().any(|c| c.id == "phone-declined" || c.id == "ap-isolation"), "{checks:?}");
        f.devices[0].removed_by_peer = false;

        // Connected again: neither shows.
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        f.devices[0].reconnect = false;
        let checks = diagnose(&f, 1_000);
        assert!(!checks.iter().any(|c| c.id == "reconnect-off" || c.id == "phone-declined"), "{checks:?}");

        // A second phone gets numbered ids.
        let mut second = device_fact("Pixel", LinkState::Offline { last_seen: None });
        second.reconnect = false;
        f.devices.push(second);
        assert!(diagnose(&f, 1_000).iter().any(|c| c.id == "reconnect-off-1"));
    }

    /// A phone that froze NectarLink goes quiet where it was reached before: the
    /// router was blamed for it (#1555, #1556, #1587).
    #[test]
    fn a_phone_reached_here_before_is_asleep_not_kept_apart() {
        let mut f = facts();
        let mut phone = device_fact("TECNO LI7", LinkState::Offline { last_seen: Some(900) });
        phone.mdns_seen_ago_secs = Some(40);
        phone.mdns_addrs = vec!["192.168.1.55:4242".parse().unwrap()];
        phone.dial_failures = 2;
        f.devices = vec![phone];
        assert!(diagnose(&f, 1_000).iter().any(|c| c.id == "ap-isolation"), "never reached: the router");

        f.devices[0].reached_here_before = true;
        let checks = diagnose(&f, 1_000);
        assert!(!checks.iter().any(|c| c.id == "ap-isolation"), "{checks:?}");
        let quiet = checks.iter().find(|c| c.id == "not-answering").expect("not-answering check present");
        assert_eq!(quiet.outcome, Outcome::Fail);
        assert_eq!(quiet.title, "TECNO LI7 is on this network but stopped answering");
        assert!(quiet.detail.contains("run in the background"), "{}", quiet.detail);
        assert_eq!(quiet.fix, Some("reconnect"));
        // What to change on this phone comes with it.
        assert!(checks.iter().any(|c| c.id == "oem-battery-0"), "{checks:?}");

        // Answering over a relay it isn't asleep: something is between the two.
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 48 };
        let relay = diagnose(&f, 1_000);
        assert!(relay.iter().any(|c| c.id == "ap-isolation"), "{relay:?}");
        assert!(!relay.iter().any(|c| c.id == "not-answering"));

        // A phone nobody has heard for a while may not be on this network at all.
        f.devices[0].link = LinkState::Offline { last_seen: Some(900) };
        f.devices[0].mdns_seen_ago_secs = Some(121);
        assert!(!diagnose(&f, 1_000).iter().any(|c| c.id == "not-answering"));
    }

    /// A paired PC that's off or asleep isn't told about a phone's app and battery settings.
    #[test]
    fn another_pc_gets_no_advice_for_a_phone() {
        let mut f = facts();
        let mut pc = device_fact("DESKTOP-2", LinkState::Offline { last_seen: Some(940) });
        pc.is_pc = true;
        pc.os = "windows".into();
        pc.mdns_seen_ago_secs = Some(40);
        pc.mdns_addrs = vec!["192.168.1.55:4242".parse().unwrap()];
        pc.dial_failures = 2;
        pc.reached_here_before = true;
        f.devices = vec![pc];
        let said = |f: &Facts| -> Vec<(String, String)> {
            let mut checks = diagnose(f, 1_000);
            checks.retain(|c| c.title.contains("DESKTOP-2"));
            checks.into_iter().map(|c| (c.title, c.detail)).collect()
        };
        assert_eq!(
            said(&f),
            [("DESKTOP-2 isn't connected".to_owned(), "Last seen a minute ago.".to_owned())]
        );

        // Never reached here, a router can be what keeps two PCs apart.
        f.devices[0].reached_here_before = false;
        assert!(diagnose(&f, 1_000).iter().any(|c| c.id == "ap-isolation"));

        f.devices[0].declined_by_peer = true;
        assert_eq!(said(&f), [("DESKTOP-2 is turning this PC away".to_owned(), String::new())]);
    }

    /// At home and slow over a relay, with every check fine (#1592, #1662).
    #[test]
    fn a_relayed_phone_says_why_it_may_be_slow() {
        let mut f = facts();
        // No failed dials: connecting forgets them.
        f.devices =
            vec![device_fact("Galaxy A35", LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 700 })];
        let find = |f: &Facts| diagnose(f, 0).into_iter().find(|c| c.id == "relay");
        let away = find(&f).expect("relay check present");
        assert_eq!(away.outcome, Outcome::Info, "it may well be away");
        assert_eq!(away.title, "Galaxy A35 is connected over the internet, not directly");
        assert!(away.detail.contains("same Wi-Fi"), "{}", away.detail);

        f.devices[0].mdns_seen_ago_secs = Some(20);
        f.devices[0].mdns_addrs = vec!["192.168.1.55:4242".parse().unwrap()];
        let here = find(&f).unwrap();
        assert_eq!(here.outcome, Outcome::Warn);
        assert!(here.detail.contains("VPN") && here.detail.contains("guest"), "{}", here.detail);

        // On its hotspot no router is between them, whatever the dials did.
        f.devices[0].is_router = true;
        assert!(diagnose(&f, 0).iter().any(|c| c.id == "hotspot-unreachable"));
        assert!(find(&f).is_none());

        f.devices[0].is_router = false;
        f.devices[0].link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        assert!(find(&f).is_none(), "direct: nothing to say");
    }

    /// A PC on the phone's own hotspot that can't reach it isn't AP
    /// isolation: the phone is the router, and nothing sits between them.
    /// Turning on the PC's own Mobile Hotspot showed it as AP isolation (#1418).
    #[test]
    fn a_phone_that_is_this_pcs_router_is_not_blamed_on_ap_isolation() {
        let mut f = facts();
        let mut phone = device_fact("V2437", LinkState::Offline { last_seen: Some(900) });
        phone.mdns_seen_ago_secs = Some(10);
        phone.mdns_addrs = vec!["192.168.43.1:4242".parse().unwrap()];
        phone.dial_failures = 2;
        f.devices = vec![device_fact("SM-J415F", LinkState::Offline { last_seen: None }), phone];
        assert!(diagnose(&f, 1_000).iter().any(|c| c.id == "ap-isolation-1"), "the baseline is AP isolation");

        f.devices[1].is_router = true;
        let checks = diagnose(&f, 1_000);
        assert!(!checks.iter().any(|c| c.id.starts_with("ap-isolation")), "{checks:?}");
        let hotspot = checks
            .iter()
            .find(|c| c.id == "hotspot-unreachable-1")
            .expect("hotspot-unreachable check present");
        assert_eq!(hotspot.outcome, Outcome::Fail);
        assert_eq!(hotspot.title, "This PC is on V2437's hotspot but can't reach it");
        assert!(hotspot.detail.contains("its own hotspot"), "{}", hotspot.detail);
        assert_eq!(hotspot.fix, Some("reconnect"));

        // Over a relay it's a warning, as AP isolation was.
        f.devices[1].link = LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 48 };
        let relay = diagnose(&f, 1_000);
        let hotspot = relay.iter().find(|c| c.id == "hotspot-unreachable-1").expect("warns on relay");
        assert_eq!(hotspot.outcome, Outcome::Warn);

        // Connected directly: nothing to report.
        f.devices[1].link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        assert!(!diagnose(&f, 1_000).iter().any(|c| c.id.starts_with("hotspot-unreachable")));

        // Reconnecting off still wins, as it does over AP isolation (#964).
        f.devices[1].link = LinkState::Offline { last_seen: Some(900) };
        f.devices[1].reconnect = false;
        let checks = diagnose(&f, 1_000);
        assert!(!checks.iter().any(|c| c.id.starts_with("hotspot-unreachable")), "{checks:?}");
        assert!(checks.iter().any(|c| c.id == "reconnect-off-1"));
    }

    #[test]
    fn oem_battery_guides_match_all_seven_manufacturers_individually() {
        let cases = [
            (Some("SM-S928B"), "Phone", "Samsung", "Device care"),
            (Some("23127PN0CC"), "Xiaomi 14", "Xiaomi", "Battery saver"),
            (Some("CPH2581"), "OnePlus 12", "OnePlus", "App management"),
            (Some("RMX3888"), "My Phone", "Oppo / Realme", "App management"),
            (Some("V2307A"), "vivo X100", "Vivo", "Background power consumption management"),
            (Some("ALN-AL00"), "Huawei Mate 60", "Huawei", "App launch"),
            (Some("INFINIX X6833B"), "Phone", "Infinix / Tecno / itel", "Power Consumption Behavior Control"),
            (Some("TECNO KL5"), "Phone", "Infinix / Tecno / itel", "Power Consumption Behavior Control"),
            (Some("itel A70"), "Phone", "Infinix / Tecno / itel", "Power Consumption Behavior Control"),
            (Some("Pixel 9 Pro"), "Phone", "Pixel", "See all apps"),
        ];
        assert!(oem_battery_guide(Some("Vitelco X1"), "Vitelco").is_none());
        for (model, name, expected_oem, expected_snippet) in cases {
            let (oem, guide) = oem_battery_guide(model, name)
                .unwrap_or_else(|| panic!("expected guide for {model:?} / {name}"));
            assert_eq!(oem, expected_oem);
            assert!(guide.contains(expected_snippet), "{oem}: {guide}");

            let mut f = facts();
            f.devices = vec![DeviceFact {
                name: name.into(),
                is_pc: false,
                model: model.map(str::to_owned),
                os: "android".into(),
                link: LinkState::Offline { last_seen: Some(500) },
                mdns_seen_ago_secs: None,
                mdns_addrs: Vec::new(),
                dial_failures: 0,
                reconnect: true,
                declined_by_peer: false,
                removed_by_peer: false,
                bluetooth_only: Default::default(),
                sleeps: false,
                asleep: false,
                is_router: false,
                reached_here_before: false,
            }];
            let checks = diagnose(&f, 600);
            let oem_checks: Vec<_> = checks.iter().filter(|c| c.id.starts_with("oem-battery-")).collect();
            assert_eq!(oem_checks.len(), 1, "only the matching OEM's guide is shown");
            assert_eq!(oem_checks[0].outcome, Outcome::Warn);
            assert!(oem_checks[0].title.contains(expected_oem), "{}", oem_checks[0].title);
            assert!(oem_checks[0].detail.contains(expected_snippet), "{}", oem_checks[0].detail);
        }
    }

    #[test]
    fn the_pairing_screen_says_what_keeps_phones_out() {
        let firewall = |on, allowed, blocked| Some(windows_checks::Firewall { on, allowed, blocked });
        assert_eq!(pairing_blocker(true, firewall(true, true, false), false, || false), None);
        // No rule for this network's profile (setup's covers private ones), or
        // someone cancelled Windows' prompt, which wins over an allow rule.
        assert_eq!(
            pairing_blocker(true, firewall(true, false, false), false, || false),
            Some(PairingBlocker::Firewall)
        );
        assert_eq!(
            pairing_blocker(true, firewall(true, true, true), false, || false),
            Some(PairingBlocker::Firewall)
        );
        // Off, or unknown: nothing to blame.
        assert_eq!(pairing_blocker(true, firewall(false, false, true), false, || false), None);
        assert_eq!(pairing_blocker(true, None, false, || false), None);
        assert_eq!(pairing_blocker(false, None, false, || false), Some(PairingBlocker::NoNetwork));
        // On a public network the rule never counts: allowing NectarLink again
        // wouldn't help, but taking away a rule that blocks it does.
        let public = |firewall| pairing_blocker(true, firewall, true, || false);
        assert_eq!(public(firewall(true, false, false)), Some(PairingBlocker::PublicNetwork));
        assert_eq!(public(firewall(true, false, true)), Some(PairingBlocker::Firewall));
        assert_eq!(public(firewall(false, false, false)), None);
        assert_eq!(public(firewall(true, true, false)), None, "a rule of the user's own");
        // On Linux, a network its rules aren't for: allowing it again wouldn't help either.
        let elsewhere = |firewall| pairing_blocker(true, firewall, false, || true);
        assert_eq!(elsewhere(firewall(true, false, false)), Some(PairingBlocker::OtherNetwork));
        assert_eq!(elsewhere(firewall(true, false, true)), Some(PairingBlocker::Firewall));
        assert_eq!(elsewhere(firewall(true, true, false)), None);
    }

    #[test]
    fn a_network_the_rules_arent_for_is_named_with_its_port() {
        let mut f = facts();
        f.closed_elsewhere = Some(("134.100.4.7".into(), 7718));
        let find = |f: &Facts| diagnose(f, 0).into_iter().find(|c| c.id == "firewall").unwrap();
        assert_eq!(find(&f).outcome, Outcome::Ok, "a rule of the user's own lets it in");
        f.firewall = Some(windows_checks::Firewall { on: true, allowed: false, blocked: false });
        let row = find(&f);
        assert_eq!((row.outcome, row.fix), (Outcome::Warn, Some("firewall-settings")));
        assert!(row.detail.contains("134.100.4.7") && row.detail.contains("UDP port 7718"), "{}", row.detail);
    }

    #[test]
    fn no_network_and_no_allow_rule() {
        let mut f = facts();
        f.local_address = false;
        f.firewall = Some(windows_checks::Firewall { on: true, allowed: false, blocked: false });
        let checks = diagnose(&f, 0);
        assert_eq!(checks[0].title, "This PC isn't on a network");
        assert_eq!(checks[1].outcome, Outcome::Warn);
        assert_eq!(checks[1].fix, Some("firewall"));
    }

    #[test]
    fn a_public_network_is_to_be_made_private_not_opened() {
        let mut f = facts();
        f.networks = vec![("Cafe".into(), false)];
        f.only_public = true;
        f.firewall = Some(windows_checks::Firewall { on: true, allowed: false, blocked: false });
        let checks = diagnose(&f, 0);
        assert_eq!(checks[0].id, "profile");
        assert_eq!(checks[0].fix, Some("network-settings"));
        assert!(!checks.iter().any(|c| c.fix == Some("firewall")), "{checks:?}");
        // A rule that blocks NectarLink can still be taken away.
        f.firewall = Some(windows_checks::Firewall { on: true, allowed: false, blocked: true });
        assert!(diagnose(&f, 0).iter().any(|c| c.fix == Some("firewall")));
    }

    #[test]
    fn networks_being_identified_get_a_plain_name() {
        assert_eq!(network_name("Loading..."), "This network");
        assert_eq!(network_name("Identifying…"), "This network");
        assert_eq!(network_name("Home 5G"), "Home 5G");
        let mut f = facts();
        f.networks = vec![("This network".into(), false)];
        let checks = diagnose(&f, 0);
        assert_eq!(checks[0].title, "This network is set as a public network");
        let network = checks.iter().find(|c| c.id == "network").unwrap();
        assert_eq!(network.title, "Connected to a network");
    }

    fn link_test(path: ConnectionPath) -> LinkTest {
        LinkTest {
            path,
            samples: 50,
            lost: 0,
            rtt_p50_ms: 1.24,
            rtt_p95_ms: 2.0,
            up_mbps: Some(310.4),
            down_mbps: Some(8.24),
            skipped: None,
        }
    }

    #[test]
    fn link_test_rows_say_the_path_round_trip_and_speed() {
        let row = link_test_row("Pixel", &Ok(link_test(ConnectionPath::UsbNetwork)));
        assert_eq!(row.title, "Pixel");
        assert_eq!(row.detail, "On a USB network · round trip 1.2 ms · 310 Mbit/s up, 8.2 Mbit/s down");
        assert!(row.ok);

        let mut away = link_test(ConnectionPath::Relay);
        away.rtt_p50_ms = 48.6;
        (away.up_mbps, away.down_mbps, away.skipped) = (None, None, Some(ThroughputSkipped::Relay));
        let row = link_test_row("Pixel", &Ok(away));
        assert!(row.detail.starts_with("While away · round trip 49 ms · Speed not tested"), "{}", row.detail);
        assert!(row.detail.contains("mobile data"), "it says why: {}", row.detail);
        assert!(row.ok, "nothing went wrong");

        let mut direct = link_test(ConnectionPath::Lan);
        (direct.up_mbps, direct.down_mbps, direct.skipped) = (None, None, Some(ThroughputSkipped::Internet));
        let row = link_test_row("Pixel", &Ok(direct));
        assert!(row.detail.contains("over the internet, to save mobile data"), "{}", row.detail);
        assert!(row.ok);

        let mut old = link_test(ConnectionPath::Lan);
        (old.up_mbps, old.down_mbps, old.skipped) = (None, None, Some(ThroughputSkipped::Unsupported));
        old.lost = 2;
        old.samples = 48;
        let row = link_test_row("Pixel", &Ok(old));
        assert_eq!(
            row.detail,
            "On this network · round trip 1.2 ms · Testing the speed needs a newer NectarLink on Pixel · \
             2 of 50 pings lost"
        );
        assert!(!row.ok, "pings were lost");

        let mut broke = link_test(ConnectionPath::Usb);
        broke.skipped = Some(ThroughputSkipped::Failed);
        assert!(link_test_row("Pixel", &Ok(broke)).detail.ends_with("The speed test broke off. Try again."));
        assert!(!link_test_row("Pixel", &Err(nectarlink_core::Error::Timeout)).ok);
        assert_eq!(
            link_test_row("Pixel", &Err(nectarlink_core::Error::Offline)).detail,
            "Not connected right now."
        );
    }

    #[test]
    fn numbers_are_as_precise_as_they_need() {
        assert_eq!(short_number(0.84), "0.8");
        assert_eq!(short_number(9.94), "9.9");
        assert_eq!(short_number(10.0), "10");
        assert_eq!(short_number(941.6), "942");
    }

    #[test]
    fn times_read_naturally() {
        assert_eq!(ago(10), "just now");
        assert_eq!(ago(90), "a minute ago");
        assert_eq!(ago(600), "10 minutes ago");
        assert_eq!(ago(5400), "an hour ago");
        assert_eq!(ago(3 * 86400), "3 days ago");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn includes_linux_readiness_checks_and_platform_titles() {
        let mut f = facts();
        f.linux_checks = vec![
            (
                "linux-appindicator".into(),
                "GNOME system tray extension not detected".into(),
                false,
                "Install gnome-shell-extension-appindicator".into(),
                None,
            ),
            (
                "linux-fuse".into(),
                "Phone storage can open in your file manager".into(),
                true,
                String::new(),
                None,
            ),
        ];
        let checks = diagnose(&f, 0);
        let fw = checks.iter().find(|c| c.id == "firewall").expect("firewall check");
        assert_eq!(fw.title, "The firewall lets your phone connect");
        let appind = checks.iter().find(|c| c.id == "linux-appindicator").expect("appindicator check");
        assert_eq!(appind.outcome, Outcome::Warn);
        let fuse = checks.iter().find(|c| c.id == "linux-fuse").expect("fuse check");
        assert_eq!(fuse.outcome, Outcome::Ok);
    }
}
