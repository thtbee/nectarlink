// SPDX-License-Identifier: MPL-2.0
//! Giving a device one Wi-Fi network (docs/protocol/wifi.md, #1781).

use nectarlink_core::{
    WIFI_JOIN, WIFI_SHARE_TOGGLE, WifiNetwork, WifiOfferId, WifiOffered, WifiOutcome, WifiSecurity,
    WifiShareEnd,
};

use super::*;

const NAME: &str = "Zanzibar Lumen";
const PASSWORD: &str = "marked horse battery";

fn network(security: WifiSecurity) -> WifiNetwork {
    let key = security.has_key().then(|| PASSWORD.to_owned().into());
    WifiNetwork::new(NAME.into(), security, false, key).unwrap()
}

/// Offers a WPA2 network and gives its ID.
async fn offer(from: &TestDevice, to: DeviceId) -> Result<WifiOfferId, Error> {
    offer_kind(from, to, WifiSecurity::Psk).await
}

async fn offer_kind(from: &TestDevice, to: DeviceId, security: WifiSecurity) -> Result<WifiOfferId, Error> {
    let id = WifiOfferId::new();
    with_timeout("offer", from.node.wifi_offer(to, id, network(security))).await.map(|()| id)
}

fn answered(outcome: WifiOutcome, given: bool) -> WifiShareEnd {
    WifiShareEnd::Answered { outcome, given }
}

async fn pair() -> (TestDevice, TestDevice) {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[WIFI_JOIN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[WIFI_JOIN]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // What each offers may still be on its way.
    eventually("both can share", || {
        [(&pc, phone_id), (&phone, pc_id)].iter().all(|(dev, peer)| {
            dev.node.capabilities(*peer).unwrap().state("device.wifi_share") == Some(FeatureState::Available)
        })
    })
    .await;
    (pc, phone)
}

async fn offered(dev: &mut TestDevice) -> WifiOffered {
    wait_for(dev, "an offer", |e| match e {
        NodeEvent::WifiOffered { offer, .. } => Some(offer.clone()),
        _ => None,
    })
    .await
}

async fn ended(dev: &mut TestDevice, id: WifiOfferId) -> WifiShareEnd {
    wait_for(dev, "the end of its offer", |e| match e {
        NodeEvent::WifiShareEnded { offer, end, .. } if *offer == id => Some(*end),
        _ => None,
    })
    .await
}

async fn offer_gone(dev: &mut TestDevice, id: WifiOfferId) {
    wait_for(dev, "the offer to go", |e| match e {
        NodeEvent::WifiOfferEnded { offer, .. } if *offer == id => Some(()),
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_network_goes_either_way_once_both_users_agree() {
    let (mut pc, mut phone) = pair().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    for security in [WifiSecurity::Psk, WifiSecurity::Sae, WifiSecurity::Open, WifiSecurity::Owe] {
        let id = offer_kind(&pc, phone_id, security).await.unwrap();
        let shown = offered(&mut phone).await;
        assert_eq!((shown.id, shown.ssid.as_slice(), shown.security), (id, NAME.as_bytes(), security));
        let got = with_timeout("accept", phone.node.wifi_accept(pc_id, id)).await.unwrap();
        assert_eq!(got, network(security));
        assert!(matches!(phone.node.wifi_accept(pc_id, id).await, Err(Error::NotFound)), "only once");
        phone.node.wifi_finish(pc_id, id, WifiOutcome::Saved).await;
        assert_eq!(ended(&mut pc, id).await, answered(WifiOutcome::Saved, true));
    }
    let id = offer(&phone, pc_id).await.unwrap();
    assert_eq!(offered(&mut pc).await.id, id);
    pc.node.wifi_finish(phone_id, id, WifiOutcome::Declined).await;
    assert_eq!(ended(&mut phone, id).await, answered(WifiOutcome::Declined, false));
    assert!(matches!(pc.node.wifi_accept(phone_id, id).await, Err(Error::NotFound)), "declined for good");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_taken_back_or_cut_off_gives_no_password() {
    let (mut pc, mut phone) = pair().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    assert!(matches!(offer(&pc, phone_id).await, Err(Error::Busy)));
    assert!(matches!(offer(&phone, pc_id).await, Err(Error::Busy)));
    assert!(!pc.node.wifi_cancel(phone_id, id).await, "the password stayed here");
    offer_gone(&mut phone, id).await;
    assert!(matches!(phone.node.wifi_accept(pc_id, id).await, Err(Error::NotFound)));

    // The connection goes: so does the offer, on both sides, and nothing is sent later.
    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    phone.node.set_reconnect(pc_id, false).unwrap();
    offer_gone(&mut phone, id).await;
    assert_eq!(ended(&mut pc, id).await, WifiShareEnd::Closed);
    let away = offer(&pc, phone_id).await;
    assert!(matches!(away, Err(Error::Offline)), "{away:?}");
    assert!(pc.node.send_queue(None).unwrap().is_empty(), "nothing waits for it");
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    assert!(matches!(phone.node.wifi_accept(pc_id, id).await, Err(Error::NotFound)));

    // Cut off after the password went: what became of it isn't known.
    let id = offer(&pc, phone_id).await.unwrap();
    assert_eq!(offered(&mut phone).await.id, id, "none came of the one while it was away");
    phone.node.wifi_accept(pc_id, id).await.unwrap();
    phone.node.set_reconnect(pc_id, false).unwrap();
    assert_eq!(ended(&mut pc, id).await, WifiShareEnd::Unheard);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switch_on_either_side_ends_and_refuses_it() {
    let (mut pc, mut phone) = pair().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    phone.node.set_device_toggle(pc_id, WIFI_SHARE_TOGGLE, false).unwrap();
    offer_gone(&mut phone, id).await;
    assert_eq!(ended(&mut pc, id).await, answered(WifiOutcome::Declined, false));
    assert!(matches!(phone.node.wifi_accept(pc_id, id).await, Err(Error::Denied)));
    let off = offer(&pc, phone_id).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    let off = offer(&phone, pc_id).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    phone.node.set_device_toggle(pc_id, WIFI_SHARE_TOGGLE, true).unwrap();

    // Turned off by the one that offered: the other can't fetch it any more.
    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    pc.node.set_device_toggle(phone_id, WIFI_SHARE_TOGGLE, false).unwrap();
    assert_eq!(ended(&mut pc, id).await, WifiShareEnd::Closed);
    offer_gone(&mut phone, id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_cant_show_it_and_the_same_kind_of_device_get_none() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[WIFI_JOIN]).await;
    let mut old = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut old).await;
    let old_id = old.node.device_id();
    let refused = offer(&pc, old_id).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    // What an app too old for it shows: an update, not a switch it doesn't have.
    let state = pc.node.capabilities(old_id).unwrap().state("device.wifi_share");
    let update = Upgrade {
        action: UpgradeAction::UpdateApp(nectarlink_core::features::Role::Phone),
        effort: Effort::Minutes(2),
    };
    assert_eq!(state, Some(FeatureState::Locked { upgrade: update }));

    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &[WIFI_JOIN]).await;
    pair_qr(&mut pc, &mut laptop).await;
    let laptop_id = laptop.node.device_id();
    let refused = offer(&pc, laptop_id).await;
    assert!(refused.is_err(), "between a PC and a phone only: {refused:?}");
}

/// What the sender hears has two parts: what the other device says, and whether it has the
/// password, which this side knows by itself.
#[tokio::test(flavor = "multi_thread")]
async fn the_sender_hears_whether_the_password_left() {
    let (mut pc, mut phone) = pair().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    phone.node.wifi_accept(pc_id, id).await.unwrap();
    phone.node.wifi_finish(pc_id, id, WifiOutcome::Declined).await;
    assert_eq!(ended(&mut pc, id).await, answered(WifiOutcome::Declined, true));

    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    phone.node.wifi_accept(pc_id, id).await.unwrap();
    assert!(pc.node.wifi_cancel(phone_id, id).await, "too late to keep it here");
}

/// An ID stands for the network its user was asked about: another one under it isn't shown,
/// and nothing can be fetched with it.
#[tokio::test(flavor = "multi_thread")]
async fn an_offers_id_works_once() {
    let (mut pc, phone) = pair().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let id = offer(&phone, pc_id).await.unwrap();
    offered(&mut pc).await;
    phone.node.wifi_cancel(pc_id, id).await;
    offer_gone(&mut pc, id).await;
    let other =
        WifiNetwork::new(b"Other".to_vec(), WifiSecurity::Psk, false, Some(PASSWORD.to_owned().into()));
    let again = phone.node.wifi_offer(pc_id, id, other.unwrap()).await;
    assert!(matches!(again, Err(Error::Busy)), "{again:?}");
    assert!(matches!(pc.node.wifi_accept(phone_id, id).await, Err(Error::NotFound)));
}

/// One whole exchange, for [`nothing_of_a_network_is_logged_or_kept`] to look through.
#[tokio::test(flavor = "multi_thread")]
async fn an_exchange_leaves_nothing_in_the_data_folders() {
    let (mut pc, mut phone) = pair().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let id = offer(&pc, phone_id).await.unwrap();
    offered(&mut phone).await;
    phone.node.wifi_accept(pc_id, id).await.unwrap();
    phone.node.wifi_finish(pc_id, id, WifiOutcome::Saved).await;
    ended(&mut pc, id).await;
    for dev in [pc, phone] {
        dev.node.shutdown().await;
        let mut folders = vec![dev.dir.path().to_owned()];
        let mut read = 0;
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                if entry.path().is_dir() {
                    folders.push(entry.path());
                } else if let Ok(bytes) = std::fs::read(entry.path()) {
                    read += 1;
                    for secret in [NAME, PASSWORD] {
                        let there = bytes.windows(secret.len()).any(|w| w == secret.as_bytes());
                        assert!(!there, "{} holds it", entry.path().display());
                    }
                }
            }
        }
        assert!(read > 0, "looked at no file");
    }
}

/// Runs that exchange in a process of its own with the most talkative log there is, and
/// looks for the name and the password in all it wrote, as text and as bytes.
#[test]
fn nothing_of_a_network_is_logged_or_kept() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["wifi::an_exchange_leaves_nothing_in_the_data_folders", "--exact", "--nocapture"])
        .env("RUST_LOG", "nectarlink_core=trace,nectarlink_protocol=trace")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
    assert!(out.status.success(), "{log}");
    assert!(log.contains("offered a Wi-Fi network"), "the log wasn't on: {log}");
    for secret in [NAME, PASSWORD] {
        let bytes = format!("{:?}", secret.as_bytes());
        assert!(!log.contains(secret) && !log.contains(bytes.trim_matches(['[', ']'])), "the log has it");
    }
}
