use crate::{
    heard::{DnsSd, Heard, MAX_DNS_SD_PER_PACKET},
    reading::read_packets,
    sender::MdnsMsg,
    Peer, TxtData,
};
use acto::{ActoCell, ActoRef, ActoRuntime};
use hickory_proto::{
    op::Message,
    rr::{DNSClass, Name, RData, RecordType},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
    str::FromStr,
    sync::Arc,
    time::{Duration, Instant},
};
use thiserror::Error;
use tokio::net::UdpSocket;

/// Errors that can occur when receiving on the socket.
#[derive(Debug, Error)]
#[error("Could not receive from the socket")]
pub struct ReceiverError {
    #[from]
    source: std::io::Error,
}

/// The class Internet with mDNS's cache-flush bit (RFC 6762 §10.2), which Bonjour and
/// Avahi set on every record that's theirs alone (NectarLink patch).
const IN_CACHE_FLUSH: DNSClass = DNSClass::Unknown(0x8001);

fn is_internet(class: DNSClass) -> bool {
    class == DNSClass::IN || class == IN_CACHE_FLUSH
}

/// What a response packet from `addr` says about `service_name`, such as
/// `_nectarlink._udp.local.`, or `None` when it's no response (NectarLink patch, for
/// the tests with recorded packets).
#[doc(hidden)]
pub fn read_response(buf: &[u8], service_name: &str, addr: IpAddr) -> Option<Heard> {
    match handle_msg(buf, &Name::from_str(service_name).ok()?, addr)? {
        MdnsMsg::Response(heard) => Some(heard),
        _ => None,
    }
}

pub(crate) async fn receiver(
    _ctx: ActoCell<(), impl ActoRuntime>,
    service_name: Name,
    socket: Arc<UdpSocket>,
    target: ActoRef<MdnsMsg>,
) -> Result<(), ReceiverError> {
    // NectarLink patch: one error doesn't end it, and there's room for larger packets.
    let error = read_packets(&*socket, |msg, addr| {
        tracing::trace!("received {} bytes from {}", msg.len(), addr);
        if let Some(msg) = handle_msg(msg, &service_name, addr.ip()) {
            target.send(msg);
        }
    })
    .await;
    Err(ReceiverError::from(error))
}

fn handle_msg(buf: &[u8], service_name: &Name, addr: IpAddr) -> Option<MdnsMsg> {
    let packet = match Message::from_vec(buf) {
        Ok(p) => p,
        Err(e) => {
            tracing::debug!("error parsing mDNS packet: {}", e);
            return None;
        }
    };
    for question in &packet.queries {
        if question.query_class() != DNSClass::IN {
            tracing::trace!(
                "received mDNS query with wrong class {}",
                question.query_class()
            );
            continue;
        }
        if question.query_type() != RecordType::PTR {
            tracing::trace!(
                "received mDNS query with wrong type {}",
                question.query_type()
            );
            continue;
        }
        if question.name() != service_name {
            tracing::trace!("received mDNS query for wrong service {}", question.name());
            continue;
        }
        tracing::debug!("received mDNS query for {}", question.name());
        return Some(match addr {
            IpAddr::V4(_) => MdnsMsg::QueryV4,
            IpAddr::V6(_) => MdnsMsg::QueryV6,
        });
    }

    let local = Name::from_str("local.").unwrap();

    // NectarLink patch: a system's DNS-SD service puts the records of an entry in the
    // answers when it announces it and in the additional ones when it's asked for the
    // names, so both are read for everything.
    let records = || packet.answers.iter().chain(&packet.additionals);
    // For how long each entry of such a service says it holds, and which say goodbye.
    let mut lifetimes: BTreeMap<String, u32> = BTreeMap::new();
    let mut leaving: BTreeSet<String> = BTreeSet::new();

    let mut peer_ports: BTreeMap<Name, Vec<(u16, String)>> = BTreeMap::new();
    let mut peer_txt: BTreeMap<String, TxtData> = BTreeMap::new();
    for response in records() {
        if !is_internet(response.dns_class) {
            tracing::trace!(
                "received mDNS response with wrong class {:?}",
                response.dns_class
            );
            continue;
        }
        let name = &response.name;
        if let (RData::PTR(ptr), 0) = (&response.data, response.ttl) {
            if name == service_name && ptr.0.base_name() == *service_name {
                leaving.extend(first_label(&ptr.0));
            }
            continue;
        }
        if name.base_name() != *service_name {
            tracing::trace!("received mDNS response with wrong service {}", name);
            continue;
        }
        tracing::debug!("received mDNS response for {}", name);
        let Some(peer_id_bytes) = name.iter().next() else {
            continue;
        };
        let Ok(peer_id) = std::str::from_utf8(peer_id_bytes) else {
            tracing::debug!(
                "received mDNS response with invalid peer ID {:?}",
                peer_id_bytes
            );
            continue;
        };
        match &response.data {
            RData::SRV(srv) => {
                // Members of the swarm never set the bit; versions before 0.6.6 sent all
                // they had with a lifetime of 0, which was no goodbye.
                if response.dns_class == IN_CACHE_FLUSH {
                    lifetimes.insert(peer_id.to_string(), response.ttl);
                }
                peer_ports
                    .entry(srv.target.clone())
                    .or_default()
                    .push((srv.port, peer_id.to_string()));
            }
            RData::TXT(txt) => {
                for s in txt.txt_data.iter() {
                    let Ok(s) = std::str::from_utf8(s) else {
                        continue;
                    };
                    if s.is_empty() {
                        continue;
                    }
                    let (key, value) = match s.split_once('=') {
                        Some((key, value)) => (key, Some(value)),
                        None => (s, None),
                    };
                    let map = peer_txt.entry(peer_id.to_string()).or_default();
                    if !map.contains_key(key) {
                        map.insert(key.to_string(), value.map(ToString::to_string));
                    }
                }
            }
            _ => {
                tracing::trace!("received mDNS response with wrong data {:?}", response.data);
            }
        }
    }

    let mut peer_addrs: BTreeMap<String, Vec<(IpAddr, u16)>> = BTreeMap::new();
    let mut found_hosts: BTreeSet<&Name> = BTreeSet::new();
    for additional in records() {
        if !is_internet(additional.dns_class) {
            tracing::trace!(
                "received mDNS additional with wrong class {:?}",
                additional.dns_class
            );
            continue;
        }
        let name = &additional.name;
        if name.base_name() != local {
            tracing::trace!("received mDNS additional for wrong service {}", name);
            continue;
        }
        tracing::trace!("received mDNS additional for {}", name);
        let ip: IpAddr = match &additional.data {
            RData::A(a) => a.0.into(),
            RData::AAAA(a) => a.0.into(),
            _ => {
                tracing::debug!(
                    "received mDNS additional with wrong data {:?}",
                    additional.data
                );
                continue;
            }
        };
        // Without its interface, an address of this kind leads nowhere. Bonjour always
        // names one, also when it leaves the others out: then the packet's sender counts.
        if matches!(ip, IpAddr::V6(ip) if ip.is_unicast_link_local()) {
            continue;
        }
        found_hosts.insert(name);
        for (port, peer_id) in peer_ports.get(name).map(|x| &**x).unwrap_or(&[]) {
            peer_addrs
                .entry(peer_id.clone())
                .or_default()
                .push((ip, *port));
        }
    }
    // A service leaves out a host's addresses when it sent them a moment ago for another
    // entry of the same device. The packet came from that host.
    if let IpAddr::V4(_) = addr {
        for (host, entries) in &peer_ports {
            for (port, peer_id) in entries {
                if lifetimes.contains_key(peer_id) && !found_hosts.contains(host) {
                    peer_addrs
                        .entry(peer_id.clone())
                        .or_default()
                        .push((addr, *port));
                }
            }
        }
    }

    let mut heard = Heard::default();
    leaving.extend(
        lifetimes
            .iter()
            .filter(|(_, ttl)| **ttl == 0)
            .map(|(id, _)| id.clone()),
    );
    // A member of the swarm that says where it is stays, whatever its lifetime.
    leaving.retain(|id| !peer_addrs.contains_key(id) || lifetimes.contains_key(id));
    // Of one packet no more than a few: each name nobody heard before can cost another one its
    // place and be told on, and one packet has room for dozens.
    for id in leaving.iter().take(MAX_DNS_SD_PER_PACKET) {
        heard.dns_sd.push(DnsSd {
            id: id.clone(),
            entry: None,
        });
    }
    for (peer_id, mut addrs) in peer_addrs {
        if leaving.contains(&peer_id) {
            continue;
        }
        addrs.sort_unstable();
        addrs.dedup();
        let txt = peer_txt.remove(&peer_id).unwrap_or_default();
        let last_seen = Instant::now();
        let peer = Peer {
            addrs,
            last_seen,
            txt,
        };
        match lifetimes.get(&peer_id) {
            Some(_) if heard.dns_sd.len() >= MAX_DNS_SD_PER_PACKET => {}
            Some(ttl) => heard.dns_sd.push(DnsSd {
                id: peer_id,
                entry: Some((peer, Duration::from_secs((*ttl).into()))),
            }),
            None => {
                heard.swarm.insert(peer_id, peer);
            }
        }
    }
    Some(MdnsMsg::Response(heard))
}

fn first_label(name: &Name) -> Option<String> {
    let label = name.iter().next()?;
    std::str::from_utf8(label).ok().map(ToString::to_string)
}
