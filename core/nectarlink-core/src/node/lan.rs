// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Stops mDNS, leaving only the lookups that need no network. Nearby devices
/// are forgotten: nothing keeps them fresh any more.
pub(super) fn stop_lan_discovery(shared: &Arc<Shared>) {
    let _switch = lock(&shared.mdns_switch);
    let Some((cancel, _)) = lock(&shared.lan_discovery).take() else { return };
    cancel.cancel();
    let gone: Vec<DeviceId> = lock(&shared.discovered).drain().map(|(id, _)| id).collect();
    for id in gone {
        shared.emit(NodeEvent::DiscoveryExpired(id));
    }
    shared.endpoint.set_user_data_for_address_lookup(None);
}

/// mDNS, telling the LAN check what it finds while a device is being looked
/// up. The library tells its subscribers only about devices nobody was
/// looking up, so a paired device found while it was being dialed (right
/// after a restart) never counted as on this network, and a home network
/// numbered outside the private ranges refused it (#131).
///
/// An announcement can also name a relay, and iroh connects to one it's told
/// of whether or not it's in the relay map. Anything on the network can
/// announce any device's ID, so while relays are off the relay is left out,
/// and only the addresses count.
pub(super) struct SeenOnLan<T> {
    pub(super) inner: T,
    pub(super) seen: Arc<dyn Fn(&iroh::address_lookup::EndpointInfo) + Send + Sync>,
    /// Whether relays may be used now ([`Shared::internet_on`]).
    pub(super) relays: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl<T> SeenOnLan<T> {
    /// `inner` as `shared` uses it.
    pub(super) fn new(shared: &Arc<Shared>, inner: T) -> Self {
        let (recorder, switch) = (Arc::downgrade(shared), Arc::downgrade(shared));
        Self {
            inner,
            seen: Arc::new(move |info| {
                if let Some(shared) = recorder.upgrade() {
                    record_mdns_sighting(&shared, info);
                }
            }),
            relays: Arc::new(move || switch.upgrade().is_some_and(|shared| shared.internet_on())),
        }
    }
}

/// `item` without the relays it names.
fn without_relays(item: iroh::address_lookup::Item) -> iroh::address_lookup::Item {
    if item.endpoint_info().relay_urls().next().is_none() {
        return item;
    }
    let mut info = item.endpoint_info().clone();
    info.data.clear_relay_urls();
    iroh::address_lookup::Item::new(info, item.provenance(), item.last_updated())
}

impl<T: std::fmt::Debug> std::fmt::Debug for SeenOnLan<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SeenOnLan").field(&self.inner).finish()
    }
}

impl<T: iroh::address_lookup::AddressLookup> iroh::address_lookup::AddressLookup for SeenOnLan<T> {
    fn publish(&self, data: &iroh::address_lookup::EndpointData) {
        self.inner.publish(data);
    }

    fn resolve(
        &self,
        endpoint_id: iroh::EndpointId,
    ) -> Option<
        n0_future::boxed::BoxStream<
            std::result::Result<iroh::address_lookup::Item, iroh::address_lookup::Error>,
        >,
    > {
        use n0_future::StreamExt;
        let (seen, relays) = (Arc::clone(&self.seen), Arc::clone(&self.relays));
        let found = self.inner.resolve(endpoint_id)?;
        Some(Box::pin(found.map(move |item| {
            let item = item?;
            seen(item.endpoint_info());
            Ok(if relays() { item } else { without_relays(item) })
        })))
    }
}

/// `inner`, which isn't asked about a device that's only reached over Bluetooth.
#[derive(Debug)]
pub(super) struct ForNetworks<T> {
    inner: T,
    bluetooth_only: Arc<crate::path_choice::OverBluetooth>,
}

impl<T: iroh::address_lookup::AddressLookup> iroh::address_lookup::AddressLookup for ForNetworks<T> {
    fn publish(&self, data: &iroh::address_lookup::EndpointData) {
        self.inner.publish(data);
    }

    fn resolve(
        &self,
        endpoint_id: iroh::EndpointId,
    ) -> Option<
        n0_future::boxed::BoxStream<
            std::result::Result<iroh::address_lookup::Item, iroh::address_lookup::Error>,
        >,
    > {
        if !self.bluetooth_only.allows_network(&crate::device_id(&endpoint_id)) {
            return None;
        }
        self.inner.resolve(endpoint_id)
    }
}

/// Notes that `info` was seen over mDNS here, so its addresses count as this network's.
fn record_mdns_sighting(shared: &Shared, info: &iroh::address_lookup::EndpointInfo) -> DeviceId {
    let id = crate::device_id(&info.endpoint_id);
    let addrs: Vec<SocketAddr> = info.ip_addrs().copied().collect();
    remember_sighting(&mut lock(&shared.lan_seen), id, (std::time::Instant::now(), addrs), |(at, _)| *at);
    id
}

/// Most devices whose LAN sightings are kept. Anything on the network can
/// announce itself under a new ID; the paired ones announce again and again,
/// so the one heard from longest ago goes first.
pub(super) const MAX_LAN_SIGHTINGS: usize = 256;

/// Keeps `value` as `id`'s latest sighting in `map`, letting the oldest go
/// once [`MAX_LAN_SIGHTINGS`] devices are kept.
pub(super) fn remember_sighting<V>(
    map: &mut HashMap<DeviceId, V>,
    id: DeviceId,
    value: V,
    at: impl Fn(&V) -> std::time::Instant,
) {
    if !map.contains_key(&id)
        && map.len() >= MAX_LAN_SIGHTINGS
        && let Some(oldest) = map.iter().min_by_key(|(_, v)| at(v)).map(|(peer, _)| *peer)
    {
        map.remove(&oldest);
    }
    map.insert(id, value);
}

/// Tries to start LAN discovery again, waiting longer each time, until it
/// runs or the node stops (#466). One task at a time.
pub(super) fn retry_lan_discovery(shared: &Arc<Shared>) {
    use std::sync::atomic::Ordering::AcqRel;
    if shared.lan_retrying.swap(true, AcqRel) {
        return;
    }
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.clone();
    shared.runtime.spawn(async move {
        let mut wait = Duration::from_secs(2);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
            let Some(shared) = weak.upgrade() else { break };
            if lock(&shared.lan_discovery).is_some() || shared.usb_only() {
                break; // A network change started it meanwhile, or only the cable is wanted.
            }
            match start_lan_discovery(&shared) {
                Ok(()) => {
                    tracing::info!("LAN discovery started");
                    break;
                }
                Err(e) => tracing::debug!(error = %e, "LAN discovery still isn't available"),
            }
            wait = (wait * 2).min(Duration::from_secs(60));
        }
        if let Some(shared) = weak.upgrade() {
            shared.lan_retrying.store(false, std::sync::atomic::Ordering::Release);
        }
    });
}

/// Announces this device on the LAN and watches for others.
pub(super) fn start_lan_discovery(shared: &Arc<Shared>) -> Result<()> {
    if crate::loopback::only() {
        return Ok(()); // mDNS listens on the network.
    }
    {
        let _switch = lock(&shared.mdns_switch);
        let (_, cadence) = shared.desired_mdns_cadence();
        install_mdns_locked(shared, cadence, false)?;
    }
    // The name goes out only while nearby pairing can use it.
    shared.announce_name_on_lan();
    Ok(())
}

/// `name` as mDNS can carry it, cut short to fit if it's too long.
pub(super) fn lan_name(name: &str) -> Option<UserData> {
    let mut announced = name.to_owned();
    while announced.len() > UserData::MAX_LENGTH {
        announced.pop();
    }
    UserData::try_from(announced).ok()
}

/// Updates the running mDNS instance's cadence if LAN discovery is active and
/// the desired cadence changed. No-op without LAN discovery.
pub(super) fn apply_mdns_cadence(shared: &Arc<Shared>, clear_discovered: bool) -> Result<()> {
    let _switch = lock(&shared.mdns_switch);
    let (fast, target) = shared.desired_mdns_cadence();
    let current = lock(&shared.lan_discovery).as_ref().map(|(_, c)| *c);
    if current.is_none_or(|c| c == target) {
        return Ok(());
    }
    let _runtime = shared.runtime.enter();
    install_mdns_locked(shared, target, clear_discovered && fast)
}

/// Starts mDNS with `cadence`, in place of the one running. iroh can't drop a
/// single address lookup, so a swap clears them all and puts the others back.
/// Callers must hold `shared.mdns_switch` and be inside `shared.runtime`.
pub(super) fn install_mdns_locked(
    shared: &Arc<Shared>,
    cadence: Duration,
    clear_discovered: bool,
) -> Result<()> {
    let builder = MdnsAddressLookup::builder().service_name("nectarlink").discovery_cadence(cadence);
    // Every LAN interface, not just the one the OS picks for multicast, which
    // on a PC is often a Hyper-V, WSL or VPN adapter (#148).
    #[cfg(not(target_os = "android"))]
    let builder = builder.multicast_interfaces(is_mdns_interface);
    // A phone only uses the addresses the app names: while it shares mobile
    // data through its hotspot or tethering, the OS would pick mobile data,
    // where mDNS only wakes the radio and no PC hears it. Otherwise the app
    // names none and the OS picks Wi-Fi or Ethernet, as it always did.
    #[cfg(target_os = "android")]
    let builder = {
        let named = shared.mdns_addresses.clone();
        builder.multicast_interfaces(move |ip| named.read().unwrap_or_else(|e| e.into_inner()).contains(&ip))
    };
    let mdns = builder.build(shared.endpoint.id()).map_err(|e| crate::error::net_chain(&e))?;
    let lookups = shared.endpoint.address_lookup().map_err(crate::error::net)?;
    let cancel = shared.cancel.child_token();
    let previous = lock(&shared.lan_discovery).replace((cancel.clone(), cadence));
    let replacing = previous.is_some();
    if let Some((old, _)) = previous {
        old.cancel();
        lookups.clear();
        lookups.add(shared.memory.clone());
        // A nearby list just opened: start it fresh rather than keep what the
        // old mDNS saw, which will never expire now.
        if clear_discovered {
            let gone: Vec<DeviceId> = lock(&shared.discovered).drain().map(|(id, _)| id).collect();
            for id in gone {
                shared.emit(NodeEvent::DiscoveryExpired(id));
            }
        }
    }
    lookups.add(shared.for_networks(SeenOnLan::new(shared, mdns.clone())));

    let weak = Arc::downgrade(shared);
    tokio::spawn(async move {
        use n0_future::StreamExt;
        let mut events = mdns.subscribe().await;
        let mut names = std::collections::HashSet::new();
        loop {
            let event = tokio::select! {
                _ = cancel.cancelled() => return,
                event = events.next() => match event { Some(e) => e, None => return },
            };
            let Some(shared) = weak.upgrade() else { return };
            match event {
                DiscoveryEvent::Discovered { endpoint_info, .. } => {
                    let id = record_mdns_sighting(&shared, &endpoint_info);
                    if shared.store.is_paired(&id).unwrap_or(false) {
                        shared.wake_supervisor(&id);
                        continue;
                    }
                    shared.lan_device_seen(id, endpoint_info.user_data().map(|d| d.to_string()));
                }
                DiscoveryEvent::Heard { endpoint_id } => {
                    let id = crate::device_id(&endpoint_id);
                    remember_sighting(&mut lock(&shared.lan_heard), id, std::time::Instant::now(), |at| *at);
                    if names.len() <= MAX_LAN_SIGHTINGS {
                        names.insert(id);
                    } else if forget_crowd(&shared, cadence) {
                        return;
                    }
                }
                DiscoveryEvent::Expired { endpoint_id } => {
                    let id = crate::device_id(&endpoint_id);
                    names.remove(&id);
                    if shared.usb_peer_addr(&id).is_none() && lock(&shared.discovered).remove(&id).is_some() {
                        shared.emit(NodeEvent::DiscoveryExpired(id));
                    }
                }
                _ => {}
            }
        }
    });
    // A failed internet lookup must not leave the replacement mDNS task absent.
    if replacing {
        restore_internet_lookups(shared)?;
    }
    Ok(())
}

/// Starts mDNS afresh with only a few names again: the library asks less and less often
/// the more devices it knows, so hundreds of names, whoever sent them, would leave it
/// silent for hours. At most every two minutes. Whether it did.
fn forget_crowd(shared: &Arc<Shared>, cadence: Duration) -> bool {
    let mut last = lock(&shared.mdns_switch);
    if last.is_some_and(|at| at.elapsed() < Duration::from_secs(120)) || shared.cancel.is_cancelled() {
        return false;
    }
    *last = Some(std::time::Instant::now());
    tracing::info!("too many names on this network; starting mDNS afresh");
    install_mdns_locked(shared, cadence, false).is_ok()
}

/// Whether mDNS should run on the interface with this address: anything but
/// loopback, link-local (no DHCP lease) and Tailscale, which carries no
/// multicast. Public-numbered LANs stay in (#131).
#[cfg(not(target_os = "android"))]
fn is_mdns_interface(ip: std::net::Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !crate::session::is_tailnet_ip(std::net::IpAddr::V4(ip))
        && carries_multicast(ip)
}

/// On Linux, also leave out interfaces without the MULTICAST flag, such as
/// WireGuard and other point-to-point tunnels: every mDNS send on them fails
/// (WireGuard answers ENOKEY), and swarm-discovery logs an error for each one
/// on every round.
#[cfg(target_os = "linux")]
fn carries_multicast(ip: std::net::Ipv4Addr) -> bool {
    // Asked for each address in turn when they change: one reading does for all of them.
    static READ: Mutex<Option<(std::time::Instant, Vec<netdev::Interface>)>> = Mutex::new(None);
    let mut read = lock(&READ);
    if read.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(1)) {
        *read = Some((std::time::Instant::now(), netdev::get_interfaces()));
    }
    read.as_ref().is_none_or(|(_, interfaces)| interface_carries_multicast(ip, interfaces))
}

#[cfg(all(not(target_os = "linux"), not(target_os = "android")))]
fn carries_multicast(_ip: std::net::Ipv4Addr) -> bool {
    true
}

/// An address no interface reports (it may just have gone away) stays in, as
/// before this check.
#[cfg(target_os = "linux")]
fn interface_carries_multicast(ip: std::net::Ipv4Addr, interfaces: &[netdev::Interface]) -> bool {
    interfaces
        .iter()
        .find(|nic| nic.ipv4.iter().any(|net| net.addr() == ip))
        .is_none_or(netdev::Interface::is_multicast)
}

#[cfg(all(test, target_os = "linux"))]
mod mdns_interface_tests {
    use super::interface_carries_multicast;
    use std::net::Ipv4Addr;

    fn nic(addr: Ipv4Addr, flags: libc::c_int) -> netdev::Interface {
        let mut nic = netdev::Interface::dummy();
        nic.ipv4 = vec![netdev::ipnet::Ipv4Net::new(addr, 24).unwrap()];
        nic.flags = flags as u32;
        nic
    }

    #[test]
    fn point_to_point_tunnels_without_multicast_are_left_out() {
        let lan = Ipv4Addr::new(192, 168, 0, 222);
        let wireguard = Ipv4Addr::new(10, 99, 99, 132);
        let interfaces = [
            nic(lan, libc::IFF_UP | libc::IFF_BROADCAST | libc::IFF_MULTICAST | libc::IFF_RUNNING),
            nic(wireguard, libc::IFF_UP | libc::IFF_POINTOPOINT | libc::IFF_NOARP | libc::IFF_RUNNING),
        ];
        assert!(interface_carries_multicast(lan, &interfaces));
        assert!(!interface_carries_multicast(wireguard, &interfaces));
    }

    #[test]
    fn unknown_addresses_stay_in() {
        assert!(interface_carries_multicast(Ipv4Addr::new(10, 0, 0, 5), &[]));
    }
}

/// Adds the internet lookups Away mode uses. The home relay publisher is
/// made once and put back as it is each time the lookups are rebuilt (on
/// every mDNS pace change, so every screen on and off on a phone): a new one
/// would publish again at once and forget how long to wait after failures.
pub(super) fn add_internet_lookups(shared: &Shared) -> Result<()> {
    use iroh::address_lookup::AddressLookupBuilder;
    let endpoint = &shared.endpoint;
    let lookups = endpoint.address_lookup().map_err(crate::error::net)?;
    let publisher = {
        let mut slot = lock(&shared.pkarr);
        match slot.as_ref() {
            Some(publisher) => Arc::clone(publisher),
            None => Arc::clone(slot.insert(Arc::new(crate::pkarr::Publisher::new(endpoint)?))),
        }
    };
    lookups.add(publisher);
    let pkarr = PkarrResolver::n0_dns().into_address_lookup(endpoint).map_err(crate::error::net)?;
    lookups.add(shared.for_networks(pkarr));
    let dns = DnsAddressLookup::n0_dns().into_address_lookup(endpoint).map_err(crate::error::net)?;
    lookups.add(shared.for_networks(dns));
    Ok(())
}

impl Shared {
    /// `inner`, a way to find devices on a network or the internet, as this node uses it.
    fn for_networks<T>(&self, inner: T) -> ForNetworks<T> {
        ForNetworks { inner, bluetooth_only: self.bluetooth_only.clone() }
    }
}

/// After the lookups were cleared: puts the internet ones back while they're
/// on, and otherwise stops publishing the home relay.
pub(super) fn restore_internet_lookups(shared: &Shared) -> Result<()> {
    if shared.internet_on() {
        add_internet_lookups(shared)
    } else {
        lock(&shared.pkarr).take();
        Ok(())
    }
}
