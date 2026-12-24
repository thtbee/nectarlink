// SPDX-License-Identifier: MPL-2.0
//! A woken iPhone that only comes by for what waits, without a session.

use super::*;
use crate::doorbell::{Doorbell, LEN, NoBluetooth, Wants, hello, next_counter};

const IPHONE: DeviceId = DeviceId([0x3f; 32]);
const KEY: [u8; 32] = [6; 32];

#[derive(Default)]
struct Bluetooth(Mutex<usize>);

impl Doorbell for Bluetooth {
    fn show(&self, _: DeviceId) -> Result<(), NoBluetooth> {
        Ok(())
    }

    fn ring(&self, _: DeviceId, _: [u8; LEN]) -> bool {
        *lock(&self.0) += 1;
        true
    }

    fn forget(&self, _: DeviceId) {}
}

/// A PC whose iPhone has a doorbell, and is away.
async fn start_pc(dir: &tempfile::TempDir) -> (Node, Arc<Bluetooth>) {
    let info = |kind, os: &str| DeviceInfo {
        name: "Test".into(),
        kind,
        os: os.into(),
        os_ver: "1".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config =
        NodeConfig::new(dir.path().to_path_buf(), info(DeviceKind::Desktop, "windows"), "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    let store = &node.shared.store;
    store.upsert_peer(&IPHONE, &info(DeviceKind::Phone, "ios"), 1).unwrap();
    store.record_left(&IPHONE, crate::now_unix()).unwrap();
    store.offer_doorbell_key(&IPHONE, &KEY).unwrap();
    let bluetooth = Arc::new(Bluetooth::default());
    node.set_doorbell(bluetooth.clone());
    assert_eq!(node.doorbell_hello(&hello(&KEY, next_counter(0))), Some(IPHONE));
    (node, bluetooth)
}

#[tokio::test]
async fn a_visit_ends_the_wait_and_says_what_the_user_wants() {
    let dir = tempfile::tempdir().unwrap();
    let (node, bluetooth) = start_pc(&dir).await;
    let shared = node.shared.clone();
    assert_eq!(shared.doorbell_wants(&IPHONE), Wants::default());
    node.set_device_toggle(IPHONE, crate::unlock::TOGGLE, true).unwrap();
    let wants = Wants { ring: true, unlock: false };
    let comes = async {
        while *lock(&bluetooth.0) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(shared.doorbell_wants(&IPHONE), wants);
        shared.visited(&IPHONE);
    };
    let (woken, ()) = tokio::join!(node.ring_doorbell(IPHONE, wants, Duration::from_secs(20)), comes);
    woken.unwrap();
    assert!(node.is_asleep(&IPHONE), "a visit is no session");

    // A wish nobody came for is gone when its time is up.
    tokio::time::sleep(Duration::from_millis(2100)).await;
    let unlock = Wants { ring: false, unlock: true };
    let late = node.ring_doorbell(IPHONE, unlock, Duration::from_millis(50)).await;
    assert!(matches!(late, Err(Error::Timeout)), "{late:?}");
    assert_eq!(shared.doorbell_wants(&IPHONE), Wants::default());
    node.shutdown().await;
}

/// Bluetooth had taken the ring, and then didn't send it: nobody waits for an
/// iPhone that never heard anything, and the next try rings at once.
#[tokio::test]
async fn a_ring_that_didnt_go_out_ends_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (node, bluetooth) = start_pc(&dir).await;
    let shared = node.shared.clone();
    node.set_device_toggle(IPHONE, crate::unlock::TOGGLE, true).unwrap();
    let (pc, rings) = (&node, &bluetooth.0);
    let rung = || *lock(rings);
    let fails = |before: usize| async move {
        while *lock(rings) == before {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        pc.doorbell_missed(&IPHONE);
    };
    let started = std::time::Instant::now();
    for wants in [Wants { ring: true, unlock: false }, Wants { ring: false, unlock: true }] {
        let wake = node.ring_doorbell(IPHONE, wants, Duration::from_secs(20));
        let (woken, ()) = tokio::join!(wake, fails(rung()));
        assert!(matches!(woken, Err(Error::Offline)), "{woken:?}");
        assert_eq!(shared.doorbell_wants(&IPHONE), Wants::default());
    }

    // The same at a Linux lock screen, for an iPhone that isn't expected back.
    shared.store.record_left(&IPHONE, 1).unwrap();
    assert!(!node.is_asleep(&IPHONE));
    let challenge = nectarlink_protocol::LinuxUnlockChallenge {
        pc: node.device_id(),
        phone: IPHONE,
        uid: 1000,
        nonce: [4; 32],
    };
    let sign = node.linux_unlock_sign_when_awake(challenge);
    let (signed, ()) = tokio::join!(sign, fails(rung()));
    assert!(matches!(signed, Err(Error::Offline)), "{signed:?}");
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    node.shutdown().await;
}

/// The iPhone isn't asked to unlock a PC that would refuse it.
#[tokio::test]
async fn nobody_is_rung_for_an_unlock_thats_switched_off() {
    let dir = tempfile::tempdir().unwrap();
    let (node, bluetooth) = start_pc(&dir).await;
    let wake = |unlock| node.ring_doorbell(IPHONE, Wants { ring: false, unlock }, Duration::from_millis(50));
    let off = wake(true).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    node.set_device_toggle(IPHONE, crate::unlock::TOGGLE, true).unwrap();
    node.set_reconnect(IPHONE, false).unwrap();
    let stopped = wake(true).await;
    assert!(matches!(stopped, Err(Error::Denied)), "{stopped:?}");
    assert_eq!(*lock(&bluetooth.0), 0);
    // Finding it still works, and so does unlocking once both are on.
    assert!(matches!(wake(false).await, Err(Error::Timeout)));
    node.set_reconnect(IPHONE, true).unwrap();
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert!(matches!(wake(true).await, Err(Error::Timeout)));
    assert_eq!(*lock(&bluetooth.0), 2);
    node.shutdown().await;
}

#[tokio::test]
async fn keys_and_counters_stay_apart_and_go_with_the_pairing() {
    let dir = tempfile::tempdir().unwrap();
    let (node, _) = start_pc(&dir).await;
    let store = &node.shared.store;
    let (key, first) = store.next_ring(&IPHONE).unwrap().unwrap();
    let (_, second) = store.next_ring(&IPHONE).unwrap().unwrap();
    assert!(key == KEY && second > first);
    assert_eq!(store.next_ring(&DeviceId([1; 32])).unwrap(), None);
    store.offer_doorbell_key(&DeviceId([1; 32]), &KEY).unwrap();
    assert!(!store.remove_peer(&DeviceId([1; 32])).unwrap_or(false));

    store.owe_doorbell_end(&IPHONE, true).unwrap();
    assert!(store.owes_doorbell_end(&IPHONE).unwrap());
    assert_eq!(store.doorbell_key(&IPHONE).unwrap(), Some(KEY));
    store.remove_peer(&IPHONE).unwrap();
    assert_eq!(store.doorbell_key(&IPHONE).unwrap(), None);
    assert!(!store.owes_doorbell_end(&IPHONE).unwrap());
    node.shutdown().await;
}
