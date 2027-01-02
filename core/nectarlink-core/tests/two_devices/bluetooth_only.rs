// SPDX-License-Identifier: MPL-2.0
//! "Bluetooth only" (#1905): two devices that reach each other over Bluetooth and no other way.
//! Both nodes are on one machine, where the direct path always works, so each of these fails as
//! soon as that one is used.

use super::*;
use nectarlink_core::{ConnectionPath, PairedDevice};

/// The one device `dev` is paired with.
fn paired(dev: &TestDevice) -> PairedDevice {
    dev.node.paired_devices().unwrap().remove(0)
}

fn path(dev: &TestDevice) -> Option<ConnectionPath> {
    match paired(dev).link {
        LinkState::Online { path, .. } => Some(path),
        _ => None,
    }
}

/// A PC and a phone, paired and connected on the network, whose apps both keep a Bluetooth link
/// up. The phone also takes a cable.
async fn pair_with_bluetooth() -> (TestDevice, TestDevice) {
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    for dev in [&pc, &phone] {
        dev.node.set_bluetooth_link(true).await;
    }
    for dev in [&pc, &phone] {
        until("both to know of the other's Bluetooth link", || paired(dev).can_be_bluetooth_only).await;
    }
    (pc, phone)
}

/// The phone is in Bluetooth range of the PC from now on: what the PC's app does when a phone
/// wants a link (`bluetooth_link.rs`), until what this returns is dropped.
struct InRange(tokio::task::JoinHandle<()>);

impl Drop for InRange {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl InRange {
    async fn ends(mut self) {
        self.0.abort();
        let _ = (&mut self.0).await;
    }
}

fn in_range(pc: &TestDevice, phone: &TestDevice) -> InRange {
    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = SocketAddr::from(([127, 0, 0, 1], port));
    let node = pc.node.clone();
    InRange(tokio::spawn(async move {
        loop {
            let linked = !node.bluetooth_wanted().is_empty() && node.connect_bluetooth(link).await.is_ok();
            tokio::time::sleep(if linked { Duration::from_secs(3) } else { Duration::from_millis(100) })
                .await;
        }
    }))
}

async fn on_bluetooth(pc: &TestDevice, phone: &TestDevice) {
    for dev in [pc, phone] {
        eventually("the session over Bluetooth", || path(dev) == Some(ConnectionPath::Bluetooth)).await;
    }
}

async fn on_the_network(pc: &TestDevice, phone: &TestDevice) {
    for dev in [pc, phone] {
        eventually("the session on the network", || path(dev) == Some(ConnectionPath::Lan)).await;
    }
}

fn drain(dev: &mut TestDevice) -> Vec<NodeEvent> {
    std::iter::from_fn(|| dev.events.try_recv().ok()).collect()
}

/// Neither device showed the other one connected, but over Bluetooth, since the last look.
fn never_elsewhere(devices: [&mut TestDevice; 2]) {
    for dev in devices {
        for event in drain(dev) {
            if let NodeEvent::LinkChanged { link: LinkState::Online { path, .. }, .. } = event {
                assert_eq!(path, ConnectionPath::Bluetooth, "{}", dev.name);
            }
        }
    }
}

/// On, the session on the network ends, and neither device gets one there again, whoever dials
/// and whichever of them has the switch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_network_is_refused_from_either_side() {
    for on_phone in [true, false] {
        let (mut pc, mut phone) = pair_with_bluetooth().await;
        let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
        let (only, other) = if on_phone { (&phone, pc_id) } else { (&pc, phone_id) };
        only.node.set_bluetooth_only(other, true).unwrap();
        assert!(paired(only).bluetooth_only && only.node.any_bluetooth_only());
        for dev in [&pc, &phone] {
            eventually("the session to end", || path(dev).is_none()).await;
        }
        drain(&mut pc);
        drain(&mut phone);

        // Both look for each other again, and the other one hears why it's refused.
        pc.node.dial_now().await;
        phone.node.dial_now().await;
        let refused = if on_phone { &pc } else { &phone };
        eventually("the other one to hear why", || paired(refused).bluetooth_only_there).await;
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(path(&pc).is_none() && path(&phone).is_none(), "on the phone: {on_phone}");
        never_elsewhere([&mut pc, &mut phone]);

        // It never got to where it could take it over, so turning it off here is all it takes.
        let (only, other, refused) = if on_phone { (&phone, pc_id, &pc) } else { (&pc, phone_id, &phone) };
        assert!(!paired(refused).bluetooth_only);
        only.node.set_bluetooth_only(other, false).unwrap();
        on_the_network(&pc, &phone).await;
        for dev in [&pc, &phone] {
            eventually("no trace of it", || {
                let other = paired(dev);
                !other.bluetooth_only && !other.bluetooth_only_there
            })
            .await;
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// Over Bluetooth the other device takes it over. The session stays there, where it would move
/// to the network at once otherwise, and either device can end it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn both_stay_on_bluetooth_until_either_ends_it() {
    for (on_phone, off_phone) in [(true, false), (false, true), (true, true)] {
        let (mut pc, mut phone) = pair_with_bluetooth().await;
        let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
        let set = |pc: &TestDevice, phone: &TestDevice, at_phone: bool, on: bool| {
            if at_phone {
                phone.node.set_bluetooth_only(pc_id, on).unwrap();
            } else {
                pc.node.set_bluetooth_only(phone_id, on).unwrap();
            }
        };
        set(&pc, &phone, on_phone, true);
        for dev in [&pc, &phone] {
            eventually("the session to end", || path(dev).is_none()).await;
        }
        drain(&mut pc);
        drain(&mut phone);
        let _in_range = in_range(&pc, &phone);
        on_bluetooth(&pc, &phone).await;
        for dev in [&pc, &phone] {
            eventually("both to have it on", || paired(dev).bluetooth_only).await;
        }
        // A network that comes up or changes is no reason to go there.
        pc.node.network_changed().await;
        phone.node.network_changed().await;
        tokio::time::sleep(Duration::from_secs(4)).await;
        never_elsewhere([&mut pc, &mut phone]);
        on_bluetooth(&pc, &phone).await;
        with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("a ring is light");
        let listed = with_timeout("list storage", pc.node.storage_list(phone_id, "")).await;
        assert!(listed.is_err(), "what Bluetooth doesn't carry still isn't");

        set(&pc, &phone, off_phone, false);
        on_the_network(&pc, &phone).await;
        for dev in [&pc, &phone] {
            eventually("both to have it off", || !paired(dev).bluetooth_only).await;
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// A cable carries no session either, opened by the PC or already in as the switch goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cable_is_refused_too() {
    let (mut pc, mut phone) = pair_with_bluetooth().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert_eq!(usb_tunnel_from_adb(&pc, &phone).await, phone_id);
    until("the session on the cable", || path(&pc) == Some(ConnectionPath::Usb)).await;

    phone.node.set_bluetooth_only(pc_id, true).unwrap();
    for dev in [&pc, &phone] {
        eventually("the session to end", || path(dev).is_none()).await;
    }
    drain(&mut pc);
    drain(&mut phone);
    // The PC doesn't know yet, and opens its tunnel again. The phone leaves it unused.
    let port = phone.node.usb_port().expect("the phone's USB listener");
    let tunnel = SocketAddr::from(([127, 0, 0, 1], port));
    let _ = with_timeout("open the tunnel", pc.node.connect_usb_tunnel(tunnel, None)).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    never_elsewhere([&mut pc, &mut phone]);

    // And a PC that knows opens none.
    pc.node.set_bluetooth_only(phone_id, true).unwrap();
    let refused = with_timeout("open the tunnel", pc.node.connect_usb_tunnel(tunnel, None)).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");

    // The cable that carries nothing doesn't keep the Bluetooth link away.
    let _in_range = in_range(&pc, &phone);
    on_bluetooth(&pc, &phone).await;
    never_elsewhere([&mut pc, &mut phone]);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// It's kept across a restart: the first dial of a new start goes nowhere but over Bluetooth.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_outlives_a_restart() {
    let (pc, phone) = pair_with_bluetooth().await;
    let phone_id = phone.node.device_id();
    pc.node.set_bluetooth_only(phone_id, true).unwrap();
    let first = in_range(&pc, &phone);
    on_bluetooth(&pc, &phone).await;
    eventually("the phone to take it over", || paired(&phone).bluetooth_only).await;
    first.ends().await;
    let TestDevice { node, dir, .. } = pc;
    node.shutdown().await;
    drop(node);
    let mut pc = start_usb_device_in(dir, "Desktop", DeviceKind::Desktop, None, &[]).await;
    let mut phone = phone;
    eventually("the phone to see it gone", || path(&phone).is_none()).await;
    drain(&mut phone);
    assert!(paired(&pc).bluetooth_only && pc.node.any_bluetooth_only());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(path(&pc).is_none(), "not on the network");
    let _in_range = in_range(&pc, &phone);
    on_bluetooth(&pc, &phone).await;
    never_elsewhere([&mut pc, &mut phone]);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Bluetooth carries no pairing, so pairing the two again goes over the network, and ends it on
/// both: the phone that scans and the PC that shows the code may each have it on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairing_again_ends_it() {
    for on_phone in [true, false] {
        let (mut pc, mut phone) = pair_with_bluetooth().await;
        let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
        let (only, other) = if on_phone { (&phone, pc_id) } else { (&pc, phone_id) };
        only.node.set_bluetooth_only(other, true).unwrap();
        for dev in [&pc, &phone] {
            eventually("the session to end", || path(dev).is_none()).await;
        }
        drain(&mut pc);
        drain(&mut phone);
        pair_qr(&mut pc, &mut phone).await;
        on_the_network(&pc, &phone).await;
        assert!(!paired(&pc).bluetooth_only && !paired(&phone).bluetooth_only);
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// It can only be turned on where it can work: both apps keep a Bluetooth link up (an older
/// version, a Mac and an iPhone never say so), they're a phone and a PC, and this device
/// doesn't want only the cable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn it_needs_a_bluetooth_link_on_both_sides() {
    let (pc, phone) = pair_with_bluetooth().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let refused = |dev: &TestDevice, peer| {
        assert!(!paired(dev).can_be_bluetooth_only);
        matches!(dev.node.set_bluetooth_only(peer, true), Err(Error::Unsupported))
    };
    phone.node.set_bluetooth_link(false).await;
    assert!(refused(&phone, pc_id));
    until("the PC to hear of it", || !paired(&pc).can_be_bluetooth_only).await;
    assert!(refused(&pc, phone_id));
    phone.node.set_bluetooth_link(true).await;
    until("the PC to hear of it", || paired(&pc).can_be_bluetooth_only).await;

    phone.node.set_usb_only(true);
    assert!(refused(&phone, pc_id));
    pc.node.shutdown().await;
    phone.node.shutdown().await;

    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &["link.bluetooth"]).await;
    let mut laptop = start_usb_device("Laptop", DeviceKind::Laptop, None, &["link.bluetooth"]).await;
    pair_qr(&mut pc, &mut laptop).await;
    assert!(refused(&pc, laptop.node.device_id()), "two PCs have no such link");
    pc.node.shutdown().await;
    laptop.node.shutdown().await;
}
