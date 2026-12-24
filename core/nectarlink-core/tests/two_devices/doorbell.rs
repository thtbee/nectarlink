// SPDX-License-Identifier: MPL-2.0
//! The doorbell between a PC and a pretend iPhone: the Bluetooth is a list of
//! what was rung, the rest is real.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use nectarlink_core::doorbell::{Doorbell, LEN, NoBluetooth, Wants, check_ring, hello, next_counter};
use nectarlink_protocol::{LinuxUnlockChallenge, capabilities};

use super::*;

/// The PC's Bluetooth.
#[derive(Default)]
pub(super) struct Bluetooth {
    shown: Mutex<Vec<DeviceId>>,
    rings: Mutex<Vec<[u8; LEN]>>,
    unheard: AtomicUsize,
    forgotten: Mutex<Vec<DeviceId>>,
    in_reach: AtomicBool,
    off: AtomicBool,
    /// Takes its time to start.
    slow: AtomicBool,
}

impl Doorbell for Bluetooth {
    fn show(&self, phone: DeviceId) -> Result<(), NoBluetooth> {
        if self.off.load(Ordering::SeqCst) {
            return Err(NoBluetooth::Off);
        }
        self.shown.lock().unwrap().push(phone);
        if self.slow.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(2));
        }
        Ok(())
    }

    fn ring(&self, _phone: DeviceId, ring: [u8; LEN]) -> bool {
        let reached = self.in_reach.load(Ordering::SeqCst);
        if reached {
            self.rings.lock().unwrap().push(ring);
        } else {
            self.unheard.fetch_add(1, Ordering::SeqCst);
        }
        reached
    }

    fn forget(&self, phone: DeviceId) {
        self.forgotten.lock().unwrap().push(phone);
    }
}

impl Bluetooth {
    pub(super) fn rings(&self) -> Vec<[u8; LEN]> {
        self.rings.lock().unwrap().clone()
    }

    pub(super) fn reaches(&self, yes: bool) {
        self.in_reach.store(yes, Ordering::SeqCst);
    }
}

pub(super) async fn paired() -> (TestDevice, TestDevice, Arc<Bluetooth>, DeviceId, DeviceId) {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    pc.node.update_power(PowerLevel::NotApplicable, vec![capabilities::DOORBELL.to_owned()]).await;
    let mut phone = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut pc, &mut phone).await;
    let bluetooth = Arc::new(Bluetooth::default());
    pc.node.set_doorbell(bluetooth.clone());
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    (pc, phone, bluetooth, pc_id, phone_id)
}

/// Sets the doorbell up as the iPhone's app does, and returns its key.
pub(super) async fn set_up(pc: &TestDevice, phone: &TestDevice, bluetooth: &Bluetooth) -> [u8; 32] {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // The iPhone can be connected a moment after the PC says so.
    eventually("the iPhone connected", || phone.node.session_epoch(&pc_id).is_some()).await;
    let key = with_timeout("a key", phone.node.doorbell_setup(pc_id)).await.unwrap();
    bluetooth.reaches(true);
    assert_eq!(pc.node.doorbell_hello(&hello(&key, next_counter(0))), Some(phone_id));
    key
}

pub(super) async fn sleeps(pc: &TestDevice, phone: &TestDevice) {
    phone.node.suspend(Duration::from_secs(4)).await;
    let id = phone.node.device_id();
    eventually("the iPhone asleep", || pc.node.is_asleep(&id)).await;
}

async fn doorbell_word(dev: &mut TestDevice, peer: DeviceId) -> bool {
    wait_for(dev, "word of the doorbell", |e| match e {
        NodeEvent::DoorbellChanged { device, set } if *device == peer => Some(*set),
        _ => None,
    })
    .await
}

/// The key counts once the iPhone was heard over Bluetooth, and no hello counts
/// twice.
#[tokio::test(flavor = "multi_thread")]
async fn it_is_set_up_when_the_iphone_was_heard() {
    let (mut pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    let first = with_timeout("a key", phone.node.doorbell_setup(pc_id)).await.unwrap();
    assert_eq!(*bluetooth.shown.lock().unwrap(), [phone_id], "it can be found now");
    assert!(!pc.node.doorbell_is_set(&phone_id));
    assert_eq!(pc.node.doorbell_hello(&hello(&[1; 32], 5)), None, "someone else's");
    assert_eq!(pc.node.doorbell_hello(b"x"), None);
    assert_eq!(pc.node.doorbell_hello(&hello(&first, 5)), Some(phone_id));
    assert!(pc.node.doorbell_is_set(&phone_id));
    assert!(doorbell_word(&mut pc, phone_id).await);
    assert_eq!(pc.node.doorbell_hello(&hello(&first, 5)), None, "heard before");
    assert_eq!(pc.node.doorbell_hello(&hello(&first, 6)), Some(phone_id));

    // Setting it up again doesn't break the first before the second is heard.
    let second = with_timeout("a key", phone.node.doorbell_setup(pc_id)).await.unwrap();
    assert_ne!(first, second);
    assert_eq!(pc.node.doorbell_hello(&hello(&first, 7)), Some(phone_id));
    assert_eq!(pc.node.doorbell_hello(&hello(&second, 1)), Some(phone_id));
    assert_eq!(pc.node.doorbell_hello(&hello(&first, 8)), None, "the old key is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_without_bluetooth_says_so() {
    let (pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    bluetooth.off.store(true, Ordering::SeqCst);
    let off = with_timeout("an answer", phone.node.doorbell_setup(pc_id)).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    assert!(!pc.node.doorbell_is_set(&phone_id));

    let mut bare = device("Bare", DeviceKind::Desktop).await;
    let mut other = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut bare, &mut other).await;
    let none = with_timeout("an answer", other.node.doorbell_setup(bare.node.device_id())).await;
    assert!(matches!(none, Err(Error::Unsupported)), "{none:?}");
}

/// Each one takes a thread of the PC until its Bluetooth answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_setups_takes_only_so_much() {
    let (_pc, phone, bluetooth, pc_id, _) = paired().await;
    eventually("the iPhone connected", || phone.node.session_epoch(&pc_id).is_some()).await;
    bluetooth.slow.store(true, Ordering::SeqCst);
    let asked: Vec<_> = (0..60)
        .map(|_| {
            let node = phone.node.clone();
            tokio::spawn(async move { node.doorbell_setup(pc_id).await.is_ok() })
        })
        .collect();
    let mut given = 0;
    for one in asked {
        given += usize::from(with_timeout("an answer", one).await.unwrap());
    }
    assert!((1..=32).contains(&given), "{given}");
    assert_eq!(bluetooth.shown.lock().unwrap().len(), given);
}

/// While it's set up, the iPhone gets a ring for its hello and knows by it that
/// it chose the right PC. Lost, it's there again for the next hello.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_doorbell_proves_which_pc_it_is() {
    let (pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    eventually("the iPhone connected", || phone.node.session_epoch(&pc_id).is_some()).await;
    let key = with_timeout("a key", phone.node.doorbell_setup(pc_id)).await.unwrap();
    bluetooth.reaches(true);
    let mut last = 0;
    for hellos in 1..=3 {
        assert_eq!(pc.node.doorbell_hello(&hello(&key, hellos)), Some(phone_id));
        pc.node.doorbell_ready(&phone_id);
        let rings = bluetooth.rings();
        assert_eq!(rings.len() as u64, hellos, "with the app open, and nothing waiting");
        last = check_ring(&key, last, rings.last().unwrap()).expect("this PC's, and newer than the last");
    }
    // Someone with the same service has no such key.
    let other = with_timeout("a key", phone.node.doorbell_setup(pc_id)).await.unwrap();
    assert_eq!(check_ring(&other, 0, bluetooth.rings().last().unwrap()), None);
}

/// Something sent to a sleeping iPhone rings it at once, with nothing in the
/// ring but a counter the iPhone can check. With the app open nothing rings.
#[tokio::test(flavor = "multi_thread")]
async fn what_waits_for_a_sleeping_iphone_rings_it() {
    let (pc, phone, bluetooth, _, phone_id) = paired().await;
    let key = set_up(&pc, &phone, &bluetooth).await;
    pc.node.open_link(phone_id, "https://nectarlink.org/a".into()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(bluetooth.rings().is_empty(), "it's here");

    // The half minute after it was here is for the first ring to wait, so a new
    // hello stands for Bluetooth that came back.
    sleeps(&pc, &phone).await;
    pc.node.open_link(phone_id, "https://nectarlink.org/b".into()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(bluetooth.rings().is_empty(), "it was here a moment ago");
    pc.node.doorbell_hello(&hello(&key, next_counter(0) + 1)).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(bluetooth.rings().is_empty(), "the app can't reach it yet");
    pc.node.doorbell_ready(&phone_id);
    eventually("a ring", || bluetooth.rings().len() == 1).await;
    let ring = bluetooth.rings()[0];
    let counter = check_ring(&key, 0, &ring).expect("this PC's ring");
    assert_eq!(check_ring(&key, counter, &ring), None, "heard before");

    // More of the same doesn't ring again and again.
    for n in 0..5 {
        pc.node.open_link(phone_id, format!("https://nectarlink.org/{n}")).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(bluetooth.rings().len(), 1);
}

/// Closed right after it was set up: it was here a moment ago, so nothing rings yet.
#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_that_leaves_right_after_its_setup_isnt_rung_at_once() {
    let (pc, phone, bluetooth, _, phone_id) = paired().await;
    // Until its connection has nothing new to tell.
    tokio::time::sleep(Duration::from_secs(1)).await;
    set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    pc.node.open_link(phone_id, "https://nectarlink.org".into()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(bluetooth.rings().is_empty());
}

/// The user's own wish rings at once, and is done when the iPhone is there.
#[tokio::test(flavor = "multi_thread")]
async fn waking_waits_until_it_is_there() {
    let (pc, phone, bluetooth, _, phone_id) = paired().await;
    let wake = |within| pc.node.ring_doorbell(phone_id, Wants::default(), within);
    let key = {
        sleeps(&pc, &phone).await;
        assert!(matches!(wake(WAIT).await, Err(Error::Unsupported)), "not set up");
        phone.node.resume().await;
        eventually("the iPhone back", || pc.node.session_epoch(&phone_id).is_some()).await;
        set_up(&pc, &phone, &bluetooth).await
    };
    wake(WAIT).await.expect("it's here already");
    assert!(bluetooth.rings().is_empty());

    sleeps(&pc, &phone).await;
    bluetooth.reaches(false);
    assert!(matches!(wake(WAIT).await, Err(Error::Offline)), "out of reach");
    bluetooth.reaches(true);
    assert!(matches!(wake(Duration::from_millis(300)).await, Err(Error::Timeout)), "nobody came");
    assert_eq!(bluetooth.rings().len(), 1);
    // Pressed twice, it rings once.
    assert!(matches!(wake(Duration::from_millis(300)).await, Err(Error::Timeout)));
    assert_eq!(bluetooth.rings().len(), 1);

    tokio::time::sleep(Duration::from_millis(2100)).await;
    let opens = async {
        let rung = || bluetooth.rings().last().and_then(|ring| check_ring(&key, 0, ring));
        eventually("a second ring", || bluetooth.rings().len() == 2 && rung().is_some()).await;
        phone.node.resume().await;
    };
    let (woken, ()) = tokio::join!(wake(WAIT), opens);
    woken.expect("it came");
    assert!(pc.node.session_epoch(&phone_id).is_some());
}

/// Whoever ends it, both know, also when the other one was away.
#[tokio::test(flavor = "multi_thread")]
async fn it_ends_on_both_sides() {
    let (mut pc, mut phone, bluetooth, pc_id, phone_id) = paired().await;
    set_up(&pc, &phone, &bluetooth).await;
    assert!(doorbell_word(&mut pc, phone_id).await);
    phone.node.end_doorbell(pc_id).await.unwrap();
    assert!(!doorbell_word(&mut pc, phone_id).await);
    assert!(!pc.node.doorbell_is_set(&phone_id));
    assert_eq!(*bluetooth.forgotten.lock().unwrap(), [phone_id]);
    assert!(!doorbell_word(&mut phone, pc_id).await, "its own app hears it too");

    let key = set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    pc.node.end_doorbell(phone_id).await.unwrap();
    assert_eq!(pc.node.doorbell_hello(&hello(&key, next_counter(0) + 1)), None);
    phone.node.resume().await;
    assert!(!doorbell_word(&mut phone, pc_id).await, "told once it's back");
    // Only once, and a new one isn't ended by the old word.
    set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    phone.node.resume().await;
    eventually("the iPhone back", || pc.node.session_epoch(&phone_id).is_some()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pc.node.doorbell_is_set(&phone_id));
}

/// Unpaired on the PC while the iPhone slept: once it hears of that, its app ends the
/// doorbell too, which only it knows of.
#[tokio::test(flavor = "multi_thread")]
async fn it_ends_on_the_iphone_when_the_pc_unpaired_it() {
    let (pc, mut phone, bluetooth, pc_id, phone_id) = paired().await;
    set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    pc.node.unpair(phone_id).await.unwrap();
    phone.node.resume().await;
    assert!(!doorbell_word(&mut phone, pc_id).await);
}

/// Nobody is asked to open the app for an unlock that would be refused.
#[tokio::test(flavor = "multi_thread")]
async fn it_isnt_rung_for_an_unlock_thats_switched_off() {
    let (pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    let unlocks = |on| pc.node.set_device_toggle(phone_id, nectarlink_core::unlock::TOGGLE, on).unwrap();
    let lock_screen = |nonce| {
        let node = pc.node.clone();
        let ask = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [nonce; 32] };
        tokio::spawn(async move { node.linux_unlock_sign_when_awake(ask).await })
    };
    let wants = Wants { ring: false, unlock: true };
    let short = Duration::from_millis(100);

    unlocks(false);
    let waits = lock_screen(1);
    let refused = pc.node.ring_doorbell(phone_id, wants, short).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(bluetooth.rings().is_empty());
    waits.abort();

    unlocks(true);
    let waits = lock_screen(2);
    eventually("a ring for the lock screen", || bluetooth.rings().len() == 1).await;
    waits.abort();
    let came = pc.node.ring_doorbell(phone_id, wants, short).await;
    assert!(matches!(came, Err(Error::Timeout)), "{came:?}");
    assert_eq!(bluetooth.rings().len(), 2);
}

/// It outlives a restart of the PC's app and goes with the pairing.
#[tokio::test(flavor = "multi_thread")]
async fn it_is_kept_until_the_iphone_is_unpaired() {
    let (pc, phone, bluetooth, _, phone_id) = paired().await;
    let key = set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    let dir = pc.dir;
    pc.node.shutdown().await;
    let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    let bluetooth = Arc::new(Bluetooth::default());
    pc.node.set_doorbell(bluetooth.clone());
    assert!(pc.node.doorbell_is_set(&phone_id));
    let next = hello(&key, next_counter(0) + 1);
    // Something waits, and the key isn't new: it's rung for that alone, once
    // Bluetooth has the iPhone.
    pc.node.open_link(phone_id, "https://nectarlink.org".into()).await.unwrap();
    eventually("a ring nobody hears", || bluetooth.unheard.load(Ordering::SeqCst) > 0).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    bluetooth.reaches(true);
    assert_eq!(pc.node.doorbell_hello(&next), Some(phone_id));
    pc.node.doorbell_ready(&phone_id);
    eventually("a ring for what waits", || !bluetooth.rings().is_empty()).await;

    pc.node.unpair(phone_id).await.unwrap();
    assert!(!pc.node.doorbell_is_set(&phone_id));
    assert_eq!(*bluetooth.forgotten.lock().unwrap(), [phone_id]);
    assert_eq!(pc.node.doorbell_hello(&hello(&key, next_counter(0) + 2)), None);
}
