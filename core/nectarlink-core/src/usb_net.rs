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
/// everything. A read can take seconds on Windows, which asks a router that doesn't answer
/// (a VPN's or proxy's) for its hardware address, so none may run on a thread of the
/// runtime: what carries a connection stood still meanwhile (#1803). There, [`Self::recent`]
/// never waits, and [`Self::settled`] and [`Self::within`] wait without holding a thread.
#[derive(Debug)]
pub(crate) struct LocalNetworks {
    state: Mutex<State>,
    source: fn() -> Reading,
    /// Ports of this computer that stand for a peer on a USB network in tests.
    #[cfg(feature = "test-support")]
    pub(crate) usb_ports: Mutex<std::collections::HashSet<u16>>,
}

#[derive(Debug, Default)]
struct State {
    cached: Option<Cached>,
    /// Counts the network changes.
    changes: u64,
    /// A read for [`LocalNetworks::recent`] is under way.
    refreshing: bool,
}

#[derive(Debug)]
struct Cached {
    at: Instant,
    /// [`State::changes`] as the read began: the network changed since if it's behind.
    changes: u64,
    reading: Arc<Reading>,
}

impl State {
    /// The last reading, unless the network changed since or it's `fresh` old.
    fn known(&self, fresh: Duration) -> Option<Arc<Reading>> {
        let cached = self.cached.as_ref()?;
        (cached.changes == self.changes && cached.at.elapsed() < fresh).then(|| cached.reading.clone())
    }
}

impl Default for LocalNetworks {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            source: read,
            #[cfg(feature = "test-support")]
            usb_ports: Mutex::default(),
        }
    }
}

impl LocalNetworks {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The interfaces as last read, read again from the OS once older than `fresh` or
    /// from before a network change. Can take seconds: never on a thread of the runtime.
    pub(crate) fn get(&self, fresh: Duration) -> Arc<Reading> {
        let changes = {
            let state = self.state();
            if let Some(reading) = state.known(fresh) {
                return reading;
            }
            state.changes
        };
        self.read_now(changes)
    }

    /// [`Self::get`] for async code: the read runs on a thread for that.
    pub(crate) async fn within(self: &Arc<Self>, fresh: Duration) -> Arc<Reading> {
        if let Some(reading) = self.state().known(fresh) {
            return reading;
        }
        let networks = self.clone();
        // Fails only as the runtime shuts down.
        tokio::task::spawn_blocking(move || networks.get(fresh)).await.unwrap_or_else(|_| {
            Arc::new(Reading { nets: Vec::new(), ips: Arc::new([]), gateways: Vec::new() })
        })
    }

    /// Waits for a reading from after the last network change. Before anything that
    /// decides who may connect or unlock, which then goes by [`Self::recent`] or
    /// [`Self::unchanged`].
    pub(crate) async fn settled(self: &Arc<Self>) -> Arc<Reading> {
        self.within(Duration::MAX).await
    }

    /// [`Self::settled`] before anything that goes by [`Self::unchanged`], as unlocking does:
    /// waits again when the network changed during the read, which would refuse someone at
    /// home. Not for ever: with a network that never rests it's refused.
    pub(crate) async fn settled_for_unlock(self: &Arc<Self>) {
        for _ in 0..3 {
            self.settled().await;
            if self.unchanged().is_some() {
                return;
            }
        }
    }

    /// The last reading, if the network didn't change since.
    pub(crate) fn unchanged(&self) -> Option<Arc<Reading>> {
        self.state().known(Duration::MAX)
    }

    /// The interfaces as last read. Once that's half a minute ago, or the network changed,
    /// the OS is read again in the background, and this one is still given meanwhile. Only
    /// the very first read is waited for, which [`crate::Node`] does as it starts.
    pub(crate) fn recent(self: &Arc<Self>) -> Arc<Reading> {
        let mut state = self.state();
        let changes = state.changes;
        let Some(last) = state.cached.as_ref().map(|c| c.reading.clone()) else {
            drop(state);
            return self.read_now(changes);
        };
        if state.known(NETS_FRESH).is_none() && !state.refreshing {
            let networks = self.clone();
            // A thread of its own: callers aren't always on the runtime.
            let started = std::thread::Builder::new().name("networks".into()).spawn(move || {
                let mut reading = changes;
                loop {
                    networks.read_now(reading);
                    let mut state = networks.state();
                    if state.changes == reading {
                        state.refreshing = false;
                        return;
                    }
                    // It changed again meanwhile.
                    reading = state.changes;
                }
            });
            state.refreshing = started.is_ok();
        }
        last
    }

    /// Reads the OS, without holding anyone else up, and keeps the result unless one from
    /// after a later change is there already.
    fn read_now(&self, changes: u64) -> Arc<Reading> {
        let reading = Arc::new((self.source)());
        let mut state = self.state();
        if state.cached.as_ref().is_none_or(|c| c.changes <= changes) {
            state.cached = Some(Cached { at: Instant::now(), changes, reading: reading.clone() });
        }
        reading
    }

    /// The platform said the network changed (`Node::network_changed`): the reading is
    /// out of date, and only [`Self::recent`] still gives it, until the next is there.
    pub(crate) fn forget(&self) {
        self.state().changes += 1;
    }

    /// One that reads from `source`, having read `last` before.
    #[cfg(test)]
    pub(crate) fn reading_from(source: fn() -> Reading, last: Reading) -> Arc<Self> {
        let cached = Some(Cached { at: Instant::now(), changes: 0, reading: Arc::new(last) });
        Arc::new(Self { state: Mutex::new(State { cached, ..State::default() }), source, ..Self::default() })
    }

    /// Whether `addr`, a direct path's remote address, is reached through
    /// one of this device's USB network adapters.
    pub(crate) fn on_usb_network(self: &Arc<Self>, addr: SocketAddr) -> bool {
        #[cfg(feature = "test-support")]
        if self.usb_ports.lock().unwrap_or_else(|e| e.into_inner()).contains(&addr.port()) {
            return true;
        }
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

    fn reading(nets: Vec<LocalNet>) -> Reading {
        Reading { nets, ips: Arc::new([]), gateways: Vec::new() }
    }

    /// Windows waits whole seconds for the hardware address of a router that doesn't answer.
    fn slow() -> Reading {
        std::thread::sleep(Duration::from_secs(2));
        reading(vec![net("192.168.42.17/24", 9, true)])
    }

    /// The heartbeat, and after a network change every caller, read the networks on the
    /// connection's thread, and nothing was sent meanwhile: the PC's sound stopped for 1 to
    /// 3 s (#1803).
    #[tokio::test]
    async fn a_slow_read_of_the_networks_holds_nothing_up() {
        let networks = LocalNetworks::reading_from(slow, reading(Vec::new()));
        let phone = addr("192.168.42.129:41641");
        // Stands for the connection, on the runtime's only thread.
        let longest = Arc::new(Mutex::new(Duration::ZERO));
        let ticks = longest.clone();
        let connection = tokio::spawn(async move {
            loop {
                let slept = Instant::now();
                tokio::time::sleep(Duration::from_millis(10)).await;
                let mut longest = ticks.lock().unwrap();
                *longest = longest.max(slept.elapsed());
            }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;

        networks.forget();
        assert!(!networks.on_usb_network(phone), "the last reading, meanwhile");
        assert!(networks.unchanged().is_none(), "but not for what decides");
        let (settled, live) = tokio::join!(networks.settled(), networks.within(LIVE_FRESH));
        assert_eq!((settled.nets.len(), live.nets.len()), (1, 1), "waited for the new one");
        assert!(networks.on_usb_network(phone));
        assert!(networks.unchanged().is_some());

        tokio::time::sleep(Duration::from_millis(50)).await;
        connection.abort();
        let longest = *longest.lock().unwrap();
        assert!(longest < Duration::from_secs(1), "the connection stood still for {longest:?}");
    }

    #[tokio::test]
    async fn unlocking_waits_again_when_the_network_changes_meanwhile() {
        use std::sync::{
            OnceLock,
            atomic::{AtomicU32, Ordering},
        };
        static NETWORKS: OnceLock<Arc<LocalNetworks>> = OnceLock::new();
        static READS: AtomicU32 = AtomicU32::new(0);
        /// The network changes during the first read.
        fn changing() -> Reading {
            if READS.fetch_add(1, Ordering::SeqCst) == 0 {
                NETWORKS.get().unwrap().forget();
            }
            reading(pc())
        }
        let networks = NETWORKS.get_or_init(|| LocalNetworks::reading_from(changing, reading(Vec::new())));
        networks.forget();
        networks.settled().await;
        assert!(networks.unchanged().is_none(), "overtaken: unlocking would be refused");

        READS.store(0, Ordering::SeqCst);
        networks.settled_for_unlock().await;
        assert!(networks.unchanged().is_some());
        assert_eq!(READS.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_read_from_before_a_change_never_replaces_a_later_one() {
        let networks = LocalNetworks::reading_from(|| reading(pc()), reading(Vec::new()));
        networks.forget();
        networks.read_now(0);
        assert!(networks.unchanged().is_none(), "it began before the change");
        networks.read_now(1);
        let kept = networks.unchanged().expect("from after the change");
        networks.read_now(0);
        assert!(Arc::ptr_eq(&kept, &networks.unchanged().unwrap()), "one that took longer");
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
        let networks = Arc::new(LocalNetworks { source, ..LocalNetworks::default() });
        for _ in 0..20 {
            assert_eq!(networks.recent().nets[0].index, 1);
        }
        let long_ago = Instant::now().checked_sub(NETS_FRESH + LIVE_FRESH);
        let Some(long_ago) = long_ago else { return };
        networks.state().cached.as_mut().unwrap().at = long_ago;
        assert_eq!(networks.recent().nets[0].index, 1, "the old one meanwhile");
        let deadline = Instant::now() + Duration::from_secs(10);
        while networks.recent().nets[0].index != 2 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        networks.forget();
        assert_eq!(networks.recent().nets[0].index, 2, "the network changed: the old one meanwhile");
        assert!(networks.get(Duration::MAX).nets[0].index >= 3, "what waits gets the new one");
        assert!(networks.recent().nets[0].index >= 3, "and then everyone");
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
