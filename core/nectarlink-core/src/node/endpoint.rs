// SPDX-License-Identifier: MPL-2.0

use super::*;

const PORT_FILE: &str = "port";
/// Retrying the saved ports: 5 × 200 ms.
pub(super) const PORT_RETRIES: usize = 5;
pub(super) const PORT_RETRY_DELAY: Duration = Duration::from_millis(200);

/// The UDP ports the endpoint listens on, remembered across restarts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ports {
    pub(super) v4: u16,
    /// None where the machine has no IPv6, or it was never bound ("Connect over mobile
    /// data" was off at every start).
    pub(super) v6: Option<u16>,
}

impl Ports {
    /// Reads "<v4> [<v6>]".
    pub(super) fn load(dir: &std::path::Path) -> Option<Ports> {
        let text = std::fs::read_to_string(dir.join(PORT_FILE)).ok()?;
        let mut parts = text.split_whitespace().map(str::parse::<u16>);
        let v4 = parts.next()?.ok().filter(|p| *p != 0)?;
        let v6 = parts.next().and_then(Result::ok).filter(|p| *p != 0);
        Some(Ports { v4, v6 })
    }

    pub(super) fn of(bound: &[SocketAddr]) -> Option<Ports> {
        let v4 = bound.iter().find(|a| a.is_ipv4() && crate::loopback::is_open_to_others(a.ip()))?.port();
        let v6 = bound.iter().find(|a| a.is_ipv6() && a.ip().is_unspecified()).map(SocketAddr::port);
        Some(Ports { v4, v6 })
    }

    /// The IPv6 socket to bind, and whether the start fails without it. With no port saved
    /// (the last start was without mobile data, which binds IPv4 only, or there is no IPv6
    /// here) any port will do, and none is no reason to stop.
    pub(super) fn v6_socket(self) -> (SocketAddr, bool) {
        (SocketAddr::from(([0u16; 8], self.v6.unwrap_or(0))), self.v6.is_some())
    }

    pub(super) fn save(self, dir: &std::path::Path) {
        let text = match self.v6 {
            Some(v6) => format!("{} {v6}", self.v4),
            None => self.v4.to_string(),
        };
        if let Err(e) = std::fs::write(dir.join(PORT_FILE), text) {
            tracing::warn!(error = %e, "can't remember the ports");
        }
    }
}

/// The most that waits to go out as datagrams (live sound, the pointer, the pen): a third of a
/// second of a PC's sound at 48 kHz. Beyond it the oldest goes, as what comes late is only
/// thrown away by the player. The default of 1 MiB kept five seconds, and after a stall sent
/// all of it in one burst that filled the network again (#1803).
const DATAGRAMS_WAITING: usize = 64 * 1024;

/// How connections are kept: `keep_alive` for the connection as a whole, and `idle` until a
/// silent one ends. iroh keeps each path of it alive by itself ([`KEEP_ALIVE_INTERVAL`]).
pub(super) fn transport_config(
    tuning: &crate::TransportTuning,
    keep_alive: Duration,
    idle: Duration,
) -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .keep_alive_interval(keep_alive)
        .default_path_keep_alive_interval(KEEP_ALIVE_INTERVAL)
        .max_idle_timeout(Some(idle.try_into().expect("the idle timeout fits a QUIC varint")))
        .stream_receive_window(VarInt::from_u32(tuning.stream_window))
        .receive_window(VarInt::from_u32(tuning.connection_window))
        .send_window(u64::from(tuning.connection_window))
        .datagram_send_buffer_size(DATAGRAMS_WAITING)
        .congestion_controller_factory(tuning.controller())
        .enable_segmentation_offload(tuning.segmentation_offload)
        .build()
}

/// Binds the endpoint on `ports`, or any free ports.
pub(super) async fn bind_endpoint(
    config: &NodeConfig,
    secret: iroh::SecretKey,
    ports: Option<Ports>,
    relay_map: RelayMap,
    proxy: Option<&url::Url>,
    path_choice: &crate::path_choice::PathChoice,
    #[cfg(feature = "test-support")] pin_first_path: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Endpoint> {
    let tuning = config.transport;
    tracing::info!(
        congestion = ?tuning.congestion,
        stream_window = tuning.stream_window,
        connection_window = tuning.connection_window,
        segmentation_offload = tuning.segmentation_offload,
        "transport"
    );
    // The connection's own keep-alive can't be changed later and would ping every path, so it
    // comes no sooner than a resting link's slowest.
    let transport = transport_config(&tuning, session::REST_KEEP_ALIVE_ASLEEP, IDLE_TIMEOUT);
    let mut builder = Endpoint::builder(presets::Minimal)
        // Hybrid post-quantum key exchange first (src/tls.rs).
        .crypto_provider(crate::tls::provider())
        .secret_key(secret)
        .alpns(vec![
            ALPN_SESSION.to_vec(),
            ALPN_PAIR.to_vec(),
            nectarlink_protocol::ALPN_SEND.to_vec(),
            nectarlink_protocol::ALPN_VISIT.to_vec(),
        ])
        .path_selector(Arc::new(path_choice.clone()))
        // Keep a relay transport even in LAN mode, so it can be enabled later.
        .relay_mode(RelayMode::Custom(relay_map))
        .transport_config(transport);
    if let Some(proxy) = proxy {
        builder = builder.proxy_url(proxy.clone());
    }
    #[cfg(feature = "test-support")]
    if let Some(pinned) = pin_first_path {
        builder = builder.path_selector(std::sync::Arc::new(crate::test_support::PinFirstPath::new(pinned)));
    }
    let loopback_only = crate::loopback::only();
    if !config.away_mode || ports.is_some() || loopback_only {
        builder = builder.clear_ip_transports();
    }
    #[cfg(target_os = "linux")]
    if let Some(name) = config.network_interface.as_deref().filter(|name| !name.is_empty() && !loopback_only)
    {
        builder = crate::direct_network::bind_lan_interface(builder, name, config.away_mode)?;
    }
    if loopback_only {
        builder = builder
            .portmapper_config(PortmapperConfig::Disabled)
            .bind_addr(SocketAddr::from(([127, 0, 0, 1], ports.map_or(0, |p| p.v4))))
            .map_err(crate::error::net)?;
    } else if !config.away_mode {
        let v4_port = ports.map_or(0, |p| p.v4);
        builder = builder
            .portmapper_config(PortmapperConfig::Disabled)
            .bind_addr(SocketAddr::from(([0, 0, 0, 0], v4_port)))
            .map_err(crate::error::net)?;
    } else if let Some(ports) = ports {
        builder = builder.bind_addr(SocketAddr::from(([0, 0, 0, 0], ports.v4))).map_err(crate::error::net)?;
        let (v6, required) = ports.v6_socket();
        builder = builder
            .bind_addr_with_opts(v6, iroh::endpoint::BindOpts::default().set_is_required(required))
            .map_err(crate::error::net)?;
    }
    builder.bind().await.map_err(crate::error::net)
}

/// How this device's addresses changed since the last look at them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NetworkChange {
    /// Not at all, or nothing was seen before. The app was only told to look: the screen
    /// came on, the PC woke up, someone pressed Refresh.
    Same,
    /// Every address is still there, and there are new ones.
    Added,
    /// At least one is gone.
    Moved,
}

/// What happened from the addresses `seen` at the last look to those `now`.
pub(super) fn network_change(
    seen: Option<&[netdev::ipnet::IpNet]>,
    now: &[netdev::ipnet::IpNet],
) -> NetworkChange {
    let Some(seen) = seen else { return NetworkChange::Same };
    let addrs = |nets: &[netdev::ipnet::IpNet]| {
        nets.iter().map(|n| n.addr()).collect::<std::collections::BTreeSet<_>>()
    };
    let (seen, now) = (addrs(seen), addrs(now));
    match (seen.is_subset(&now), now.len() > seen.len()) {
        (true, true) => NetworkChange::Added,
        (true, false) => NetworkChange::Same,
        (false, _) => NetworkChange::Moved,
    }
}

/// Whether every device in `paths` (one entry per auto-reconnecting paired
/// device, `None` while it's offline) is connected over a local path.
pub(super) fn all_local(paths: &[Option<ConnectionPath>]) -> bool {
    !paths.is_empty()
        && paths.iter().all(|path| {
            matches!(
                path,
                Some(
                    ConnectionPath::Lan
                        | ConnectionPath::Usb
                        | ConnectionPath::UsbNetwork
                        | ConnectionPath::Bluetooth
                )
            )
        })
}

/// Reconciles the live relay map with [`Shared::relays_to_check`]. The
/// caller holds `away_switch`.
pub(super) async fn apply_relays(shared: &Shared) -> bool {
    let desired = shared.relays_to_check();
    let mut changed = false;
    for config in desired.relays::<Vec<_>>() {
        if !shared.relay_map.contains(&config.url) {
            shared.endpoint.insert_relay(config.url.clone(), config).await;
            changed = true;
        }
    }
    for url in shared.relay_map.urls::<Vec<_>>() {
        if !desired.contains(&url) {
            shared.endpoint.remove_relay(&url).await;
            changed = true;
        }
    }
    changed
}

/// Keeps the relay map in line with [`Shared::relays_to_check`] as devices
/// connect, move between paths or drop, and as iroh picks a home relay.
/// Changing the map only changes what iroh's network checks probe: sessions
/// and their paths stay as they are.
pub(super) fn watch_relay_scope(shared: &Arc<Shared>) {
    let weak = Arc::downgrade(shared);
    let wake = shared.relay_scope.clone();
    let cancel = shared.cancel.child_token();
    let mut home = shared.endpoint.home_relay_status();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = wake.notified() => {}
                changed = home.updated() => if changed.is_err() { return },
                _ = cancel.cancelled() => return,
            }
            let Some(shared) = weak.upgrade() else { return };
            let _one_at_a_time = shared.away_switch.lock().await;
            if apply_relays(&shared).await {
                tracing::debug!(relays = shared.relay_map.len(), "relays to check updated");
            }
        }
    });
}

/// Brings relays and internet lookups in line with Away mode, while running.
/// Off, nothing is published or looked up and no relay is picked or used. iroh
/// keeps its idle connection to the current home relay until the endpoint
/// closes (`handle_net_report_report` holds on to it), which needs a restart.
pub(super) async fn apply_internet_services(shared: &Arc<Shared>) {
    let _one_at_a_time = shared.away_switch.lock().await;
    let on = shared.internet_on();
    apply_relays(shared).await;
    if shared.usb_only() {
        stop_lan_discovery(shared);
    }
    let lookups = {
        let _switch = lock(&shared.mdns_switch);
        if lock(&shared.lan_discovery).is_some() {
            // Swapping mDNS clears the lookups and puts back what Away mode allows.
            let (_, cadence) = shared.desired_mdns_cadence();
            install_mdns_locked(shared, cadence, false)
        } else {
            shared.endpoint.address_lookup().map_err(crate::error::net).and_then(|lookups| {
                lookups.clear();
                lookups.add(shared.memory.clone());
                restore_internet_lookups(shared)
            })
        }
    };
    if let Err(e) = lookups {
        tracing::warn!(error = %e, "can't update address lookups");
    }
    if !shared.usb_only()
        && shared.lan_wanted.load(std::sync::atomic::Ordering::Relaxed)
        && lock(&shared.lan_discovery).is_none()
        && let Err(e) = start_lan_discovery(shared)
    {
        tracing::warn!(error = %e, "LAN discovery isn't available yet; trying again");
        retry_lan_discovery(shared);
    }
    shared.endpoint.network_change().await;
    tracing::info!(on, "internet services updated");
    if on {
        shared.nudge_reconnect();
    }
}
