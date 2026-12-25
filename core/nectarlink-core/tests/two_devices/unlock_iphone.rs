// SPDX-License-Identifier: MPL-2.0
//! Unlocking a PC with a pretend iPhone: started on the iPhone, waited for while its
//! app is stopped, and with an old signature, a key gone with the old Face ID, and an
//! answer sent twice.

use std::sync::atomic::Ordering;

use nectarlink_core::{
    linux_unlock,
    unlock::{self, FromPhoneRefusal, PcUnlockRefusal, Secret},
};
use nectarlink_protocol::{
    Envelope, LinuxUnlockChallenge,
    messages::{UnlockRelease, types},
};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};

use super::*;

const SID: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
const UID: u32 = 1000;

/// A PC that offers `offers` and an iPhone with its two keys, paired, with unlocking on
/// at both.
async fn paired(offers: &[&str]) -> (TestDevice, TestDevice, DeviceId, DeviceId) {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, offers).await;
    let mut phone = start_iphone_in(tempfile::tempdir().unwrap()).await;
    let keys = vec!["media.control".to_owned(), unlock::KEY.into(), linux_unlock::KEY.into()];
    phone.node.update_power(PowerLevel::NotApplicable, keys).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, true).unwrap();
    phone.node.set_device_toggle(pc_id, unlock::TOGGLE, true).unwrap();
    eventually("the iPhone's keys are known", || pc.node.peer_offers(phone_id, linux_unlock::KEY)).await;
    let allowed =
        || phone.node.peer_permissions(pc_id).unwrap().allows.is_some_and(|a| a.contains(unlock::TOGGLE));
    eventually("the iPhone knows that it may", allowed).await;
    (pc, phone, pc_id, phone_id)
}

/// Offers what `pc` does, with or without a lock screen that waits for the phone.
async fn lock_screen_waits(pc: &TestDevice, phone: &TestDevice, waits: bool) {
    let mut offers = vec!["media.control".to_owned(), linux_unlock::PC.into()];
    if waits {
        offers.push(linux_unlock::FROM_PHONE.into());
    }
    pc.node.update_power(PowerLevel::NotApplicable, offers).await;
    let pc_id = pc.node.device_id();
    eventually("the iPhone hears it", || phone.node.peer_offers(pc_id, linux_unlock::FROM_PHONE) == waits)
        .await;
}

fn challenge(pc: DeviceId, phone: DeviceId, nonce: u8) -> LinuxUnlockChallenge {
    LinuxUnlockChallenge { pc, phone, uid: UID, nonce: [nonce; 32] }
}

/// Enrolls for Linux and returns the key PAM would trust.
async fn linux_enrolled(pc: &TestDevice, phone: DeviceId) -> UnparsedPublicKey<Vec<u8>> {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        // Denied until the new connection has a local path.
        match pc.node.linux_unlock_enroll(phone, UID, "bee").await {
            Ok(key) => return UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key),
            Err(Error::Denied) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => panic!("never enrolled: {e:?}"),
        }
    }
}

fn signs(phone: &TestDevice) -> usize {
    phone.platform.linux_sign_asks.load(Ordering::SeqCst)
}

async fn put_to_sleep(pc: &TestDevice, phone: &TestDevice) {
    phone.node.suspend(Duration::from_secs(4)).await;
    let id = phone.node.device_id();
    eventually("asleep on the PC", || pc.node.is_asleep(&id)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_starts_an_unlock_while_a_linux_lock_screen_waits() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let key = linux_enrolled(&pc, phone_id).await;
    let ask = || with_timeout("the PC answers", phone.node.unlock_from_phone(pc_id));

    // Nothing waits: the PC doesn't offer it, and isn't asked.
    assert!(matches!(ask().await, Err(Error::Unsupported)));

    lock_screen_waits(&pc, &phone, true).await;
    for (platform, shown) in [
        (FromPhoneRefusal::NotReady, PcUnlockRefusal::NotReady),
        (FromPhoneRefusal::NotLocked, PcUnlockRefusal::NotLocked),
        (FromPhoneRefusal::NotEnrolled, PcUnlockRefusal::NotEnrolled),
        (FromPhoneRefusal::Busy, PcUnlockRefusal::Busy),
    ] {
        *pc.platform.unlock_from_phone_refusal.lock().unwrap() = Some(platform);
        match ask().await {
            Err(Error::PcUnlockRefused(reason)) => assert_eq!(reason, shown),
            other => panic!("{platform:?}: expected {shown:?}, got {other:?}"),
        }
    }
    *pc.platform.unlock_from_phone_refusal.lock().unwrap() = None;
    // Not the phone the lock screen waits for.
    assert!(matches!(ask().await, Err(Error::PcUnlockRefused(PcUnlockRefusal::NotEnrolled))));

    *pc.platform.unlock_initiator.lock().unwrap() = Some(phone_id);
    ask().await.unwrap();
    assert_eq!(signs(&phone), 0, "the request by itself asks for no Face ID and unlocks nothing");
    // What the lock screen then does is an unlock like any other.
    let challenge = challenge(pc_id, phone_id, 1);
    let signature = with_timeout("signing", pc.node.linux_unlock_sign(challenge)).await.unwrap();
    key.verify(&challenge.signing_bytes(), &signature).unwrap();
    assert_eq!(signs(&phone), 1);

    // Off on the PC, then off on the iPhone.
    let off = |when: &str, answer| {
        assert!(matches!(answer, Err(Error::PcUnlockRefused(PcUnlockRefusal::Off))), "{when}: {answer:?}");
    };
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, false).unwrap();
    off("off on the PC", ask().await);
    // The same once the iPhone heard that the PC doesn't offer it any more.
    eventually("no longer offered", || !phone.node.peer_offers(pc_id, linux_unlock::FROM_PHONE)).await;
    off("off on the PC, and known", ask().await);
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, true).unwrap();
    phone.node.set_device_toggle(pc_id, unlock::TOGGLE, false).unwrap();
    off("off on the iPhone", ask().await);
    phone.node.set_device_toggle(pc_id, unlock::TOGGLE, true).unwrap();
    // The PC tells of its lock screen again now that its switch is on.
    eventually("offered again", || phone.node.peer_offers(pc_id, linux_unlock::FROM_PHONE)).await;
    ask().await.unwrap();

    // Unlocked meanwhile.
    lock_screen_waits(&pc, &phone, false).await;
    assert!(matches!(ask().await, Err(Error::Unsupported)));
}

/// When the screen is locked is nobody's business who can't unlock it.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_phone_that_may_unlock_hears_that_a_lock_screen_waits() {
    let (mut pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let mut tablet = device("Tablet", DeviceKind::Tablet).await;
    pair_qr(&mut pc, &mut tablet).await;
    let hears = |dev: &TestDevice| dev.node.peer_offers(pc_id, linux_unlock::FROM_PHONE);
    // Sent to each in one message: once the one is there, the other would be, too.
    let shows = nectarlink_core::NOTIFY_SHOW;
    let offers = [linux_unlock::PC, linux_unlock::FROM_PHONE, shows].map(str::to_owned).to_vec();
    pc.node.update_power(PowerLevel::NotApplicable, offers).await;
    eventually("the iPhone hears it", || hears(&phone)).await;
    eventually("the tablet heard the rest", || tablet.node.peer_offers(pc_id, shows)).await;
    assert!(!hears(&tablet));

    // Also not in the greeting of a new connection.
    let tablet_id = tablet.node.device_id();
    let before = pc.node.session_epoch(&tablet_id);
    tablet.node.set_reconnect(pc_id, false).unwrap();
    eventually("apart", || pc.node.session_epoch(&tablet_id).is_none()).await;
    tablet.node.set_reconnect(pc_id, true).unwrap();
    let again = || pc.node.session_epoch(&tablet_id).is_some_and(|epoch| Some(epoch) != before);
    eventually("together again", || again() && tablet.node.session_epoch(&pc_id).is_some()).await;
    assert!(!hears(&tablet));

    // With its switch, it comes and goes.
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, false).unwrap();
    eventually("the iPhone doesn't any more", || !hears(&phone)).await;
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, true).unwrap();
    eventually("the iPhone hears it again", || hears(&phone)).await;
}

/// Two PCs share nothing of it, and a body has no meaning in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_cant_start_an_unlock_on_another_pc() {
    let offers = [linux_unlock::PC, linux_unlock::FROM_PHONE];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &offers).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &[linux_unlock::KEY]).await;
    pair_qr(&mut pc, &mut laptop).await;
    let (pc_id, laptop_id) = (pc.node.device_id(), laptop.node.device_id());
    pc.node.set_device_toggle(laptop_id, unlock::TOGGLE, true).unwrap();
    laptop.node.set_device_toggle(pc_id, unlock::TOGGLE, true).unwrap();
    *pc.platform.unlock_initiator.lock().unwrap() = Some(laptop_id);
    eventually("the offer is known", || laptop.node.peer_offers(pc_id, linux_unlock::FROM_PHONE)).await;
    assert!(matches!(laptop.node.unlock_from_phone(pc_id).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lock_screen_that_waits_asks_an_iphone_once_its_app_is_open() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let key = linux_enrolled(&pc, phone_id).await;
    put_to_sleep(&pc, &phone).await;

    // A lock screen that doesn't ask to wait hears at once that it isn't there.
    let first = challenge(pc_id, phone_id, 1);
    assert!(matches!(pc.node.linux_unlock_sign(first).await, Err(Error::Offline)));

    let node = pc.node.clone();
    let waiting = tokio::spawn(async move { node.linux_unlock_sign_when_awake(first).await });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!waiting.is_finished(), "it waits");
    phone.node.resume().await;
    let signature = with_timeout("the iPhone signs", waiting).await.unwrap().unwrap();
    key.verify(&first.signing_bytes(), &signature).unwrap();
    assert_eq!(signs(&phone), 1, "asked once");

    // The app is stopped while Face ID is up, and opened again: asked again.
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (_resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let second = challenge(pc_id, phone_id, 2);
    let node = pc.node.clone();
    let waiting = tokio::spawn(async move { node.linux_unlock_sign_when_awake(second).await });
    with_timeout("Face ID is up", wait_started).await.unwrap();
    phone.node.suspend(Duration::from_secs(4)).await;
    phone.node.resume().await;
    let signature = with_timeout("the iPhone signs", waiting).await.unwrap().unwrap();
    key.verify(&second.signing_bytes(), &signature).unwrap();
    assert_eq!(signs(&phone), 3);
}

/// The app is opened again before Face ID from before is gone: nobody refused anything, so
/// the lock screen goes on asking until the iPhone can.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_still_closing_is_not_a_refusal() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let key = linux_enrolled(&pc, phone_id).await;
    phone.platform.linux_prompt_closes_ms.store(2500, Ordering::SeqCst);
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (_resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let ask = challenge(pc_id, phone_id, 1);
    let node = pc.node.clone();
    let waiting = tokio::spawn(async move { node.linux_unlock_sign_when_awake(ask).await });
    with_timeout("Face ID is up", wait_started).await.unwrap();
    phone.node.suspend(Duration::from_secs(4)).await;
    phone.node.resume().await;
    let signature = with_timeout("the iPhone signs", waiting).await.unwrap().unwrap();
    key.verify(&ask.signing_bytes(), &signature).unwrap();
    assert_eq!(signs(&phone), 2, "one Face ID at a time, and no more than it needed");
}

/// Leaving the app with Face ID up is no failed try, however often. A PC that takes its
/// request back is one, or it could go on asking.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_app_is_no_try_and_a_pc_that_gives_up_is() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let key = linux_enrolled(&pc, phone_id).await;
    let pause = || {
        let (started, wait_started) = tokio::sync::oneshot::channel();
        let (resume, wait_resume) = std::sync::mpsc::channel();
        *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
        (wait_started, resume)
    };
    let ask = |nonce| {
        let node = pc.node.clone();
        tokio::spawn(
            async move { node.linux_unlock_sign_when_awake(challenge(pc_id, phone_id, nonce)).await },
        )
    };
    let mut up = pause();
    let waiting = ask(1);
    for round in 0..=unlock::MAX_FAILURES {
        with_timeout("Face ID is up", up.0).await.unwrap();
        phone.node.suspend(Duration::from_secs(4)).await;
        if round < unlock::MAX_FAILURES {
            up = pause();
        } else {
            up = (tokio::sync::oneshot::channel().1, up.1);
        }
        phone.node.resume().await;
    }
    let signature = with_timeout("the iPhone signs", waiting).await.unwrap().unwrap();
    key.verify(&challenge(pc_id, phone_id, 1).signing_bytes(), &signature).unwrap();

    for nonce in 0..unlock::MAX_FAILURES as u8 {
        let up = pause();
        let waiting = ask(nonce + 10);
        with_timeout("Face ID is up", up.0).await.unwrap();
        waiting.abort();
        // The next one is asked once this one is gone.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let asked = signs(&phone);
    let ended = with_timeout("an answer", ask(99)).await.unwrap();
    assert!(matches!(ended, Err(Error::Denied)), "{ended:?}");
    assert_eq!(signs(&phone), asked, "nobody is asked any more for a while");
}

/// What the iPhone's owner says no to isn't asked again, and neither is one its system
/// closed while the app stays open.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_on_the_iphone_is_final() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    linux_enrolled(&pc, phone_id).await;
    for (i, answer) in [FakeKeystore::Declines, FakeKeystore::Dismissed].into_iter().enumerate() {
        *phone.platform.unlock_answer.lock().unwrap() = answer;
        let ask = pc.node.linux_unlock_sign_when_awake(challenge(pc_id, phone_id, i as u8));
        let answer = with_timeout("an answer", ask).await;
        assert!(matches!(answer, Err(Error::Denied)), "{answer:?}");
        assert_eq!(signs(&phone), i + 1);
    }
    assert!(!pc.node.is_asleep(&phone_id));
}

/// What ends the wait: the password typed at the PC (the lock screen closes its line),
/// and unlocking turned off.
#[tokio::test(flavor = "multi_thread")]
async fn a_wait_for_an_iphone_ends_with_the_lock_screen() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let key = linux_enrolled(&pc, phone_id).await;
    put_to_sleep(&pc, &phone).await;
    let node = pc.node.clone();
    let waiting =
        tokio::spawn(async move { node.linux_unlock_sign_when_awake(challenge(pc_id, phone_id, 1)).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    waiting.abort();
    assert!(waiting.await.unwrap_err().is_cancelled());
    phone.node.resume().await;
    eventually("the iPhone is back", || !pc.node.is_asleep(&phone_id)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(signs(&phone), 0, "nobody waits any more, so nobody is asked");
    // The next one is asked as usual.
    let next = challenge(pc_id, phone_id, 2);
    let signature = with_timeout("signing", pc.node.linux_unlock_sign_when_awake(next)).await.unwrap();
    key.verify(&next.signing_bytes(), &signature).unwrap();

    put_to_sleep(&pc, &phone).await;
    let node = pc.node.clone();
    let waiting =
        tokio::spawn(async move { node.linux_unlock_sign_when_awake(challenge(pc_id, phone_id, 3)).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, false).unwrap();
    let ended = with_timeout("it stops waiting", waiting).await.unwrap();
    assert!(matches!(ended, Err(Error::Denied)), "{ended:?}");
}

/// Only a phone that sleeps is waited for: another one that isn't there may be anywhere.
#[tokio::test(flavor = "multi_thread")]
async fn no_other_phone_is_waited_for() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[linux_unlock::PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[linux_unlock::KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, unlock::TOGGLE, true).unwrap();
    let ask = challenge(pc_id, phone_id, 1);
    phone.node.shutdown().await;
    eventually("the phone is gone", || pc.node.session_epoch(&phone_id).is_none()).await;
    let asked = std::time::Instant::now();
    let answer = pc.node.linux_unlock_sign_when_awake(ask).await;
    assert!(matches!(answer, Err(Error::Offline)), "{answer:?}");
    assert!(asked.elapsed() < Duration::from_secs(2));

    let stranger = challenge(pc_id, DeviceId([7; 32]), 1);
    assert!(matches!(pc.node.linux_unlock_sign_when_awake(stranger).await, Err(Error::NotPaired)));
    let elsewhere = challenge(DeviceId([7; 32]), phone_id, 1);
    assert!(matches!(pc.node.linux_unlock_sign_when_awake(elsewhere).await, Err(Error::Denied)));
}

/// What PAM checks on Linux: only a signature over this very challenge, by the key the
/// administrator confirmed.
#[tokio::test(flavor = "multi_thread")]
async fn a_linux_pc_takes_no_old_signature_and_no_new_key() {
    let (pc, phone, pc_id, phone_id) = paired(&[linux_unlock::PC]).await;
    let key = linux_enrolled(&pc, phone_id).await;
    let first = challenge(pc_id, phone_id, 1);
    let old = pc.node.linux_unlock_sign(first).await.unwrap();
    key.verify(&first.signing_bytes(), &old).unwrap();

    // The signature of an earlier unlock, sent for the next one.
    *phone.platform.linux_old_signature.lock().unwrap() = Some(old.clone());
    let second = challenge(pc_id, phone_id, 2);
    let replayed = pc.node.linux_unlock_sign(second).await.unwrap();
    assert_eq!(replayed, old);
    assert!(key.verify(&second.signing_bytes(), &replayed).is_err());

    // Face ID was set up anew: the key is gone, and it's no refusal by its owner.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::KeyGone;
    for _ in 0..=unlock::MAX_FAILURES {
        let gone = pc.node.linux_unlock_sign(second).await;
        assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    }
    // Set up again, it's another key: what PAM trusts doesn't take it until the
    // administrator confirms it.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let new_key = linux_enrolled(&pc, phone_id).await;
    let signature = pc.node.linux_unlock_sign(second).await.unwrap();
    assert!(key.verify(&second.signing_bytes(), &signature).is_err());
    new_key.verify(&second.signing_bytes(), &signature).unwrap();
}

/// The same for a Windows PC, whose sealed password only this enrollment's key opens,
/// once for each request.
#[tokio::test(flavor = "multi_thread")]
async fn a_windows_pc_takes_no_old_answer_and_no_new_key() {
    let (pc, phone, pc_id, phone_id) = paired(&[unlock::PC]).await;
    let password = || Secret::new(b"not a real password".to_vec());
    let deadline = tokio::time::Instant::now() + WAIT;
    while let Err(e) = pc.node.unlock_enroll(phone_id, SID, "bee", password()).await {
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {e:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let got = pc.node.unlock_password(phone_id, SID).await.unwrap();
    assert_eq!(got.expose(), password().expose());

    // An answer nobody waits for changes nothing; one from an earlier request, sent
    // while the next waits for Face ID, opens nothing.
    let old = UnlockRelease { request: vec![7; 16], key: vec![9; unlock::KEY_LEN] };
    let release = |re: u64| Envelope::new(types::UNLOCK_RELEASE, &old).unwrap().reply_to(Some(re));
    phone.node.send_raw(&pc_id, release(1)).await.unwrap();
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.unlock_pause.lock().unwrap() = Some((started, wait_resume));
    let node = pc.node.clone();
    let unlocking = tokio::spawn(async move { node.unlock_password(phone_id, SID).await.map(|_| ()) });
    with_timeout("Face ID is up", wait_started).await.unwrap();
    // Whatever number the PC's request has.
    for re in 1..=300 {
        phone.node.send_raw(&pc_id, release(re)).await.unwrap();
    }
    let refused = with_timeout("the PC refuses it", unlocking).await.unwrap();
    assert!(matches!(refused, Err(Error::Protocol(_))), "{refused:?}");
    resume.send(()).unwrap();
    // Until the iPhone's own prompt is over, it asks for no other.
    let deadline = tokio::time::Instant::now() + WAIT;
    while let Err(e) = pc.node.unlock_password(phone_id, SID).await {
        assert!(matches!(e, Error::Declined) && tokio::time::Instant::now() < deadline, "{e:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Face ID was set up anew: enroll again, and nothing is counted.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::KeyGone;
    for _ in 0..=unlock::MAX_FAILURES {
        let gone = pc.node.unlock_password(phone_id, SID).await.map(|_| ());
        assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
    }
    assert!(!pc.node.unlock_locked_out());
    // A key made after that, for the same PC, opens nothing sealed under the old one.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::WrongKey;
    assert!(matches!(pc.node.unlock_password(phone_id, SID).await, Err(Error::Denied)));
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let got = pc.node.unlock_password(phone_id, SID).await.unwrap();
    assert_eq!(got.expose(), password().expose());
}
