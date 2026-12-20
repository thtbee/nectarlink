// SPDX-License-Identifier: MPL-2.0

/// Returns true if `ip` is a local/private LAN or loopback address, or a
/// Tailscale tailnet address (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`).
/// Global internet addresses (public IPv4, `2000::/3`) are rejected.
///
/// Tailnet addresses count as local: Tailscale's WireGuard network is private
/// to the user's devices, and it's how a PC is reached from another network
/// without relays. Carrier CGNAT shares `100.64.0.0/10`, but a direct path
/// still needs the paired device's key, and relays stay off.
pub fn is_lan_ip(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_link_local()
                || v4.is_loopback()
                || is_tailnet_ip(std::net::IpAddr::V4(v4))
        }
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// Returns true if `ip` is inside one of `own_nets`, this device's own
/// networks (each interface's address and prefix), for addresses outside the
/// private ranges: a home network with global IPv6, where hosts share their
/// router's `/64` (a phone on mobile data gets a prefix of its own), or an
/// office or university network numbered from a public IPv4 range. These
/// otherwise looked like the internet and the session closed (#774, #779,
/// #796). Implausibly wide prefixes (shorter than /16 for IPv4 or /48 for
/// IPv6) and loopback never count.
pub(crate) fn is_on_own_link(ip: std::net::IpAddr, own_nets: &[netdev::ipnet::IpNet]) -> bool {
    let ip = ip.to_canonical();
    let usable = match ip {
        std::net::IpAddr::V4(v4) => {
            !(v4.is_loopback() || v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast())
        }
        std::net::IpAddr::V6(v6) => !(v6.is_loopback() || v6.is_unspecified() || v6.is_multicast()),
    };
    usable
        && own_nets.iter().any(|net| {
            let plausible = match net {
                netdev::ipnet::IpNet::V4(n) => n.prefix_len() >= 16 && !n.addr().is_loopback(),
                netdev::ipnet::IpNet::V6(n) => n.prefix_len() >= 48 && !n.addr().is_loopback(),
            };
            plausible && net.contains(&ip)
        })
}

/// A router this device's default interface sends through: its address and
/// its link-layer address (all zero when the OS didn't resolve it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gateway {
    pub(crate) ip: std::net::IpAddr,
    pub(crate) mac: [u8; 6],
}

/// The router among `gateways` that `ip` is, if it's one of them.
pub(crate) fn gateway_at(ip: std::net::IpAddr, gateways: &[Gateway]) -> Option<Gateway> {
    let ip = ip.to_canonical();
    gateways.iter().find(|g| g.ip == ip).copied()
}

/// Whether `seen`, a router a peer was found at, is still one this device
/// sends through: the same address and, when both are known, the same
/// link-layer address, so another network whose router has that address
/// doesn't count.
pub(crate) fn is_current_gateway(seen: &Gateway, gateways: &[Gateway]) -> bool {
    const UNKNOWN: [u8; 6] = [0; 6];
    gateways.iter().any(|g| g.ip == seen.ip && (g.mac == seen.mac || g.mac == UNKNOWN || seen.mac == UNKNOWN))
}

/// Whether a peer is this device's router right now, so this device is on its
/// hotspot with no router in between that could keep the two apart: it
/// announced the address of one of `gateways` over mDNS (`announced`), or a
/// connection found it at a gateway (`seen`) that's still the one in use
/// (#1418).
pub(crate) fn is_peer_router(
    announced: &[std::net::SocketAddr],
    seen: Option<&Gateway>,
    gateways: &[Gateway],
) -> bool {
    announced.iter().any(|a| gateway_at(a.ip(), gateways).is_some())
        || seen.is_some_and(|g| is_current_gateway(g, gateways))
}

/// What kind of address a path goes to, for logs, without the address itself.
pub(crate) fn address_kind(ip: std::net::IpAddr) -> &'static str {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) if v4.is_loopback() => "v4-loopback",
        std::net::IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => "v4-private",
        ip @ std::net::IpAddr::V4(_) if is_tailnet_ip(ip) => "v4-tailnet",
        std::net::IpAddr::V4(_) => "v4-public",
        std::net::IpAddr::V6(v6) if v6.is_loopback() => "v6-loopback",
        std::net::IpAddr::V6(v6) if v6.is_unicast_link_local() => "v6-link-local",
        ip @ std::net::IpAddr::V6(_) if is_tailnet_ip(ip) => "v6-tailnet",
        std::net::IpAddr::V6(v6) if v6.is_unique_local() => "v6-ula",
        std::net::IpAddr::V6(_) => "v6-global",
    }
}

/// Returns true if `ip` reaches a peer on this network: a LAN address
/// (`is_lan_ip`), or one the peer announced over mDNS here (`announced`).
/// mDNS doesn't cross routers, so the second covers home networks numbered
/// outside the private ranges (#131).
pub(crate) fn is_lan_peer_ip(ip: std::net::IpAddr, announced: &[std::net::SocketAddr]) -> bool {
    let ip = ip.to_canonical();
    is_lan_ip(ip) || announced.iter().any(|a| a.ip().to_canonical() == ip)
}

/// Returns true if `ip` is in Tailscale's ranges: IPv4 `100.64.0.0/10` (the
/// shared address space it assigns from) or IPv6 `fd7a:115c:a1e0::/48`.
pub(crate) fn is_tailnet_ip(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 100 && (b & 0xC0) == 64
        }
        std::net::IpAddr::V6(v6) => {
            let seg = v6.segments();
            seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0
        }
    }
}

/// Returns true if `ip` is on a network of this place only: a private or link-local
/// IPv4 address, a link-local or unique-local IPv6 one, or loopback. Unlike
/// [`is_lan_ip`], tailnet addresses and carrier CGNAT (`100.64.0.0/10`) don't count:
/// they reach a device anywhere, over mobile data too.
pub(crate) fn is_private_lan_ip(ip: std::net::IpAddr) -> bool {
    if is_tailnet_ip(ip) {
        return false;
    }
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// Returns true if `a` and `b` are on the same subnet as far as can be told without
/// the interface's prefix: the same `/64` for IPv6, the same `/24` for IPv4.
pub(crate) fn is_same_subnet(a: std::net::IpAddr, b: std::net::IpAddr) -> bool {
    match (a.to_canonical(), b.to_canonical()) {
        (std::net::IpAddr::V4(a), std::net::IpAddr::V4(b)) => a.octets()[..3] == b.octets()[..3],
        (std::net::IpAddr::V6(a), std::net::IpAddr::V6(b)) => is_same_ipv6_subnet(a, b),
        _ => false,
    }
}

/// Returns true if two IPv6 addresses share the same `/64` subnet prefix.
pub(crate) fn is_same_ipv6_subnet(a: std::net::Ipv6Addr, b: std::net::Ipv6Addr) -> bool {
    a.segments()[..4] == b.segments()[..4]
}

/// Whether `addr`, a path's remote address, is the loopback tunnel at `tunnel`.
pub(super) fn is_tunnel_path(addr: &iroh::TransportAddr, tunnel: std::net::SocketAddr) -> bool {
    match addr {
        iroh::TransportAddr::Ip(addr) => {
            addr.ip().to_canonical().is_loopback() && addr.port() == tunnel.port()
        }
        _ => false,
    }
}

/// Whether a connection's open paths avoid a tunnel: `true` if a non-tunnel
/// path is selected, or if no path is marked selected and at least one open
/// path is not the tunnel. Each item is `(is_tunnel, is_selected)`.
///
/// iroh 1.3 can report a non-empty path list with no selected entry on Windows
/// after a local address change, or on the receiver after a second connection
/// from the same peer (such as `Shared::probe_usb_tunnel`) shifts the
/// per-remote selection to the tunnel and closes. Treating an unselected open
/// LAN/relay path as avoiding the tunnel keeps that live session up instead of
/// closing it and flashing offline.
pub(super) fn paths_avoid_tunnel(paths: impl IntoIterator<Item = (bool, bool)>) -> bool {
    let mut has_other_path = false;
    for (is_tunnel, is_selected) in paths {
        if is_selected {
            return !is_tunnel;
        }
        if !is_tunnel {
            has_other_path = true;
        }
    }
    has_other_path
}

/// Whether a connection's open paths run on a tunnel: `true` if the tunnel is
/// selected, or if no path is marked selected and every open path is the
/// tunnel. Each item is `(is_tunnel, is_selected)`.
pub(super) fn paths_use_tunnel(paths: impl IntoIterator<Item = (bool, bool)>) -> bool {
    let mut saw_any = false;
    let mut all_tunnel = true;
    for (is_tunnel, is_selected) in paths {
        saw_any = true;
        if is_selected {
            return is_tunnel;
        }
        if !is_tunnel {
            all_tunnel = false;
        }
    }
    saw_any && all_tunnel
}

pub(super) fn direct_ip_addr(addr: &iroh::TransportAddr) -> Option<std::net::SocketAddr> {
    match addr {
        iroh::TransportAddr::Ip(addr) => Some(*addr),
        _ => None,
    }
}
