// SPDX-License-Identifier: MPL-2.0
//! What a PC makes of Bonjour's packets (third_party/swarm-discovery), and that they
//! leave the pace PCs and Android phones share alone.

use std::{
    net::{IpAddr, Ipv4Addr},
    time::{Duration, Instant},
};

use swarm_discovery::{
    Peer,
    heard::{DnsSd, Heard, Known, MAX_DNS_SD, MAX_DNS_SD_PER_PACKET, MAX_SWARM},
    receiver::read_response,
};

const SERVICE: &str = "_nectarlink._udp.local.";
const PHONE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 77, 2));

fn bytes(hex: &str) -> Vec<u8> {
    data_encoding::HEXLOWER.decode(hex.as_bytes()).expect("hex")
}

fn read(hex: &str) -> Heard {
    read_response(&bytes(hex), SERVICE, PHONE).expect("a response")
}

/// `(id, addresses, name)` of each entry, or its goodbye.
type Entry = (String, Option<(Vec<(IpAddr, u16)>, Option<String>)>);

fn entries(heard: &Heard) -> Vec<Entry> {
    let said =
        |peer: &Peer| (peer.addrs().to_vec(), peer.txt_attribute("user-data").flatten().map(str::to_owned));
    heard.dns_sd.iter().map(|e| (e.id.clone(), e.entry.as_ref().map(|(peer, _)| said(peer)))).collect()
}

// Recorded on a network of two machines from mDNSResponder 878.270.2, Bonjour's own daemon,
// announcing an iPhone's entry (`Node::system_announcement`) from a host "Test-iPhone".

const ID: &str = "lbtgmztgmztgmztgmztgmztgmztgmztgmztgmztgmztgmztgmzta";

/// When the entry is new: its records are the answers.
const ANNOUNCED: &str = concat!(
    "000084000000000500000002346c6274676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d",
    "7a74676d7a74676d7a74676d7a74676d7a74610b5f6e65637461726c696e6b045f756470056c6f63616c00001080",
    "0100001194001615757365722d646174613d54657374206950686f6e65095f7365727669636573075f646e732d73",
    "64c04d000c0001000011940002c041c041000c0001000011940002c00cc00c0021800100000078001400000000c3",
    "cb0b546573742d6950686f6e65c052c0b900018001000000780004c0a84d02c00c002f8001000011940009c00c00",
    "050000800040c0b9002f8001000000780005c0b9000140",
);

/// The answer to a PC's question who's there: only the entry's name is among the answers.
const ANSWER: &str = concat!(
    "0000840000000001000000050b5f6e65637461726c696e6b045f756470056c6f63616c00000c0001000011940037",
    "346c6274676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d",
    "7a74676d7a7461c00cc02e0010800100001194001615757365722d646174613d54657374206950686f6e65c02e00",
    "21800100000078001400000000c3cb0b546573742d6950686f6e65c01dc09900018001000000780004c0a84d02c0",
    "2e002f8001000011940009c02e00050000800040c099002f8001000000780005c099000140",
);

/// The same from mDNSResponder 2200.140.11, which also gives the host's own IPv6 address
/// on that network: without its interface it leads nowhere.
const ANSWER_NEWER: &str = concat!(
    "0000840000000001000000070b5f6e65637461726c696e6b045f756470056c6f63616c00000c0001000011940037",
    "346c6274676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d",
    "7a74676d7a7461c00cc02e0010800100001194001615757365722d646174613d54657374206950686f6e65c02e00",
    "21800100001194001400000000c3cb0b546573742d6950686f6e65c01dc09900018001000011940004c0a84d02c0",
    "99001c8001000011940010fe80000000000000f89095fffe950a04c02e002f8001000011940009c02e0005000080",
    "0040c099002f8001000011940008c09900044000000800002905a000001194000c000400080000fa9095950a04",
);

/// When the entry is taken back.
const GOODBYE: &str = concat!(
    "0000840000000001000000000b5f6e65637461726c696e6b045f756470056c6f63616c00000c0001000000000037",
    "346c6274676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d7a74676d",
    "7a74676d7a7461c00c",
);

/// Something else the same daemon says: the name of its address.
const OTHER: &str = concat!(
    "0000840000000001000000010132023737033136380331393207696e2d61646472046172706100000c8001000000",
    "7800130b546573742d6950686f6e65056c6f63616c00c00c002f8001000000780006c00c00020008",
);

fn there() -> Vec<Entry> {
    vec![(ID.to_owned(), Some((vec![(PHONE, 50123)], Some("Test iPhone".to_owned()))))]
}

#[test]
fn an_iphones_answer_is_read() {
    for packet in [ANNOUNCED, ANSWER, ANSWER_NEWER] {
        let heard = read(packet);
        assert_eq!(entries(&heard), there());
        assert!(heard.swarm.is_empty(), "it takes no part in the swarm's turns");
    }
    assert_eq!(entries(&read(GOODBYE)), [(ID.to_owned(), None)]);
    let other = read(OTHER);
    assert!(other.dns_sd.is_empty() && other.swarm.is_empty());
}

/// Bonjour leaves out a host's address when it sent it a moment ago.
#[test]
fn an_answer_without_an_address_is_the_senders() {
    let address = ANSWER.find("c09900018001").expect("the address record");
    let without = ANSWER[..address].replacen("0001000000050b", "0001000000020b", 1);
    assert_eq!(entries(&read(&without)), there());
}

/// PCs and Android phones never set the bit Bonjour sets, and versions before 0.1.6 send
/// everything with a lifetime of 0. They stay members of the swarm, which isn't a goodbye.
#[test]
fn members_of_the_swarm_are_read_as_before() {
    let plain = ["0010", "0021", "0001", "002f"]
        .iter()
        .fold(ANSWER.to_owned(), |hex, kind| hex.replace(&format!("{kind}8001"), &format!("{kind}0001")));
    let old = plain.replace("00000078", "00000000").replace("00001194", "00000000");
    for packet in [plain, old] {
        let heard = read(&packet);
        assert!(heard.dns_sd.is_empty());
        assert_eq!(heard.swarm.keys().collect::<Vec<_>>(), [ID]);
        assert_eq!(heard.swarm[ID].addrs(), [(PHONE, 50123)]);
        assert_eq!(heard.swarm[ID].txt_attribute("user-data"), Some(Some("Test iPhone")));
    }
}

/// Whatever arrives, reading it ends without a panic.
#[test]
fn damaged_packets_are_survived() {
    for packet in [ANNOUNCED, ANSWER, ANSWER_NEWER, GOODBYE] {
        let whole = bytes(packet);
        for i in 0..whole.len() {
            let _ = read_response(&whole[..i], SERVICE, PHONE);
            for bit in [0x01, 0x80, 0xff] {
                let mut damaged = whole.clone();
                damaged[i] ^= bit;
                let _ = read_response(&damaged, SERVICE, PHONE);
            }
        }
    }
}

/// A network with as many iPhones as other devices: the swarm's size, which sets how
/// often each of them asks and answers, is the same with and without them, and so is
/// how long each is kept. (The answers of a round are counted from `Heard::swarm`,
/// which has none of them: see `an_iphones_answer_is_read`.)
#[test]
fn iphones_dont_slow_the_others_down() {
    let start = Instant::now();
    let (tau, phi) = (Duration::from_millis(700), 2.5);
    let lifetime = Duration::from_secs(120);
    // Any peer will do; its addresses say that it's there.
    let peer = read(ANSWER).dns_sd.remove(0).entry.expect("there").0;
    let swarm = |n: usize| Heard {
        swarm: (0..n).map(|i| (format!("pc{i}"), peer.clone())).collect(),
        dns_sd: Vec::new(),
    };
    let phones = |n: usize| Heard {
        swarm: Default::default(),
        dns_sd: (0..n)
            .map(|i| DnsSd { id: format!("phone{i}"), entry: Some((peer.clone(), lifetime)) })
            .collect(),
    };
    let gone_after = |with_phones: bool| {
        let mut known = Known::default();
        known.heard(swarm(40), start, &mut |_, _| {});
        if with_phones {
            known.heard(phones(40), start, &mut |_, _| {});
        }
        assert_eq!(known.swarm_size(), 40);
        (1..600)
            .map(|s| start + Duration::from_secs(s))
            .find(|now| {
                let mut gone = 0;
                known.collect(*now, tau, phi, &mut |id, peer| {
                    gone += usize::from(id.starts_with("pc") && peer.is_expiry());
                });
                gone > 0
            })
            .map(|at| at - start)
    };
    let alone = gone_after(false).expect("silent PCs go");
    assert_eq!(gone_after(true), Some(alone));
}

#[test]
fn an_iphone_is_kept_as_long_as_it_said() {
    let start = Instant::now();
    let mut known = Known::default();
    let mut said = Vec::new();
    known.heard(read(ANSWER), start, &mut |id, peer| said.push((id.to_owned(), peer.is_expiry())));
    assert_eq!(said, [(ID.to_owned(), false)]);
    let at = |secs, known: &mut Known| {
        let mut gone = Vec::new();
        known.collect(start + Duration::from_secs(secs), Duration::from_millis(700), 2.5, &mut |id, peer| {
            gone.push((id.to_owned(), peer.is_expiry()))
        });
        gone
    };
    assert!(at(119, &mut known).is_empty());
    assert_eq!(at(121, &mut known), [(ID.to_owned(), true)]);
    assert!(known.is_empty());

    // Its goodbye ends it at once, and only once.
    let mut said = Vec::new();
    known.heard(read(ANSWER), start, &mut |_, _| {});
    known.heard(read(GOODBYE), start, &mut |id, peer| said.push((id.to_owned(), peer.is_expiry())));
    known.heard(read(GOODBYE), start, &mut |id, peer| said.push((id.to_owned(), peer.is_expiry())));
    assert_eq!(said, [(ID.to_owned(), true)]);
}

/// Anything on the network can announce any number of names.
#[test]
fn made_up_names_take_no_more_than_their_room() {
    let start = Instant::now();
    let peer = read(ANSWER).dns_sd.remove(0).entry.expect("there").0;
    let mut known = Known::default();
    let mut there = std::collections::BTreeSet::new();
    for i in 0..1000 {
        let one = Heard {
            swarm: Default::default(),
            dns_sd: vec![DnsSd { id: format!("made-up{i}"), entry: Some((peer.clone(), Duration::MAX)) }],
        };
        known.heard(one, start + Duration::from_millis(i), &mut |id, peer| {
            if peer.is_expiry() {
                there.remove(id)
            } else {
                there.insert(id.to_owned())
            };
        });
    }
    assert_eq!(there.len(), MAX_DNS_SD);
    assert!(there.contains("made-up999") && !there.contains("made-up0"));
}

/// One record of `name`: its type, its class, for how long it holds, and what it says.
fn record(name: &[&str], kind: u16, class: u16, lifetime: u32, says: &[u8]) -> Vec<u8> {
    let mut record = Vec::new();
    for part in name {
        record.push(part.len() as u8);
        record.extend(part.bytes());
    }
    record.push(0);
    record.extend(kind.to_be_bytes());
    record.extend(class.to_be_bytes());
    record.extend(lifetime.to_be_bytes());
    record.extend((says.len() as u16).to_be_bytes());
    record.extend(says);
    record
}

fn response(records: &[Vec<u8>]) -> Vec<u8> {
    let mut packet = vec![0, 0, 0x84, 0, 0, 0];
    packet.extend((records.len() as u16).to_be_bytes());
    packet.extend([0, 0, 0, 0]);
    packet.extend(records.concat());
    packet
}

/// The Internet's class, and with the bit that only a system's service sets.
const IN: u16 = 1;
const IN_BONJOUR: u16 = 0x8001;

/// Says that `id` is at port 53319 of "h.local".
fn at_h(id: &str, class: u16, lifetime: u32) -> Vec<u8> {
    let target = [0, 0, 0, 0, 0xd0, 0x47, 1, b'h', 5, b'l', b'o', b'c', b'a', b'l', 0];
    record(&[id, "_nectarlink", "_udp", "local"], 33, class, lifetime, &target)
}

/// A packet that announces `names` as Bonjour would, or says goodbye for them.
fn made_up(names: std::ops::Range<u16>, lifetime: u32) -> Vec<u8> {
    response(&names.map(|n| at_h(&format!("n{n}"), IN_BONJOUR, lifetime)).collect::<Vec<_>>())
}

/// An answer that gives only an address that leads nowhere without its interface: the
/// iPhone is where the packet came from.
#[test]
fn an_iphone_that_gives_only_a_link_local_address_is_found() {
    let fe80 = [0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0xf8, 0x90, 0x95, 0xff, 0xfe, 0x95, 0x0a, 0x04];
    let link_local = record(&["h", "local"], 28, IN_BONJOUR, 120, &fe80);
    let answer = response(&[at_h("phone", IN_BONJOUR, 120), link_local]);
    let heard = read_response(&answer, SERVICE, PHONE).expect("a response");
    assert_eq!(entries(&heard), [("phone".into(), Some((vec![(PHONE, 53319)], None)))]);
}

/// One packet can't push many others off the list, whatever it's full of.
#[test]
fn only_a_few_entries_of_one_packet_are_taken() {
    let read = |packet: &[u8]| read_response(packet, SERVICE, PHONE).expect("a response");
    assert_eq!(read(&made_up(0..3, 120)).dns_sd.len(), 3, "a few are all taken");
    let many = read(&made_up(0..24, 120));
    assert_eq!(many.dns_sd.len(), MAX_DNS_SD_PER_PACKET);
    assert!(many.dns_sd.iter().all(|e| e.entry.is_some()) && many.swarm.is_empty());
    assert_eq!(read(&made_up(0..24, 0)).dns_sd.len(), MAX_DNS_SD_PER_PACKET, "goodbyes too");

    // On a full list each new name costs another its place: no more than that many are told.
    let (mut known, now) = (Known::default(), Instant::now());
    for start in (0..MAX_DNS_SD as u16).step_by(8) {
        known.heard(read(&made_up(1000 + start..1008 + start, 120)), now, &mut |_, _| {});
    }
    let mut gone = 0;
    known.heard(many, now, &mut |_, peer| gone += usize::from(peer.is_expiry()));
    assert_eq!(gone, MAX_DNS_SD_PER_PACKET);
}

/// The swarm's own list has an end too: made-up members don't fill the memory, and those who
/// were there first stay.
#[test]
fn the_swarm_has_only_so_many_members() {
    let (mut known, now) = (Known::default(), Instant::now());
    let address = record(&["h", "local"], 1, IN, 120, &[192, 168, 77, 3]);
    let member = |id: &str| {
        let packet = response(&[at_h(id, IN, 120), address.clone()]);
        read_response(&packet, SERVICE, PHONE).expect("a response")
    };
    let mut told = 0;
    known.heard(member("first"), now, &mut |_, _| told += 1);
    for n in 0..MAX_SWARM + 50 {
        known.heard(member(&format!("m{n}")), now, &mut |_, _| told += 1);
    }
    assert_eq!((known.swarm_size(), told), (MAX_SWARM, MAX_SWARM + 51), "a full list hides nobody");
    // The first is still in it: that it's gone is told.
    let mut gone = Vec::new();
    let later = now + Duration::from_secs(60 * 60 * 24);
    known.collect(later, Duration::from_secs(1), 1.0, &mut |id, _| gone.push(id.to_owned()));
    assert_eq!(gone.len(), MAX_SWARM);
    assert!(gone.iter().any(|id| id == "first") && !gone.contains(&format!("m{}", MAX_SWARM + 49)));
}
