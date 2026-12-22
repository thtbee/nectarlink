// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Actions (docs/protocol/actions.md) ----

/// Body of `pc.power`: `lock`, `sleep`, `hibernate` (only to a PC that
/// offers [`pc_power::HIBERNATE`]) or `shutdown` (only to one offering
/// [`pc_power::SHUTDOWN`]) or `restart` (only to one offering [`pc_power::RESTART`])
/// or `screen_off` (only to one offering [`pc_power::SCREEN_OFF`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcPower {
    pub action: String,
}

pub mod pc_power {
    /// Offered by PCs that can hibernate right now (it can be turned off, or
    /// have nowhere to save to).
    pub const HIBERNATE: &str = "pc.power.hibernate";
    /// Offered by PCs a phone may shut down (D372).
    pub const SHUTDOWN: &str = "pc.power.shutdown";
    /// Offered by PCs a phone may restart.
    pub const RESTART: &str = "pc.power.restart";
    /// Offered by PCs that can turn their screens off and leave everything
    /// else running; the mouse or keyboard turns them back on.
    pub const SCREEN_OFF: &str = "pc.power.screen-off";
}

/// The longest link sent, in bytes.
pub const LINK_MAX_BYTES: usize = 4096;

/// Constants and limits for Wake-on-LAN (`docs/protocol/actions.md` §2.3).
pub mod wake {
    /// Offered by PCs that share their adapter addresses (`pc.wake_info`).
    pub const CAP: &str = "pc.wake";
    /// Maximum hardware addresses in a `pc.wake_info` message.
    pub const MAX_ADAPTERS: usize = 8;
    /// Maximum directed subnet broadcast addresses in a `pc.wake_info` message.
    pub const MAX_BROADCASTS: usize = 16;
    /// Size of a standard Wake-on-LAN magic packet (`6 + 16 * 6`).
    pub const MAGIC_PACKET_BYTES: usize = 102;
    /// Standard UDP ports for Wake-on-LAN magic packets.
    pub const DEFAULT_PORTS: &[u16] = &[9, 7];
}

/// Parses a 6-byte hardware (MAC) address written as `"aa:bb:cc:dd:ee:ff"` or
/// `"AA-BB-CC-DD-EE-FF"`. Rejects all-zero (`00:00:00:00:00:00`) and broadcast
/// (`ff:ff:ff:ff:ff:ff`) addresses.
pub fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let s = s.trim();
    let sep = if s.contains(':') { ':' } else { '-' };
    let mut bytes = [0u8; 6];
    let mut parts = s.split(sep);
    for slot in &mut bytes {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *slot = u8::from_str_radix(part, 16).ok()?;
    }
    // A multicast address (first octet's low bit set) is no adapter's own.
    if parts.next().is_some() || bytes == [0; 6] || bytes[0] & 1 == 1 {
        return None;
    }
    Some(bytes)
}

/// Formats a 6-byte hardware (MAC) address as lowercase `"aa:bb:cc:dd:ee:ff"`.
pub fn format_mac(mac: &[u8; 6]) -> String {
    format!("{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", mac[0], mac[1], mac[2], mac[3], mac[4], mac[5])
}

/// Builds the standard 102-byte Wake-on-LAN magic packet: 6 bytes of `0xFF`
/// followed by `mac` repeated 16 times.
pub fn magic_packet(mac: &[u8; 6]) -> [u8; wake::MAGIC_PACKET_BYTES] {
    let mut pkt = [0xffu8; wake::MAGIC_PACKET_BYTES];
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(mac);
    }
    pkt
}

/// Computes the directed IPv4 subnet broadcast address (`ip | !mask`) from an
/// adapter's IPv4 address and on-link prefix length (`1..=30`). Rejects
/// unspecified, loopback, link-local (`169.254.0.0/16`), multicast and
/// broadcast addresses.
pub fn ipv4_broadcast(ip: std::net::Ipv4Addr, prefix_len: u8) -> Option<std::net::Ipv4Addr> {
    if !(1..=30).contains(&prefix_len)
        || ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
    {
        return None;
    }
    let mask = u32::MAX << (32 - u32::from(prefix_len));
    let bcast = std::net::Ipv4Addr::from(u32::from(ip) | !mask);
    (!bcast.is_unspecified() && !bcast.is_loopback() && !bcast.is_multicast()).then_some(bcast)
}

fn parse_wake_broadcast(s: &str) -> Option<std::net::Ipv4Addr> {
    let ip: std::net::Ipv4Addr = s.trim().parse().ok()?;
    if ip.is_unspecified() || ip.is_loopback() || ip.is_link_local() || ip.is_multicast() {
        return None;
    }
    Some(ip)
}

/// Body of `pc.wake_info` (`docs/protocol/actions.md` §2.3): the PC's
/// wake-capable adapter MAC addresses and directed subnet broadcast addresses.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcWakeInfo {
    /// Hardware addresses (`"aa:bb:cc:dd:ee:ff"`), preferred adapter first.
    /// Empty when the user turned `pc_actions` off for this phone.
    #[serde(default)]
    pub macs: Vec<String>,
    /// Directed IPv4 subnet broadcast addresses (e.g. `"192.168.1.255"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub broadcasts: Vec<String>,
}

/// Never prints hardware or IP addresses in logs (protocol v0 §11).
impl std::fmt::Debug for PcWakeInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcWakeInfo")
            .field("macs", &self.macs.len())
            .field("broadcasts", &self.broadcasts.len())
            .finish()
    }
}

impl PcWakeInfo {
    pub fn is_valid(&self) -> bool {
        self.macs.len() <= wake::MAX_ADAPTERS
            && self.broadcasts.len() <= wake::MAX_BROADCASTS
            && self.macs.iter().all(|m| parse_mac(m).is_some())
            && self.broadcasts.iter().all(|b| parse_wake_broadcast(b).is_some())
    }

    /// Normalizes MAC addresses to lowercase `"aa:bb:cc:dd:ee:ff"`, filters out
    /// invalid entries, deduplicates preserving order, and enforces protocol
    /// bounds.
    pub fn sanitized(self) -> Self {
        let mut macs = Vec::new();
        for m in self.macs {
            if let Some(bytes) = parse_mac(&m) {
                let norm = format_mac(&bytes);
                if !macs.contains(&norm) {
                    macs.push(norm);
                    if macs.len() >= wake::MAX_ADAPTERS {
                        break;
                    }
                }
            }
        }
        if macs.is_empty() {
            return Self::default();
        }
        let mut broadcasts = Vec::new();
        for b in self.broadcasts {
            if let Some(ip) = parse_wake_broadcast(&b) {
                let norm = ip.to_string();
                if !broadcasts.contains(&norm) {
                    broadcasts.push(norm);
                    if broadcasts.len() >= wake::MAX_BROADCASTS {
                        break;
                    }
                }
            }
        }
        Self { macs, broadcasts }
    }

    /// Encodes as `"mac1,mac2|bcast1,bcast2"` for the `peers.wake_info` column.
    pub fn to_storage_string(&self) -> String {
        let clean = self.clone().sanitized();
        if clean.macs.is_empty() {
            String::new()
        } else {
            format!("{}|{}", clean.macs.join(","), clean.broadcasts.join(","))
        }
    }

    /// Decodes from the `peers.wake_info` column (`None` when empty or invalid).
    pub fn from_storage_str(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (macs_part, bcasts_part) = s.split_once('|').unwrap_or((s, ""));
        let info = Self {
            macs: macs_part.split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect(),
            broadcasts: bcasts_part.split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect(),
        }
        .sanitized();
        (!info.macs.is_empty()).then_some(info)
    }
}

/// Relayed Wake-on-LAN request (`wake.relay`): sent to an online paired peer on
/// the target LAN asking it to broadcast a UDP magic packet for `mac`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeRelay {
    pub mac: [u8; 6],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broadcast: Option<String>,
}

/// Never prints the hardware address.
impl std::fmt::Debug for WakeRelay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WakeRelay").field("broadcast", &self.broadcast.is_some()).finish()
    }
}

/// Low-latency PCM audio frame (`audio.pcm`) streamed from a PC to a phone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioPcmFrame {
    pub sample_rate: u32,
    pub channels: u8,
    #[serde(with = "serde_bytes")]
    pub pcm: Vec<u8>,
}

/// Never prints the sound.
impl std::fmt::Debug for AudioPcmFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioPcmFrame")
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .field("pcm", &self.pcm.len())
            .finish()
    }
}
