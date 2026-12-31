// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the Connection Doctor asks macOS. What can't be read here is an error,
//! which gives no row: macOS doesn't say whether its firewall lets an app in.

#![allow(unsafe_code)]

use std::{
    net::{Ipv4Addr, UdpSocket},
    os::fd::AsRawFd,
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Firewall {
    pub on: bool,
    pub allowed: bool,
    pub blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    pub trusted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Adapters {
    pub local_address: bool,
    pub vpn: Option<String>,
}

pub fn firewall(_exe: &Path) -> Result<Firewall, String> {
    Err("firewall check is not supported on macOS".into())
}

pub fn networks() -> Result<Vec<Network>, String> {
    Err("network profile check is not supported on macOS".into())
}

pub fn adapters() -> Adapters {
    Adapters { local_address: ipv4_addresses().iter().any(|(name, ip)| on_a_network(name, *ip)), vpn: None }
}

/// Whether macOS keeps NectarLink from the devices on its networks (Privacy &
/// Security › Local Network). It doesn't say so when asked: what's sent there
/// has "no route to host", though the Mac has an address there.
pub fn local_network_refused() -> bool {
    let tries = ipv4_addresses().into_iter().filter(|(name, ip)| on_a_network(name, *ip));
    refused(tries.map(|(_, ip)| send_nearby(ip)))
}

/// Refused on each network that was tried, and there was one.
fn refused(tries: impl Iterator<Item = std::io::Result<()>>) -> bool {
    let mut any = false;
    for tried in tries {
        match tried {
            Err(e) if e.raw_os_error() == Some(libc::EHOSTUNREACH) => any = true,
            _ => return false,
        }
    }
    any
}

/// Sends an mDNS message that asks nothing to the network this Mac has the address `from` on.
fn send_nearby(from: Ipv4Addr) -> std::io::Result<()> {
    let socket = UdpSocket::bind((from, 0))?;
    let interface = libc::in_addr { s_addr: u32::from(from).to_be() };
    // SAFETY: the socket is open, and the option takes an `in_addr`, as long as it says.
    let set = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_IP,
            libc::IP_MULTICAST_IF,
            (&raw const interface).cast(),
            size_of::<libc::in_addr>() as libc::socklen_t,
        )
    };
    if set != 0 {
        return Err(std::io::Error::last_os_error());
    }
    socket.send_to(&[0; 12], (Ipv4Addr::new(224, 0, 0, 251), 5353)).map(|_| ())
}

/// Whether address `ip` of interface `name` means that this Mac is on a network
/// others can be on: not a VPN's, a virtual machine's or AirDrop's, and not one
/// the Mac gave itself because nobody answered.
fn on_a_network(name: &str, ip: Ipv4Addr) -> bool {
    const OWN: [&str; 13] =
        ["lo", "utun", "ipsec", "ppp", "tun", "tap", "gif", "stf", "awdl", "llw", "vmnet", "vmenet", "vnic"];
    // Bridges for virtual machines and Internet Sharing start at 100; `bridge0` is Thunderbolt's.
    let shared = name.strip_prefix("bridge").and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n >= 100);
    !shared
        && !OWN.iter().any(|own| name.starts_with(own))
        && !(ip.is_loopback() || ip.is_link_local() || ip.is_unspecified())
}

/// The IPv4 addresses of the interfaces that are up and connected.
fn ipv4_addresses() -> Vec<(String, Ipv4Addr)> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `getifaddrs` fills in a linked list, freed below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return found;
    }
    let mut next = list;
    // SAFETY: `next` is null or an entry of the list, which isn't freed yet.
    while let Some(entry) = unsafe { next.as_ref() } {
        next = entry.ifa_next;
        let connected = libc::IFF_UP | libc::IFF_RUNNING;
        if entry.ifa_name.is_null()
            || entry.ifa_addr.is_null()
            || entry.ifa_flags as i32 & connected != connected
        {
            continue;
        }
        // SAFETY: the address isn't null, and each starts with its family.
        if i32::from(unsafe { (*entry.ifa_addr).sa_family }) != libc::AF_INET {
            continue;
        }
        // SAFETY: one of the family AF_INET is a `sockaddr_in`; it's copied out
        // without relying on its alignment.
        let address = unsafe { std::ptr::read_unaligned(entry.ifa_addr.cast::<libc::sockaddr_in>()) };
        // SAFETY: the name is a string with its end, as long as the list lives.
        let name = unsafe { std::ffi::CStr::from_ptr(entry.ifa_name) }.to_string_lossy().into_owned();
        found.push((name, Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr))));
    }
    // SAFETY: the list `getifaddrs` gave, once, and nothing points into it anymore.
    unsafe { libc::freeifaddrs(list) };
    found
}

pub fn fix_firewall(_exe: &Path) -> Result<bool, String> {
    Err("automatic firewall configuration is not supported on macOS".into())
}

pub fn open_local_network_settings() -> bool {
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork")
        .spawn()
        .is_ok()
}

pub fn open_firewall_settings() -> bool {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Firewall")
        .spawn();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_network_others_can_be_on_counts() {
        let home = Ipv4Addr::new(192, 168, 1, 20);
        for name in ["en0", "en7", "bridge0"] {
            assert!(on_a_network(name, home), "{name}");
        }
        for name in ["lo0", "utun4", "ipsec0", "awdl0", "llw0", "bridge100", "vmenet0", "vnic1"] {
            assert!(!on_a_network(name, home), "{name}");
        }
        assert!(!on_a_network("en0", Ipv4Addr::new(169, 254, 3, 4)), "nobody gave it an address");
    }

    #[test]
    fn refused_means_on_every_network() {
        let no = |code| Err(std::io::Error::from_raw_os_error(code));
        assert!(refused([no(libc::EHOSTUNREACH)].into_iter()));
        assert!(refused([no(libc::EHOSTUNREACH), no(libc::EHOSTUNREACH)].into_iter()));
        assert!(!refused([no(libc::EHOSTUNREACH), Ok(())].into_iter()));
        assert!(!refused([no(libc::ENETDOWN)].into_iter()), "something else is wrong");
        assert!(!refused(std::iter::empty()), "no network to be kept from");
    }

    #[test]
    fn reads_this_macs_addresses() {
        assert!(ipv4_addresses().iter().any(|(name, ip)| name == "lo0" && ip.is_loopback()));
    }
}
