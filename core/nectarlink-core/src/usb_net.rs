// SPDX-License-Identifier: MPL-2.0
//! This device's own networks, and which of them is a USB network: the
//! phone's USB tethering (RNDIS or NCM) seen from either end (#726).
//!
//! A session on such a network is a direct IP path like any other, so it
//! used to read as the local network. The path's remote address is matched
//! against the subnets of this device's interfaces (longest prefix wins;
//! iroh binds the wildcard address, so a path has no local address to go
//! by), and the interface that holds it says whether it's USB:
//!
//! - Windows: the adapter's description names Remote NDIS or USB NCM.
//! - Linux: the interface's driver is `rndis_host` or `cdc_ncm`.
//! - Android: the interface is one tethering names `rndis0`, `ncm0` or `usb0`.
//! - Elsewhere (macOS) nothing is: the path stays the local network.

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use netdev::ipnet::IpNet;

/// How old a reading gets before [`LocalNetworks::recent`] reads the OS again, for
/// what sessions ask on every heartbeat: longer than the 7 s a heartbeat's
/// evidence covers, and dropped anyway on a network change
/// ([`LocalNetworks::forget`]).
const NETS_FRESH: Duration = Duration::from_secs(30);
/// How old a reading may be for what has to follow the network closely: whether a
/// peer is this device's router (the hotspot check admits it, and on a Mac nothing
/// reports joining a new network).
pub(crate) const LIVE_FRESH: Duration = Duration::from_secs(5);

/// One address of one of this device's interfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LocalNet {
    /// The interface's address and prefix.
    pub net: IpNet,
    /// The OS's index of the interface (an IPv6 link-local scope).
    pub index: u32,
    /// The interface is a USB network adapter.
    pub usb: bool,
    /// The interface leads somewhere else: a VPN, or mobile data. A private address
    /// behind it can be anywhere.
    pub tunnel: bool,
    /// The interface sends through a router. A virtual machine's or a container's adapter
    /// has none.
    pub routed: bool,
}

/// One reading of this device's interfaces that are up, loopback left out.
#[derive(Debug)]
pub(crate) struct Reading {
    /// Every address of every interface.
    pub nets: Vec<LocalNet>,
    /// The same addresses alone, shared rather than copied per heartbeat.
    pub ips: Arc<[IpNet]>,
    /// The routers the default interface sends through (an IPv4 and an IPv6
    /// one, usually); empty when the OS doesn't say (#945).
    pub gateways: Vec<crate::session::Gateway>,
}

/// This device's interfaces, one cache for every caller: one read of the OS refreshes
/// everything. Sessions ask on every heartbeat and every time they say how they're
/// connected ([`Self::recent`]), so those cost a lock and an `Arc` clone: a read can take
/// seconds on Windows, while it asks a router that's gone for its hardware address.
#[derive(Debug)]
pub(crate) struct LocalNetworks {
    state: Mutex<State>,
    source: fn() -> Reading,
}

#[derive(Debug, Default)]
struct State {
    cached: Option<(Instant, Arc<Reading>)>,
    /// Counts the network changes, so a read begun before one isn't kept after it.
    changes: u64,
    /// A read for [`LocalNetworks::recent`] is under way.
    refreshing: bool,
}

impl Default for LocalNetworks {
    fn default() -> Self {
        Self { state: Mutex::default(), source: read }
    }
}

impl LocalNetworks {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The interfaces as last read, read again from the OS once older than
    /// `fresh`.
    pub(crate) fn get(&self, fresh: Duration) -> Arc<Reading> {
        let changes = {
            let state = self.state();
            if let Some((at, reading)) = state.cached.as_ref()
                && at.elapsed() < fresh
            {
                return reading.clone();
            }
            state.changes
        };
        self.read_now(changes)
    }

    /// The interfaces as last read. Once that's half a minute ago the OS is read again in
    /// the background, and this one is still given meanwhile.
    pub(crate) fn recent(self: &Arc<Self>) -> Arc<Reading> {
        let mut state = self.state();
        let changes = state.changes;
        let Some((at, reading)) = state.cached.clone() else {
            drop(state);
            return self.read_now(changes);
        };
        if at.elapsed() >= NETS_FRESH && !state.refreshing {
            state.refreshing = true;
            let networks = self.clone();
            // A thread of its own: callers aren't always on the runtime.
            let started = std::thread::Builder::new().name("networks".into()).spawn(move || {
                networks.read_now(changes);
                networks.state().refreshing = false;
            });
            state.refreshing = started.is_ok();
        }
        reading
    }

    /// Reads the OS, without holding anyone else up, and keeps the result unless the
    /// network changed since `changes`.
    fn read_now(&self, changes: u64) -> Arc<Reading> {
        let reading = Arc::new((self.source)());
        let mut state = self.state();
        if state.changes == changes {
            state.cached = Some((Instant::now(), reading.clone()));
        }
        reading
    }

    /// Drops the reading, so the next caller reads the OS: the platform said
    /// the network changed (`Node::network_changed`).
    pub(crate) fn forget(&self) {
        let mut state = self.state();
        state.cached = None;
        state.changes += 1;
    }

    /// Whether `addr`, a direct path's remote address, is reached through
    /// one of this device's USB network adapters.
    pub(crate) fn on_usb_network(self: &Arc<Self>, addr: SocketAddr) -> bool {
        on_usb_network(addr, &self.recent().nets)
    }
}

/// Whether `ip`, a private address, is on a network this device is on itself, rather than
/// at the other end of a VPN: the most specific subnet that holds it belongs to an
/// interface that's no tunnel. One no interface holds goes through a router, and nothing
/// says how far. `true` when the OS lists no networks at all.
pub(crate) fn on_own_network(ip: IpAddr, nets: &[LocalNet]) -> bool {
    let ip = ip.to_canonical();
    // Every interface has the link-local range; a VPN doesn't carry it.
    let link_local = match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    if ip.is_loopback() || link_local || nets.is_empty() {
        return true;
    }
    let holding = || nets.iter().filter(|n| n.net.contains(&ip));
    let Some(narrowest) = holding().map(|n| n.net.prefix_len()).max() else { return false };
    holding().filter(|n| n.net.prefix_len() == narrowest).all(|n| !n.tunnel)
}

fn read() -> Reading {
    let mut nets = Vec::new();
    let mut gateways = Vec::new();
    for nic in netdev::get_interfaces().into_iter().filter(|nic| nic.is_up() && !nic.is_loopback()) {
        if nic.default
            && let Some(gateway) = &nic.gateway
        {
            let mac = gateway.mac_addr.octets();
            let ips = gateway.ipv4.iter().map(|ip| IpAddr::V4(*ip));
            let ips = ips.chain(gateway.ipv6.iter().map(|ip| IpAddr::V6(*ip)));
            gateways.extend(ips.map(|ip| crate::session::Gateway { ip: ip.to_canonical(), mac }));
        }
        let usb = is_usb_network_adapter(&nic);
        let tunnel = is_tunnel(&nic);
        let routed = nic.gateway.as_ref().is_some_and(|g| !g.ipv4.is_empty() || !g.ipv6.is_empty());
        let index = nic.index;
        let v4 = nic.ipv4.into_iter().map(IpNet::V4);
        let v6 = nic.ipv6.into_iter().map(IpNet::V6);
        nets.extend(v4.chain(v6).map(|net| LocalNet { net, index, usb, tunnel, routed }));
    }
    let ips = nets.iter().map(|n| n.net).collect();
    Reading { nets, ips, gateways }
}

/// Whether `addr` lies on a USB network among `nets`: the most specific
/// subnet that holds it belongs to a USB adapter. An IPv6 link-local
/// address is on every interface's `fe80::/64`, so its scope picks the
/// interface instead; without a scope it can't be told and isn't.
pub(crate) fn on_usb_network(addr: SocketAddr, nets: &[LocalNet]) -> bool {
    let ip = addr.ip().to_canonical();
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if let (SocketAddr::V6(v6), IpAddr::V6(ip6)) = (addr, ip)
        && ip6.is_unicast_link_local()
    {
        return v6.scope_id() != 0 && nets.iter().any(|n| n.usb && n.index == v6.scope_id());
    }
    nets.iter().filter(|n| n.net.contains(&ip)).max_by_key(|n| n.net.prefix_len()).is_some_and(|n| n.usb)
}

/// Whether `nic` is a VPN's or mobile data's rather than a network of this place.
fn is_tunnel(nic: &netdev::Interface) -> bool {
    use netdev::prelude::InterfaceType as T;
    // Proprietary: how Windows lists WireGuard and other Wintun adapters.
    matches!(
        nic.if_type,
        T::Ppp | T::Slip | T::Tunnel | T::ProprietaryVirtual | T::Wwan | T::Wwanpp | T::Wwanpp2
    ) || nic.is_point_to_point()
        || named_as_tunnel(&nic.name, nic.description.as_deref().unwrap_or_default())
}

/// VPNs whose adapter passes for Ethernet, by the interface's name (Linux, Android, macOS)
/// or its description (Windows).
fn named_as_tunnel(name: &str, description: &str) -> bool {
    let description = description.to_ascii_lowercase();
    ["tun", "tap", "wg", "ppp", "ipsec", "rmnet", "ccmni"].iter().any(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '_' | '-')))
    }) || ["tap-", "vpn", "wireguard", "wintun", "tunnel"].iter().any(|word| description.contains(word))
}

fn is_usb_network_adapter(nic: &netdev::Interface) -> bool {
    #[cfg(windows)]
    {
        nic.description.as_deref().is_some_and(windows_description_is_usb_network)
    }
    #[cfg(target_os = "android")]
    {
        android_name_is_usb_network(&nic.name)
    }
    #[cfg(target_os = "linux")]
    {
        linux_driver(&nic.name).is_some_and(|driver| linux_driver_is_usb_network(&driver))
    }
    #[cfg(not(any(windows, target_os = "android", target_os = "linux")))]
    {
        let _ = nic;
        false
    }
}

/// Windows names a phone's tethering adapter after its driver: "Remote
/// NDIS based Internet Sharing Device", "SAMSUNG Mobile USB Remote NDIS
/// Network Device", "UsbNcm Host Device".
#[cfg(any(windows, test))]
fn windows_description_is_usb_network(description: &str) -> bool {
    let description = description.to_ascii_lowercase();
    ["remote ndis", "usbncm", "usb ncm"].iter().any(|name| description.contains(name))
}

/// The driver bound to a Linux interface, from sysfs.
#[cfg(target_os = "linux")]
fn linux_driver(name: &str) -> Option<String> {
    let link =
        std::fs::read_link(std::path::Path::new("/sys/class/net").join(name).join("device/driver")).ok()?;
    Some(link.file_name()?.to_str()?.to_owned())
}

/// RNDIS phones bind `rndis_host`, NCM phones `cdc_ncm`. `cdc_ether` is
/// left out: Android doesn't tether over ECM, and USB Ethernet adapters
/// often use it.
#[cfg(any(target_os = "linux", test))]
fn linux_driver_is_usb_network(driver: &str) -> bool {
    matches!(driver, "rndis_host" | "cdc_ncm")
}

/// The names Android's tethering gives the USB interface.
#[cfg(any(target_os = "android", test))]
fn android_name_is_usb_network(name: &str) -> bool {
    ["rndis", "ncm", "usb"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(cidr: &str, index: u32, usb: bool) -> LocalNet {
        LocalNet { net: cidr.parse().unwrap(), index, usb, tunnel: false, routed: false }
    }

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    /// A PC on Wi-Fi with a phone's USB tethering plugged in.
    fn pc() -> Vec<LocalNet> {
        vec![
            net("192.168.1.20/24", 3, false),
            net("2001:db8:1::20/64", 3, false),
            net("fe80::1/64", 3, false),
            net("192.168.42.17/24", 9, true),
            net("fe80::9/64", 9, true),
        ]
    }

    /// Windows waits whole seconds for the hardware address of a router that doesn't answer.
    /// The heartbeat read the networks on the connection's thread, and nothing was sent
    /// meanwhile: the PC's sound stopped for 1 to 3 s (#1803).
    #[test]
    fn a_slow_read_of_the_networks_holds_no_heartbeat_up() {
        fn slow() -> Reading {
            std::thread::sleep(Duration::from_secs(2));
            Reading { nets: vec![net("192.168.42.17/24", 9, true)], ips: Arc::new([]), gateways: Vec::new() }
        }
        let old = Reading { nets: Vec::new(), ips: Arc::new([]), gateways: Vec::new() };
        let state = State { cached: Some((Instant::now() - NETS_FRESH, Arc::new(old))), ..State::default() };
        let networks = Arc::new(LocalNetworks { state: Mutex::new(state), source: slow });
        let phone = addr("192.168.42.129:41641");

        let asked = Instant::now();
        assert!(!networks.on_usb_network(phone), "the last reading, meanwhile");
        assert!(!networks.on_usb_network(phone), "also while it's being read");
        assert!(asked.elapsed() < Duration::from_secs(1), "waited {:?}", asked.elapsed());

        while !networks.on_usb_network(phone) {
            assert!(asked.elapsed() < Duration::from_secs(20), "the new reading never came");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_phone_on_the_tethering_subnet_is_on_a_usb_network() {
        assert!(on_usb_network(addr("192.168.42.129:41641"), &pc()));
        assert!(!on_usb_network(addr("192.168.1.31:41641"), &pc()), "the phone on the same Wi-Fi");
        assert!(!on_usb_network(addr("[2001:db8:1::31]:41641"), &pc()));
        assert!(!on_usb_network(addr("203.0.113.5:41641"), &pc()), "an address on no network of ours");
    }

    #[test]
    fn the_most_specific_subnet_decides() {
        // A VPN's wide route over the same range doesn't hide the tethering's /24, and
        // a narrower Wi-Fi subnet inside a USB one wins over it.
        let nets = vec![net("10.0.0.2/8", 4, false), net("10.42.0.5/24", 9, true)];
        assert!(on_usb_network(addr("10.42.0.1:1"), &nets));
        assert!(!on_usb_network(addr("10.7.0.1:1"), &nets));
        let nets = vec![net("172.16.0.2/16", 9, true), net("172.16.5.2/24", 3, false)];
        assert!(!on_usb_network(addr("172.16.5.9:1"), &nets));
        assert!(on_usb_network(addr("172.16.9.9:1"), &nets));
    }

    #[test]
    fn a_private_address_behind_a_vpn_is_not_on_this_network() {
        let vpn = |cidr: &str| LocalNet { tunnel: true, ..net(cidr, 12, false) };
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let mut nets = pc();
        nets.push(vpn("10.8.0.2/24"));
        assert!(on_own_network(ip("192.168.1.31"), &nets));
        assert!(on_own_network(ip("::ffff:192.168.42.129"), &nets), "USB tethering");
        assert!(!on_own_network(ip("10.8.0.1"), &nets), "the other end of the VPN");
        assert!(!on_own_network(ip("192.168.7.4"), &nets), "a network behind it");
        // A VPN that takes everything private doesn't hide the Wi-Fi's own subnet, and
        // one with the very same subnet leaves it open which of them it is.
        nets.push(vpn("192.168.0.2/16"));
        assert!(on_own_network(ip("192.168.1.31"), &nets));
        nets.push(vpn("192.168.1.9/24"));
        assert!(!on_own_network(ip("192.168.1.31"), &nets));
        for local in ["127.0.0.1", "::1", "fe80::7", "169.254.3.4"] {
            assert!(on_own_network(ip(local), &nets), "{local}");
        }
        assert!(on_own_network(ip("192.168.1.31"), &[]), "the OS says nothing");
    }

    #[test]
    fn vpn_adapters_by_name() {
        for name in ["tun0", "wg0", "wg-home", "ppp0", "tap0", "rmnet_data1"] {
            assert!(named_as_tunnel(name, ""), "{name}");
        }
        for name in ["wlan0", "eth0", "enp3s0", "swlan0", "ap0", "rndis0", "bridge100", "tunnelbear"] {
            assert!(!named_as_tunnel(name, ""), "{name}");
        }
        assert!(named_as_tunnel("{1B2}", "TAP-Windows Adapter V9"));
        assert!(named_as_tunnel("{1B2}", "WireGuard Tunnel"));
        assert!(!named_as_tunnel("{1B2}", "Intel(R) Wi-Fi 6E AX211 160MHz"));
    }

    /// A quiet session asks every few seconds; the OS isn't read for that, and an old
    /// reading is given while a new one is on its way.
    #[test]
    fn asking_often_reads_the_os_seldom() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static READS: AtomicU32 = AtomicU32::new(0);
        fn source() -> Reading {
            let index = READS.fetch_add(1, Ordering::SeqCst) + 1;
            Reading { nets: vec![net("10.0.0.2/24", index, false)], ips: Arc::new([]), gateways: Vec::new() }
        }
        let networks = Arc::new(LocalNetworks { state: Mutex::default(), source });
        for _ in 0..20 {
            assert_eq!(networks.recent().nets[0].index, 1);
        }
        let long_ago = Instant::now().checked_sub(NETS_FRESH + LIVE_FRESH);
        let Some(long_ago) = long_ago else { return };
        networks.state().cached.as_mut().unwrap().0 = long_ago;
        assert_eq!(networks.recent().nets[0].index, 1, "the old one meanwhile");
        let deadline = Instant::now() + Duration::from_secs(10);
        while networks.recent().nets[0].index != 2 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        networks.forget();
        assert_eq!(networks.recent().nets[0].index, 3, "the network changed");
    }

    #[test]
    fn link_local_goes_by_scope() {
        let phone =
            |scope| SocketAddr::V6(std::net::SocketAddrV6::new("fe80::2".parse().unwrap(), 41641, 0, scope));
        assert!(on_usb_network(phone(9), &pc()));
        assert!(!on_usb_network(phone(3), &pc()));
        assert!(!on_usb_network(phone(0), &pc()), "no scope, no telling");
    }

    #[test]
    fn mapped_loopback_and_unspecified_addresses() {
        assert!(on_usb_network(addr("[::ffff:192.168.42.129]:41641"), &pc()));
        let mut nets = pc();
        nets.push(net("127.0.0.1/8", 1, true));
        assert!(!on_usb_network(addr("127.0.0.1:53319"), &nets), "the adb tunnel is loopback");
        assert!(!on_usb_network(addr("0.0.0.0:1"), &nets));
        assert!(!on_usb_network(addr("192.168.42.129:1"), &[]));
    }

    #[test]
    fn windows_adapters() {
        assert!(windows_description_is_usb_network("Remote NDIS based Internet Sharing Device"));
        assert!(windows_description_is_usb_network("Remote NDIS Compatible Device #2"));
        assert!(windows_description_is_usb_network("SAMSUNG Mobile USB Remote NDIS Network Device"));
        assert!(windows_description_is_usb_network("UsbNcm Host Device"));
        assert!(windows_description_is_usb_network("USB NCM Host Device"));
        assert!(!windows_description_is_usb_network("Intel(R) Wi-Fi 6E AX211 160MHz"));
        assert!(!windows_description_is_usb_network("Realtek USB GbE Family Controller"));
        assert!(!windows_description_is_usb_network("Hyper-V Virtual Ethernet Adapter"));
    }

    #[test]
    fn linux_drivers() {
        assert!(linux_driver_is_usb_network("rndis_host"));
        assert!(linux_driver_is_usb_network("cdc_ncm"));
        assert!(!linux_driver_is_usb_network("cdc_ether"));
        assert!(!linux_driver_is_usb_network("r8152"));
        assert!(!linux_driver_is_usb_network("iwlwifi"));
    }

    #[test]
    fn android_tethering_names() {
        for name in ["rndis0", "ncm0", "usb0", "rndis12"] {
            assert!(android_name_is_usb_network(name), "{name}");
        }
        for name in ["wlan0", "rmnet_data0", "ncm", "usb", "usbx0", "swlan0", "ap0", "eth0"] {
            assert!(!android_name_is_usb_network(name), "{name}");
        }
    }
}
