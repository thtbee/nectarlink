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
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

use netdev::ipnet::IpNet;

/// How old a reading may be for the plain list of networks, which sessions
/// ask for on every heartbeat ([`Reading::ips`]): longer than the 7 s a
/// heartbeat's evidence covers, and dropped anyway on a network change
/// ([`LocalNetworks::forget`]).
pub(crate) const NETS_FRESH: Duration = Duration::from_secs(30);
/// How old a reading may be for what has to follow the network closely: the
/// default gateways (the hotspot check admits a peer at this router, and on a
/// Mac nothing reports joining a new network) and which path is a USB network.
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
    /// The interface leads beyond this device: the default route goes out on
    /// it, or it has a gateway. One that doesn't is a network this device
    /// serves, such as its own hotspot or a virtual machine network.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub upstream: bool,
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

/// This device's interfaces, one cache for every caller: each says how old a
/// reading it can use ([`NETS_FRESH`], [`LIVE_FRESH`]), and one read of the OS
/// refreshes everything. Sessions ask on every heartbeat and every time they
/// say how they're connected, so most calls cost a lock and an `Arc` clone.
#[derive(Debug, Default)]
pub(crate) struct LocalNetworks {
    cached: Mutex<Option<Cached>>,
    /// A reading is being taken on a thread of its own ([`cached_reading`]).
    #[cfg_attr(target_os = "android", allow(dead_code))]
    refreshing: AtomicBool,
}

#[derive(Debug)]
struct Cached {
    at: Instant,
    reading: Arc<Reading>,
    /// The platform said the network changed since: read the OS again.
    forgotten: bool,
}

impl Cached {
    fn usable(&self, fresh: Duration) -> bool {
        !self.forgotten && self.at.elapsed() < fresh
    }
}

impl LocalNetworks {
    /// The interfaces as last read, read again from the OS once older than
    /// `fresh`.
    pub(crate) fn get(&self, fresh: Duration) -> Arc<Reading> {
        let mut cached = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cached.as_ref()
            && c.usable(fresh)
        {
            return c.reading.clone();
        }
        let reading = Arc::new(read());
        *cached = Some(Cached { at: Instant::now(), reading: reading.clone(), forgotten: false });
        reading
    }

    /// Marks the reading as out of date, so the next caller reads the OS: the
    /// platform said the network changed (`Node::network_changed`).
    pub(crate) fn forget(&self) {
        if let Some(c) = self.cached.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            c.forgotten = true;
        }
    }

    #[cfg_attr(target_os = "android", allow(dead_code))]
    fn store(&self, reading: Arc<Reading>) {
        *self.cached.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Cached { at: Instant::now(), reading, forgotten: false });
    }

    /// Whether `addr`, a direct path's remote address, is reached through
    /// one of this device's USB network adapters.
    pub(crate) fn on_usb_network(&self, addr: SocketAddr) -> bool {
        on_usb_network(addr, &self.get(LIVE_FRESH).nets)
    }
}

/// The last reading, without waiting on the OS: reading the interfaces can take
/// seconds on Windows, too long for mDNS's sender (#1418). One older than
/// `fresh`, or from before a network change, is still returned, and a new one
/// is taken on a thread of its own for the next caller. `None` before the
/// first reading.
#[cfg(not(target_os = "android"))]
pub(crate) fn cached_reading(nets: &Arc<LocalNetworks>, fresh: Duration) -> Option<Arc<Reading>> {
    let (reading, usable) = match nets.cached.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(c) => (Some(c.reading.clone()), c.usable(fresh)),
        None => (None, false),
    };
    if !usable && !nets.refreshing.swap(true, std::sync::atomic::Ordering::AcqRel) {
        let spawned = std::thread::Builder::new().name("local networks".into()).spawn({
            let nets = Arc::clone(nets);
            move || {
                nets.store(Arc::new(read()));
                nets.refreshing.store(false, std::sync::atomic::Ordering::Release);
            }
        });
        if let Err(e) = spawned {
            tracing::debug!(error = %e, "can't read the interfaces in the background");
            nets.refreshing.store(false, std::sync::atomic::Ordering::Release);
        }
    }
    reading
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
        let (index, upstream) = (nic.index, nic.default || nic.gateway.is_some());
        let v4 = nic.ipv4.into_iter().map(IpNet::V4);
        let v6 = nic.ipv6.into_iter().map(IpNet::V6);
        nets.extend(v4.chain(v6).map(|net| LocalNet { net, index, usb, upstream }));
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

/// Whether mDNS names this device's address `addr` on the interface at `on`,
/// or with `None` on the sockets the OS picks the interface for (IPv6) (#1418).
///
/// A network this device serves (an interface with no gateway that isn't on
/// the default route: its own hotspot, the side Windows shares its connection
/// to, 192.168.137.1 or whatever that adapter has) hears only the addresses
/// in its own subnet, and its address is left out everywhere else. So a phone
/// on the PC's Wi-Fi isn't told the PC's hotspot address, nor a phone on the
/// hotspot the Wi-Fi one: with connection sharing on, Windows forwards and
/// translates between the two, and a path to the other side's address goes
/// the wrong way. Every other interface, and IPv6, names the same addresses,
/// so a phone that hears both announcements sees one set. Whatever the
/// interfaces can't place is still named, as before: IPv6, tailnet and
/// link-local addresses, an address or interface the reading doesn't have,
/// and everything when no interface leads beyond this device.
///
/// The reading can trail the interfaces by up to [`LIVE_FRESH`] (more while a
/// new one is taken in the background): for about 5 s after a hotspot comes
/// up, its adapter isn't in it, so its address counts as on no interface and
/// is named everywhere, as before this check, until the next reading has it.
#[cfg(not(target_os = "android"))]
pub(crate) fn announced_on(nets: &[LocalNet], on: Option<std::net::Ipv4Addr>, addr: IpAddr) -> bool {
    let IpAddr::V4(v4) = addr.to_canonical() else { return true };
    if v4.is_link_local() || crate::session::is_tailnet_ip(IpAddr::V4(v4)) {
        return true;
    }
    let ours = || {
        nets.iter().filter_map(|n| match n.net {
            IpNet::V4(net) => Some((net, n.upstream)),
            IpNet::V6(_) => None,
        })
    };
    if !ours().any(|(_, upstream)| upstream) || !ours().any(|(net, _)| net.addr() == v4) {
        return true;
    }
    match on.map(|on| ours().find(|(net, _)| net.addr() == on)) {
        Some(None) => true,
        Some(Some((link, false))) => link.contains(&v4),
        None | Some(Some((_, true))) => ours().any(|(net, upstream)| upstream && net.contains(&v4)),
    }
}

/// What mDNS's next response announces where, from one reading of the
/// interfaces (#1418): [`announced_on`] for each address, and IPv6 sent out
/// [`ipv6_announce_interface`]. Without a reading, everything everywhere, as
/// before.
#[cfg(not(target_os = "android"))]
pub(crate) fn announcement(reading: Option<Arc<Reading>>) -> iroh_mdns_address_lookup::Announcement {
    let ipv6_interface = reading.as_deref().and_then(|r| ipv6_announce_interface(&r.nets));
    iroh_mdns_address_lookup::Announcement {
        keep: Box::new(move |on, addr| reading.as_deref().is_none_or(|r| announced_on(&r.nets, on, addr))),
        ipv6_interface,
    }
}

/// The interface the IPv6 announcement goes out on while this device serves a
/// network: one that leads beyond it, preferably one with IPv6, so the OS
/// doesn't send it out the hotspot, which on Windows often ranks first, and
/// tell the phones there the upstream addresses. `None` (the OS picks, as
/// before) when it serves none, or nothing leads beyond it.
#[cfg(not(target_os = "android"))]
pub(crate) fn ipv6_announce_interface(nets: &[LocalNet]) -> Option<u32> {
    let v4 = |upstream: bool| nets.iter().filter(move |n| n.net.addr().is_ipv4() && n.upstream == upstream);
    v4(false).next()?;
    let has_v6 = |index: u32| nets.iter().any(|n| n.index == index && n.net.addr().is_ipv6());
    v4(true).find(|n| has_v6(n.index)).or_else(|| v4(true).next()).map(|n| n.index)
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
        LocalNet { net: cidr.parse().unwrap(), index, usb, upstream: false }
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

    /// An interface with a gateway.
    #[cfg(not(target_os = "android"))]
    fn upstream(cidr: &str, index: u32) -> LocalNet {
        LocalNet { upstream: true, ..net(cidr, index, false) }
    }

    #[cfg(not(target_os = "android"))]
    fn v4(s: &str) -> std::net::Ipv4Addr {
        s.parse().unwrap()
    }

    #[cfg(not(target_os = "android"))]
    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// #1418: a laptop on a phone's hotspot over Wi-Fi, sharing it to a second
    /// phone through its own Windows Mobile Hotspot over Bluetooth.
    #[cfg(not(target_os = "android"))]
    fn laptop_sharing_a_hotspot() -> Vec<LocalNet> {
        vec![
            upstream("10.111.193.110/24", 21),
            upstream("2409:4060:2e8a:51c4::5/64", 21),
            net("192.168.138.1/24", 10, false),
        ]
    }

    /// The addresses among `addrs` mDNS names on `on`.
    #[cfg(not(target_os = "android"))]
    fn named<'a>(nets: &[LocalNet], on: Option<&str>, addrs: &[&'a str]) -> Vec<&'a str> {
        addrs.iter().copied().filter(|a| announced_on(nets, on.map(v4), ip(a))).collect()
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn each_side_of_a_shared_hotspot_hears_only_its_own_address() {
        let nets = laptop_sharing_a_hotspot();
        let addrs = ["10.111.193.110", "192.168.138.1", "2409:4060:2e8a:51c4::5"];
        assert_eq!(
            named(&nets, Some("10.111.193.110"), &addrs),
            ["10.111.193.110", "2409:4060:2e8a:51c4::5"]
        );
        assert_eq!(named(&nets, Some("192.168.138.1"), &addrs), ["192.168.138.1", "2409:4060:2e8a:51c4::5"]);
        assert_eq!(named(&nets, None, &addrs), ["10.111.193.110", "2409:4060:2e8a:51c4::5"]);
        assert!(!announced_on(&nets, Some(v4("10.111.193.110")), ip("::ffff:192.168.138.1")));
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn the_hotspot_address_stays_off_the_other_networks() {
        // Windows' own default (192.168.137.1 on the Wi-Fi Direct adapter) and a
        // changed sharing range alike: it's the adapter that counts, not the number.
        for hotspot in ["192.168.137.1/24", "172.20.10.1/28"] {
            let host = hotspot.split('/').next().unwrap();
            let nets = vec![upstream("192.168.1.20/24", 4), net(hotspot, 17, false)];
            let addrs = ["192.168.1.20", host];
            assert_eq!(named(&nets, Some("192.168.1.20"), &addrs), ["192.168.1.20"], "{hotspot}");
            assert_eq!(named(&nets, None, &addrs), ["192.168.1.20"], "{hotspot}");
            assert_eq!(named(&nets, Some(host), &addrs), [host], "{hotspot}");
        }
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn without_a_served_network_everything_is_named_as_before() {
        let one = vec![upstream("192.168.1.20/24", 3), upstream("2001:db8:1::20/64", 3)];
        let addrs = ["192.168.1.20", "2001:db8:1::20"];
        for on in [Some("192.168.1.20"), None] {
            assert_eq!(named(&one, on, &addrs), addrs, "{on:?}");
        }
        // Ethernet and Wi-Fi on two networks, a full-tunnel VPN on the default
        // route, and Ethernet and Wi-Fi on one LAN where only one shows a gateway.
        let setups = [
            vec![upstream("192.168.1.20/24", 3), upstream("10.0.0.5/24", 7)],
            vec![upstream("192.168.1.20/24", 3), upstream("10.8.0.2/24", 40)],
            vec![upstream("192.168.1.20/24", 3), net("192.168.1.21/24", 7, false)],
        ];
        for nets in &setups {
            let addrs: Vec<String> = nets.iter().map(|n| n.net.addr().to_string()).collect();
            let addrs: Vec<&str> = addrs.iter().map(String::as_str).collect();
            for on in addrs.iter().copied().map(Some).chain([None]) {
                assert_eq!(named(nets, on, &addrs), addrs, "{on:?} in {nets:?}");
            }
        }
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn every_network_but_a_served_one_names_the_same_addresses_as_ipv6() {
        // A phone on the Wi-Fi may hear both the IPv4 and the IPv6 announcement;
        // they agree, so its record of the PC doesn't flip between them.
        let mut nets = laptop_sharing_a_hotspot();
        nets.push(upstream("192.168.1.20/24", 3));
        nets.push(net("172.28.80.1/20", 50, false));
        let addrs =
            ["10.111.193.110", "192.168.138.1", "192.168.1.20", "172.28.80.1", "2409:4060:2e8a:51c4::5"];
        let ipv6 = named(&nets, None, &addrs);
        assert_eq!(ipv6, ["10.111.193.110", "192.168.1.20", "2409:4060:2e8a:51c4::5"]);
        for on in ["10.111.193.110", "192.168.1.20"] {
            assert_eq!(named(&nets, Some(on), &addrs), ipv6, "{on}");
        }
        assert_eq!(named(&nets, Some("172.28.80.1"), &addrs), ["172.28.80.1", "2409:4060:2e8a:51c4::5"]);
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn what_the_interfaces_cant_place_is_still_named() {
        let mut nets = laptop_sharing_a_hotspot();
        nets.push(net("100.101.102.103/32", 30, false));
        nets.push(net("169.254.7.9/16", 31, false));
        let hotspot = Some(v4("192.168.138.1"));
        assert!(announced_on(&nets, hotspot, ip("100.101.102.103")), "a tailnet reaches across networks");
        assert!(announced_on(&nets, hotspot, ip("169.254.7.9")), "link-local, as before");
        assert!(announced_on(&nets, hotspot, ip("203.0.113.5")), "on no interface of ours");
        // An interface the last reading doesn't have yet (it just came up).
        assert!(announced_on(&nets, Some(v4("192.168.50.1")), ip("192.168.138.1")));
        assert!(announced_on(&[], hotspot, ip("10.111.193.110")));
        // No interface with a gateway: nothing to tell apart, so all of it, as before.
        let nets = vec![net("192.168.1.20/24", 3, false), net("172.28.80.1/20", 50, false)];
        for on in [Some(v4("192.168.1.20")), Some(v4("172.28.80.1")), None] {
            assert!(announced_on(&nets, on, ip("192.168.1.20")), "{on:?}");
            assert!(announced_on(&nets, on, ip("172.28.80.1")), "{on:?}");
        }
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn ipv6_goes_out_an_upstream_interface_while_a_hotspot_is_served() {
        let mut nets = laptop_sharing_a_hotspot();
        assert_eq!(ipv6_announce_interface(&nets), Some(21));
        // An upstream interface with IPv6 before one without.
        nets.insert(0, upstream("192.168.1.20/24", 3));
        assert_eq!(ipv6_announce_interface(&nets), Some(21));
        nets.retain(|n| n.index != 21);
        assert_eq!(ipv6_announce_interface(&nets), Some(3));
        // Serving nothing, or with nothing upstream, the OS picks, as before.
        let one = vec![upstream("192.168.1.20/24", 3), upstream("2001:db8:1::20/64", 3)];
        assert_eq!(ipv6_announce_interface(&one), None);
        assert_eq!(ipv6_announce_interface(&[net("192.168.138.1/24", 10, false)]), None);
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn without_a_reading_everything_is_announced_and_ipv6_is_left_to_the_os() {
        let plan = announcement(None);
        assert_eq!(plan.ipv6_interface, None);
        assert!((plan.keep)(Some(v4("192.168.1.20")), ip("192.168.138.1")));
        let reading =
            Arc::new(Reading { nets: laptop_sharing_a_hotspot(), ips: Arc::new([]), gateways: Vec::new() });
        let plan = announcement(Some(reading));
        assert_eq!(plan.ipv6_interface, Some(21));
        assert!(!(plan.keep)(Some(v4("10.111.193.110")), ip("192.168.138.1")));
        assert!(!(plan.keep)(None, ip("192.168.138.1")));
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn the_cached_reading_never_waits_and_survives_a_network_change() {
        let nets = Arc::new(LocalNetworks::default());
        // Nothing read yet: none now, and one taken in the background.
        assert!(cached_reading(&nets, LIVE_FRESH).is_none());
        let deadline = Instant::now() + Duration::from_secs(30);
        let first = loop {
            if let Some(reading) = cached_reading(&nets, LIVE_FRESH) {
                break reading;
            }
            assert!(Instant::now() < deadline, "no reading in the background");
            std::thread::sleep(Duration::from_millis(20));
        };
        // A network change keeps the old one for mDNS while `get` reads again.
        nets.forget();
        let kept = cached_reading(&nets, LIVE_FRESH).expect("the old reading");
        assert!(Arc::ptr_eq(&kept, &first));
        let fresh = nets.get(LIVE_FRESH);
        assert!(!Arc::ptr_eq(&fresh, &first), "forget makes the next get read the OS");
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
