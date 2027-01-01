// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the Connection Doctor looks at on Windows: the firewall's rules for
//! this app, the network's profile (Public networks hide the PC), whether
//! there's a network at all, and VPNs, which often keep phones out.

#![allow(unsafe_code)]

use std::{
    collections::HashSet, os::windows::process::CommandExt, path::Path, process::Command, time::Duration,
};

use windows::{
    Win32::{
        NetworkManagement::{
            IpHelper::{
                FreeMibTable, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
                GetIpForwardTable2, IP_ADAPTER_ADDRESSES_LH, MIB_IPFORWARD_TABLE2,
            },
            WindowsFirewall::{
                INetFwPolicy2, INetFwRule, NET_FW_ACTION_ALLOW, NET_FW_ACTION_BLOCK, NET_FW_RULE_DIR_IN,
                NetFwPolicy2,
            },
        },
        Networking::{
            NetworkListManager::{
                INetwork, INetworkCostManager, INetworkListManager, NLM_CONNECTION_COST_FIXED,
                NLM_CONNECTION_COST_OVERDATALIMIT, NLM_CONNECTION_COST_ROAMING, NLM_CONNECTION_COST_VARIABLE,
                NLM_ENUM_NETWORK_CONNECTED, NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED,
                NLM_NETWORK_CATEGORY_PRIVATE, NLM_NETWORK_CATEGORY_PUBLIC, NetworkListManager,
            },
            WinSock::AF_UNSPEC,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDispatch},
            Ole::IEnumVARIANT,
            Variant::{VARIANT, VariantClear},
        },
        UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW},
    },
    core::{GUID, Interface, w},
};

use super::with_com;

/// The firewall's view of this app, for incoming connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Firewall {
    /// The firewall is on for the current network's profile.
    pub on: bool,
    /// An enabled rule lets the app in on the current profile.
    pub allowed: bool,
    /// An enabled rule blocks the app (Windows adds one when someone
    /// cancels its "allow access" prompt), which wins over allow rules.
    pub blocked: bool,
}

/// How Windows treats the network the PC is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    /// Private or domain: devices on it can find this PC.
    pub trusted: bool,
}

/// The firewall's rules for `exe`.
pub fn firewall(exe: &Path) -> windows::core::Result<Firewall> {
    let exe = exe.to_string_lossy().to_lowercase();
    with_com(|| {
        // SAFETY: COM calls on live objects; every VARIANT is cleared.
        unsafe {
            let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
            let profiles = policy.CurrentProfileTypes()?;
            let mut on = false;
            for bit in [1, 2, 4] {
                if profiles & bit != 0
                    && policy
                        .get_FirewallEnabled(
                            windows::Win32::NetworkManagement::WindowsFirewall::NET_FW_PROFILE_TYPE2(bit),
                        )?
                        .as_bool()
                {
                    on = true;
                }
            }
            let mut result = Firewall { on, ..Firewall::default() };
            let rules = policy.Rules()?;
            let all: IEnumVARIANT = rules._NewEnum()?.cast()?;
            let mut read = 0;
            loop {
                let mut item = [VARIANT::default()];
                let mut fetched = 0;
                if all.Next(&mut item, &mut fetched).is_err() || fetched == 0 {
                    break;
                }
                // The collection hands out rules as IDispatch VARIANTs.
                let rule = IDispatch::try_from(&item[0]).ok().and_then(|d| d.cast::<INetFwRule>().ok());
                let _ = VariantClear(&mut item[0]);
                let Some(rule) = rule else { continue };
                read += 1;
                let applies = rule.Enabled().is_ok_and(|e| e.as_bool())
                    && rule.Direction().is_ok_and(|d| d == NET_FW_RULE_DIR_IN)
                    && rule.Profiles().is_ok_and(|p| p & profiles != 0)
                    && rule.ApplicationName().is_ok_and(|a| a.display().to_string().to_lowercase() == exe);
                if !applies {
                    continue;
                }
                match rule.Action() {
                    Ok(a) if a == NET_FW_ACTION_ALLOW => result.allowed = true,
                    Ok(a) if a == NET_FW_ACTION_BLOCK => result.blocked = true,
                    _ => {}
                }
            }
            // Windows always has rules. None read means the answer can't be
            // trusted, and "not allowed" would send people chasing nothing.
            if read == 0 {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            Ok(result)
        }
    })
}

/// What `look` makes of each network the PC is connected to.
fn connected_networks<T>(
    mut look: impl FnMut(&INetwork) -> windows::core::Result<T>,
) -> windows::core::Result<Vec<T>> {
    with_com(|| {
        // SAFETY: COM calls on live objects.
        unsafe {
            let manager: INetworkListManager =
                CoCreateInstance(&NetworkListManager, None, CLSCTX_INPROC_SERVER)?;
            let list = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED)?;
            let mut seen = Vec::new();
            loop {
                let mut item: [Option<INetwork>; 1] = [None];
                let mut fetched = 0;
                if list.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 {
                    break;
                }
                let Some(network) = item[0].take() else { break };
                seen.push(look(&network)?);
            }
            Ok(seen)
        }
    })
}

/// The networks the PC is connected to.
pub fn networks() -> windows::core::Result<Vec<Network>> {
    connected_networks(|network| {
        // SAFETY: COM calls on a live object.
        unsafe {
            let category = network.GetCategory()?;
            Ok(Network {
                name: network.GetName().map(|n| n.display().to_string()).unwrap_or_default(),
                trusted: category == NLM_NETWORK_CATEGORY_PRIVATE
                    || category == NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED,
            })
        }
    })
}

/// The public network a phone would come in through, by its name and what [`set_private`]
/// knows it by: the one with the internet, since others are mostly a virtual machine's.
pub fn public_network() -> Option<(String, String)> {
    let all = connected_networks(|network| {
        // SAFETY: COM calls on a live object.
        unsafe {
            let public = network.GetCategory()? == NLM_NETWORK_CATEGORY_PUBLIC;
            let internet = network.IsConnectedToInternet().is_ok_and(|on| on.as_bool());
            let name = network.GetName().map(|n| n.display().to_string()).unwrap_or_default();
            Ok(public.then_some((internet, name, network_word(&network.GetNetworkId()?))))
        }
    });
    let public: Vec<_> = all.ok()?.into_iter().flatten().collect();
    let one = public.iter().position(|(internet, ..)| *internet).unwrap_or(0);
    public.into_iter().nth(one).map(|(_, name, id)| (name, id))
}

/// A network's ID as it's handed to the elevated copy.
fn network_word(id: &GUID) -> String {
    format!("{:032x}", id.to_u128())
}

fn network_id(word: &str) -> Option<GUID> {
    let hex = word.len() == 32 && word.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| u128::from_str_radix(word, 16).ok().map(GUID::from_u128)).flatten()
}

/// Asks for administrator rights and sets the network `id` ([`public_network`]) to Private,
/// for every app. `None` if the user said no.
pub fn set_private(id: &str) -> Option<bool> {
    let word = network_word(&network_id(id)?);
    let exe = std::env::current_exe().ok()?;
    match super::elevated::start(&exe, &format!("{SET_PRIVATE} {word}")) {
        Ok(child) => Some(child.wait(Duration::from_secs(15)) == Some(0)),
        Err(super::elevated::Error::Declined) => None,
        Err(_) => Some(false),
    }
}

pub const SET_PRIVATE: &str = "--set-network-private";

/// The elevated copy: sets the network `word` names to Private, if the PC is on it and it's
/// a public one now. A company's rules may not allow it.
pub fn set_network_private(word: &str) -> bool {
    let Some(id) = network_id(word) else { return false };
    let set = connected_networks(|network| {
        // SAFETY: COM calls on a live object.
        unsafe {
            if network.GetNetworkId()? != id || network.GetCategory()? != NLM_NETWORK_CATEGORY_PUBLIC {
                return Ok(false);
            }
            network.SetCategory(NLM_NETWORK_CATEGORY_PRIVATE)?;
            Ok(network.GetCategory()? == NLM_NETWORK_CATEGORY_PRIVATE)
        }
    });
    set.is_ok_and(|set| set.contains(&true))
}

/// Whether the PC's connection to the internet costs by the megabyte: a phone's hotspot, a mobile
/// contract, or a network the user marked as metered. What Windows doesn't say counts as free.
pub fn network_is_metered() -> bool {
    let cost = with_com(|| -> windows::core::Result<u32> {
        // SAFETY: COM calls on a live object, with an out pointer that lives across the call. No
        // address asks about the internet as a whole.
        unsafe {
            let manager: INetworkCostManager =
                CoCreateInstance(&NetworkListManager, None, CLSCTX_INPROC_SERVER)?;
            let mut cost = 0;
            manager.GetCost(&mut cost, std::ptr::null())?;
            Ok(cost)
        }
    });
    cost.is_ok_and(costs)
}

/// What Windows says a connection costs, as flags.
fn costs(cost: u32) -> bool {
    let paid = [
        NLM_CONNECTION_COST_FIXED,
        NLM_CONNECTION_COST_VARIABLE,
        NLM_CONNECTION_COST_OVERDATALIMIT,
        NLM_CONNECTION_COST_ROAMING,
    ];
    paid.iter().any(|flag| cost & flag.0 as u32 != 0)
}

/// What the network adapters say: whether one has a local address, and the
/// name of a VPN that's up and carries the internet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Adapters {
    pub local_address: bool,
    pub vpn: Option<String>,
}

const IF_TYPE_PPP: u32 = 23;
const IF_TYPE_TUNNEL: u32 = 131;

/// Whether an adapter that's up, of interface type `kind` and with
/// `description` (lowercase), is a VPN. Windows' own IPv6 transition tunnels
/// (Teredo, IP-HTTPS, 6to4, ISATAP) and a PPPoE internet connection are
/// tunnel or PPP adapters too, but not VPNs (#662).
fn is_vpn(kind: u32, description: &str) -> bool {
    let builtin = ["teredo", "ip-https", "6to4", "isatap", "pppoe"].iter().any(|w| description.contains(w));
    let named = ["vpn", "wireguard", "tap-windows", "openvpn", "tailscale", "zerotier"]
        .iter()
        .any(|w| description.contains(w));
    named || (!builtin && (kind == IF_TYPE_PPP || kind == IF_TYPE_TUNNEL))
}

/// The interfaces that carry the internet: a default route (`0.0.0.0/0`,
/// `::/0`) or OpenVPN's two halves of one (`0.0.0.0/1`, `128.0.0.0/1`).
/// `None` when the route table can't be read.
fn internet_interfaces() -> Option<HashSet<u32>> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    // SAFETY: GetIpForwardTable2 allocates the table, which is read only as
    // NumEntries rows and freed with FreeMibTable.
    unsafe {
        if GetIpForwardTable2(AF_UNSPEC, &mut table).is_err() || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let found = rows
            .iter()
            .filter(|row| row.DestinationPrefix.PrefixLength <= 1)
            .map(|row| row.InterfaceIndex)
            .collect();
        FreeMibTable(table.cast());
        Some(found)
    }
}

/// Whether a VPN adapter with these interface indexes (IPv4, IPv6; 0 when it
/// has none) can keep phones out. One that only carries its own network, like
/// Tailscale without an exit node, leaves the local network alone (#774).
/// When the routes are unknown, it's assumed it can.
fn vpn_takes_the_internet(indexes: [u32; 2], internet: Option<&HashSet<u32>>) -> bool {
    internet.is_none_or(|set| indexes.iter().any(|index| *index != 0 && set.contains(index)))
}

pub fn adapters() -> Adapters {
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    let mut found = Adapters::default();
    let internet = internet_interfaces();
    let mut size: u32 = 32 * 1024;
    let mut buffer = vec![0u8; size as usize];
    // SAFETY: the buffer is sized as GetAdaptersAddresses asks (retried
    // once when too small) and only read as the linked list it fills in.
    unsafe {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
        let mut status = GetAdaptersAddresses(
            u32::from(AF_UNSPEC.0),
            flags,
            None,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
        );
        if status == 111 {
            // ERROR_BUFFER_OVERFLOW
            buffer = vec![0u8; size as usize];
            status = GetAdaptersAddresses(
                u32::from(AF_UNSPEC.0),
                flags,
                None,
                Some(buffer.as_mut_ptr().cast()),
                &mut size,
            );
        }
        if status != 0 {
            return found;
        }
        let mut adapter = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while let Some(a) = adapter.as_ref() {
            let up = a.OperStatus.0 == 1;
            let description = a.Description.to_string().unwrap_or_default();
            let kind = a.IfType;
            if up && kind != IF_TYPE_SOFTWARE_LOOPBACK {
                if is_vpn(kind, &description.to_lowercase()) {
                    let indexes = [a.Anonymous1.Anonymous.IfIndex, a.Ipv6IfIndex];
                    if found.vpn.is_none() && vpn_takes_the_internet(indexes, internet.as_ref()) {
                        let name = a.FriendlyName.to_string().unwrap_or_default();
                        found.vpn = Some(if name.trim().is_empty() { description } else { name });
                    }
                } else {
                    let mut unicast = a.FirstUnicastAddress;
                    while let Some(u) = unicast.as_ref() {
                        let addr = u.Address.lpSockaddr;
                        // AF_INET with a non link-local address.
                        if !addr.is_null() && (*addr).sa_family.0 == 2 {
                            let bytes = &(*addr).sa_data;
                            let first = bytes[2] as u8;
                            let second = bytes[3] as u8;
                            if !(first == 169 && second == 254) && first != 127 {
                                found.local_address = true;
                            }
                        }
                        unicast = u.Next;
                    }
                }
            }
            adapter = a.Next;
        }
    }
    found
}

/// NectarLink's own firewall rule, named as setup names it
/// (desktop/installer/nectarlink.nsi). Never NectarLink itself: that's what
/// Windows names the rules it makes from its "allow access" prompt.
const FIREWALL_RULE: &str = "NectarLink phone connections";

/// Where NectarLink's own rule lets devices in, as setup's does: private and
/// domain networks. Never public ones: on a café's Wi-Fi nobody else there has
/// any business reaching this PC, and a home network Windows took for a public
/// one is put right by setting it to Private.
const FIREWALL_PROFILES: &str = "profile=private,domain";

/// Lets `exe` through the firewall on [`FIREWALL_PROFILES`], removing any
/// rules that block it. Asks for administrator rights (the UAC prompt) and
/// waits until it's done; `Ok(false)` if the user said no.
pub fn fix_firewall(exe: &Path) -> windows::core::Result<bool> {
    if super::scope::only_me() {
        return Ok(fix_firewall_for_own_copy(exe));
    }
    Ok(super::elevated::start(exe, FIX_FIREWALL)
        .is_ok_and(|child| child.wait(Duration::from_secs(15)) == Some(0)))
}

/// The rule for a copy that's only one account's. Setup for everyone replaces its own by name.
const OWN_COPYS_RULE: &str = "NectarLink phone connections, one account";

/// The same for a copy other programs of this account can change: it's Windows' own command prompt
/// and netsh that get administrator rights, never this program.
fn fix_firewall_for_own_copy(exe: &Path) -> bool {
    let Some(windows) = super::admin_folder::windows_dir() else { return false };
    let system = windows.join("System32");
    let Some(commands) = own_copys_commands(&system.join("netsh.exe"), exe) else {
        tracing::warn!("this folder's name can't be given to the firewall; its settings open instead");
        return false;
    };
    super::elevated::start(&system.join("cmd.exe"), &commands)
        .is_ok_and(|child| child.wait(Duration::from_secs(15)) == Some(0))
}

/// `None` for a path the command prompt would read as something else.
fn own_copys_commands(netsh: &Path, exe: &Path) -> Option<String> {
    let (netsh, exe) = (netsh.to_str()?, exe.to_str()?);
    let exe = exe.strip_prefix(r"\\?\").unwrap_or(exe);
    if [netsh, exe].iter().any(|path| path.contains(['"', '%', '!', '^'])) {
        return None;
    }
    let rule = format!(r#""{netsh}" advfirewall firewall"#);
    Some(format!(
        r#"/d /v:off /s /c "{rule} delete rule name=all dir=in program="{exe}" & {rule} add rule name="{OWN_COPYS_RULE}" dir=in action=allow program="{exe}" enable=yes {FIREWALL_PROFILES}""#
    ))
}

pub const FIX_FIREWALL: &str = "--fix-own-firewall";

/// The elevated copy only changes rules for its own executable.
pub fn allow_this_copy() -> bool {
    let (Some(windows), Ok(exe)) = (super::admin_folder::windows_dir(), std::env::current_exe()) else {
        return false;
    };
    let exe = exe.to_string_lossy();
    let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe);
    let program = format!("program={exe}");
    let name = format!("name={FIREWALL_RULE}");
    let run = |action: &str, args: &[&str]| {
        Command::new(windows.join("System32").join("netsh.exe"))
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .args(["advfirewall", "firewall", action, "rule"])
            .args(args)
            .arg("dir=in")
            .status()
            .is_ok_and(|s| s.success())
    };
    // A missing old rule is fine.
    run("delete", &["name=all", &program]);
    run("delete", &[&name]);
    run("add", &[&name, "action=allow", &program, "enable=yes", FIREWALL_PROFILES])
}

/// Opens Windows Defender Firewall's Control Panel / settings page so the user
/// can inspect or toggle NectarLink directly.
pub fn open_firewall_settings() -> bool {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("open"),
        lpFile: w!("control.exe"),
        lpParameters: w!("firewall.cpl"),
        nShow: windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: valid SHELLEXECUTEINFOW with static wide strings.
    if unsafe { ShellExecuteExW(&mut info) }.is_ok() {
        return true;
    }
    crate::platform::shell::open_url("firewall.cpl")
        .or_else(|_| crate::platform::shell::open_url("ms-settings:windowsdefender"))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_firewall_and_networks() {
        // Whatever this machine's state, the questions get answers.
        let exe = std::env::current_exe().unwrap();
        firewall(&exe).expect("firewall rules");
        networks().expect("networks");
        let _ = network_is_metered();
    }

    #[test]
    fn only_a_network_id_is_taken_for_one() {
        let id = GUID::from_u128(0x0a45c254_df1c_4efd_8020_67d146a850e0);
        assert_eq!(network_word(&id), "0a45c254df1c4efd802067d146a850e0");
        assert_eq!(network_id(&network_word(&id)), Some(id));
        for other in ["", "1", "+a45c254df1c4efd802067d146a850e0", "0a45c254df1c4efd802067d146a850e0 --quit"]
        {
            assert_eq!(network_id(other), None, "{other}");
            assert!(!set_network_private(other));
        }
        // Not one this PC is on.
        assert!(!set_network_private(&network_word(&id)));
        let _ = public_network();
    }

    #[test]
    fn only_a_network_that_costs_something_is_metered() {
        const APPROACHING: u32 = 0x8_0000;
        for (cost, metered) in [
            (0, false),
            (1, false),
            (2, true),
            (4, true),
            (1 | 0x1_0000, true),
            (1 | 0x4_0000, true),
            (1 | APPROACHING, false),
        ] {
            assert_eq!(costs(cost), metered, "{cost:#x}");
        }
        let _ = adapters();
        internet_interfaces().expect("route table");
    }

    #[test]
    fn the_doctors_rule_covers_the_same_networks_as_setups() {
        let setup = include_str!("../../../installer/nectarlink.nsi");
        let rules: Vec<&str> =
            setup.lines().filter(|l| l.contains("advfirewall firewall add rule")).collect();
        assert!(!rules.is_empty(), "setup adds a rule");
        for rule in rules {
            assert!(rule.contains(&format!(" {FIREWALL_PROFILES} ")), "{rule}");
        }
    }

    #[test]
    fn a_copy_of_ones_own_never_gets_the_firewalls_rights_itself() {
        let netsh = Path::new(r"C:\Windows\System32\netsh.exe");
        let exe = Path::new(r"C:\Users\A & B\AppData\Local\Programs\Nectarlink\nectarlink-desktop.exe");
        let commands = own_copys_commands(netsh, exe).unwrap();
        assert_eq!(
            commands,
            concat!(
                r#"/d /v:off /s /c ""C:\Windows\System32\netsh.exe" advfirewall firewall delete rule name=all dir=in "#,
                r#"program="C:\Users\A & B\AppData\Local\Programs\Nectarlink\nectarlink-desktop.exe" & "#,
                r#""C:\Windows\System32\netsh.exe" advfirewall firewall add rule "#,
                r#"name="NectarLink phone connections, one account" dir=in action=allow "#,
                r#"program="C:\Users\A & B\AppData\Local\Programs\Nectarlink\nectarlink-desktop.exe" "#,
                r#"enable=yes profile=private,domain""#,
            )
        );
        for name in ["%TEMP%", "a^b", "a!b", "a\"b"] {
            assert_eq!(own_copys_commands(netsh, &Path::new(r"C:\Users").join(name)), None, "{name}");
        }
        assert!(!OWN_COPYS_RULE.eq_ignore_ascii_case(FIREWALL_RULE), "setup would take it out");
    }

    #[test]
    fn only_a_vpn_that_takes_the_internet_counts() {
        let internet: HashSet<u32> = [12, 40].into();
        // #774: Tailscale without an exit node carries only the tailnet.
        assert!(!vpn_takes_the_internet([25, 25], Some(&internet)));
        assert!(vpn_takes_the_internet([40, 0], Some(&internet)), "a full tunnel over IPv4");
        assert!(vpn_takes_the_internet([0, 12], Some(&internet)), "a full tunnel over IPv6");
        assert!(!vpn_takes_the_internet([0, 0], Some(&HashSet::from([0]))), "0 is no interface");
        assert!(vpn_takes_the_internet([25, 25], None), "unknown routes keep the warning");
    }

    #[test]
    fn windows_own_tunnels_arent_vpns() {
        assert!(is_vpn(IF_TYPE_TUNNEL, "wireguard tunnel"));
        assert!(is_vpn(IF_TYPE_PPP, "wan miniport (ikev2)"));
        assert!(is_vpn(6, "tailscale tunnel"));
        assert!(is_vpn(53, "tap-windows adapter v9"));
        // #662: not VPNs, though Windows calls them tunnels or PPP.
        assert!(!is_vpn(IF_TYPE_TUNNEL, "teredo tunneling pseudo-interface"));
        assert!(!is_vpn(IF_TYPE_TUNNEL, "microsoft ip-https platform adapter"));
        assert!(!is_vpn(IF_TYPE_TUNNEL, "microsoft 6to4 adapter"));
        assert!(!is_vpn(IF_TYPE_TUNNEL, "microsoft isatap adapter"));
        assert!(!is_vpn(IF_TYPE_PPP, "wan miniport (pppoe)"));
        assert!(!is_vpn(71, "intel(r) wi-fi 6e ax211 160mhz"));
    }
}
