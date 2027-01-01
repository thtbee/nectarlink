// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn linux_unlock_round_trip_binds_the_paired_devices_and_account() {
    use nectarlink_core::DeviceId;
    use nectarlink_protocol::{
        LinuxUnlockChallenge,
        messages::linux_unlock::{CAP_KEY, CAP_PC},
    };
    use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["unlock.key"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let challenge = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [0x45; 32] };

    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Unsupported)));
    phone.node.update_power(PowerLevel::Basic, vec![CAP_KEY.into()]).await;
    eventually("Linux phone capability", || pc.node.peer_offers(phone_id, CAP_KEY)).await;

    let enroll = || pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee");
    assert!(matches!(enroll().await, Err(Error::Denied)));
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    // The PC's own switch refused, and it can say so (#808).
    assert_eq!(
        pc.node.linux_unlock_refusal(phone_id).unwrap(),
        Some(nectarlink_core::linux_unlock::Refusal::Off)
    );
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    assert!(matches!(enroll().await, Err(Error::Denied)));
    // Now the PC's checks pass: the phone refused (its switch is still off).
    assert_eq!(pc.node.linux_unlock_refusal(phone_id).unwrap(), None);
    assert_eq!(
        phone.node.linux_unlock_refusal(pc_id).unwrap(),
        Some(nectarlink_core::linux_unlock::Refusal::Off)
    );
    assert!(phone.platform.linux_unlock_asks.lock().unwrap().is_empty());
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    assert!(pc.node.linux_unlock_enroll(phone_id, 0, "root").await.is_err());
    assert!(matches!(
        pc.node.linux_unlock_sign(LinuxUnlockChallenge { uid: 0, ..challenge }).await,
        Err(Error::Denied)
    ));
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::NotFound)));
    assert!(matches!(
        pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bad\nlabel").await,
        Err(Error::Protocol(_))
    ));

    let key = with_timeout("Linux unlock enrollment", enroll()).await.unwrap();
    let asks = phone.platform.linux_unlock_asks.lock().unwrap().clone();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].pc_name, "Desktop");
    assert_eq!(asks[0].user_name, "bee");
    assert_eq!(asks[0].uid, challenge.uid);
    assert!(!asks[0].timeout.is_zero());
    assert!(asks[0].timeout < Duration::from_secs(90));
    let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key);
    let signature = with_timeout("Linux unlock signing", pc.node.linux_unlock_sign(challenge)).await.unwrap();
    key.verify(&challenge.signing_bytes(), &signature).unwrap();

    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let mut cancelled = Box::pin(pc.node.linux_unlock_sign(challenge));
    tokio::select! {
        result = &mut cancelled => panic!("first unlock finished before cancellation: {result:?}"),
        started = wait_started => started.unwrap(),
    };
    drop(cancelled);
    let retry_challenge = LinuxUnlockChallenge { nonce: [0x58; 32], ..challenge };
    let retry = with_timeout("cancelled phone prompt releases the slot", async {
        loop {
            match pc.node.linux_unlock_sign(retry_challenge).await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result,
            }
        }
    })
    .await;
    let _ = resume.send(());
    let retry = retry.unwrap();
    key.verify(&retry_challenge.signing_bytes(), &retry).unwrap();

    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_enrollment_pause.lock().unwrap() = Some((started, wait_resume));
    let mut cancelled = Box::pin(enroll());
    tokio::select! {
        result = &mut cancelled => panic!("enrollment finished before cancellation: {result:?}"),
        started = wait_started => started.unwrap(),
    };
    drop(cancelled);
    let retry_signature = with_timeout("signing after cancelled enrollment", async {
        loop {
            match pc.node.linux_unlock_sign(retry_challenge).await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result.unwrap(),
            }
        }
    })
    .await;
    drop(resume);
    key.verify(&retry_challenge.signing_bytes(), &retry_signature).unwrap();

    for other in [
        LinuxUnlockChallenge { pc: DeviceId([0xab; 32]), ..challenge },
        LinuxUnlockChallenge { phone: DeviceId([0xcd; 32]), ..challenge },
        LinuxUnlockChallenge { uid: 1001, ..challenge },
        LinuxUnlockChallenge { nonce: [0x46; 32], ..challenge },
    ] {
        assert!(key.verify(&other.signing_bytes(), &signature).is_err());
    }
    let mut other_domain = challenge.signing_bytes();
    other_domain[0] ^= 1;
    assert!(key.verify(&other_domain, &signature).is_err());
    let mut bad_signature = signature;
    *bad_signature.last_mut().unwrap() ^= 1;
    assert!(key.verify(&challenge.signing_bytes(), &bad_signature).is_err());
    assert!(matches!(
        pc.node.linux_unlock_sign(LinuxUnlockChallenge { pc: phone_id, ..challenge }).await,
        Err(Error::Denied)
    ));
    assert!(matches!(
        pc.node.linux_unlock_sign(LinuxUnlockChallenge { uid: 1001, ..challenge }).await,
        Err(Error::NotFound)
    ));

    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    pc.node.linux_unlock_forget(phone_id, challenge.uid).await.unwrap();
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::NotFound)));

    enroll().await.unwrap();
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let (pending, ()) = tokio::join!(pc.node.linux_unlock_sign(challenge), async {
        with_timeout("phone started signing", wait_started).await.unwrap();
        let another = LinuxUnlockChallenge { nonce: [0x47; 32], ..challenge };
        assert!(matches!(pc.node.linux_unlock_sign(another).await, Err(Error::Denied)));
        phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
        eventually("phone removes key when disabled", || {
            phone.platform.linux_unlock_keys.lock().unwrap().is_empty()
        })
        .await;
        phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
        let _ = resume.send(());
    });
    assert!(matches!(pending, Err(Error::Denied)));
    let after_cleanup = with_timeout("phone finishes deleting the old key", async {
        loop {
            match pc.node.linux_unlock_sign(challenge).await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result,
            }
        }
    })
    .await;
    assert!(matches!(after_cleanup, Err(Error::NotFound)));

    enroll().await.unwrap();
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_forget_pause.lock().unwrap() = Some((started, wait_resume));
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    with_timeout("old phone key cleanup started", wait_started).await.unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let while_revoking = enroll().await;
    resume.send(()).unwrap();
    assert!(matches!(while_revoking, Err(Error::Denied)));
    let new_key = with_timeout("enrollment after old key cleanup", async {
        loop {
            match enroll().await {
                Err(Error::Denied) => tokio::time::sleep(Duration::from_millis(25)).await,
                result => break result.unwrap(),
            }
        }
    })
    .await;
    let signature = pc.node.linux_unlock_sign(challenge).await.unwrap();
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, new_key)
        .verify(&challenge.signing_bytes(), &signature)
        .unwrap();

    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_signing_pause.lock().unwrap() = Some((started, wait_resume));
    let (pending, ()) = tokio::join!(
        tokio::time::timeout(Duration::from_secs(3), pc.node.linux_unlock_sign(challenge)),
        async {
            with_timeout("phone started signing before disconnect", wait_started).await.unwrap();
            phone.node.set_reconnect(pc_id, false).unwrap();
        }
    );
    let _ = resume.send(());
    assert!(matches!(pending, Ok(Err(Error::Denied | Error::Offline))));

    wait_for(&mut pc, "offline phone", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Offline)));
    pc.node.unpair(phone_id).await.unwrap();
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::NotPaired)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn linux_unlock_over_a_usb_only_session() {
    use nectarlink_core::ConnectionPath;
    use nectarlink_protocol::{
        LinuxUnlockChallenge,
        messages::linux_unlock::{CAP_KEY, CAP_PC},
    };
    use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};

    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[CAP_KEY]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[CAP_PC]).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    usb_tunnel_from_adb(&pc, &phone).await;

    for dev in [&mut pc, &mut phone] {
        wait_for(dev, "USB pairing prompt", |e| match e {
            NodeEvent::Pairing(PairingEvent::SasCode { .. }) => Some(()),
            _ => None,
        })
        .await;
        dev.node.pairing_confirm(true).unwrap();
    }
    wait_online(&mut pc, phone_id).await;
    wait_online(&mut phone, pc_id).await;
    assert!(matches!(
        pc.node.paired_devices().unwrap()[0].link,
        LinkState::Online { path: ConnectionPath::Usb, .. }
    ));

    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let challenge = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [0x45; 32] };
    let key = pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee").await.unwrap();
    let signature = pc.node.linux_unlock_sign(challenge).await.unwrap();
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key)
        .verify(&challenge.signing_bytes(), &signature)
        .unwrap();

    pc.node.unpair(phone_id).await.unwrap();
    wait_for(&mut phone, "PC unpaired", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.platform.linux_unlock_keys.lock().unwrap().is_empty());
}

/// The phone asks `pc` to unlock, past the moment a fresh connection has no
/// local path yet: until it has one, either side refuses as away.
async fn unlock_from_phone_when_local(
    phone: &TestDevice,
    pc: nectarlink_core::DeviceId,
) -> Result<(), Error> {
    use nectarlink_core::unlock::PcUnlockRefusal;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match phone.node.unlock_from_phone(pc).await {
            Err(Error::PcUnlockRefused(PcUnlockRefusal::Away)) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => return other,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_initiated_unlock_requires_both_toggles_and_pc_acceptance() {
    use nectarlink_core::unlock::{FROM_PHONE, KEY, PC, PcUnlockRefusal, TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC, FROM_PHONE]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let request = || unlock_from_phone_when_local(&phone, pc_id);
    let refused = |r: Result<(), Error>| match r {
        Err(Error::PcUnlockRefused(reason)) => reason,
        other => panic!("expected a refusal with a reason, got {other:?}"),
    };

    // Off on the phone: it doesn't ask.
    assert_eq!(refused(request().await), PcUnlockRefusal::Off);
    phone.node.set_device_toggle(pc_id, TOGGLE, true).unwrap();
    // Off on the PC: it says so.
    assert_eq!(refused(request().await), PcUnlockRefusal::Off);

    pc.node.set_device_toggle(phone_id, TOGGLE, true).unwrap();
    assert_eq!(refused(request().await), PcUnlockRefusal::NotEnrolled, "the PC platform refused the request");

    *pc.platform.unlock_initiator.lock().unwrap() = Some(phone_id);
    request().await.unwrap();
    assert!(phone.platform.unlock_asks.lock().unwrap().is_empty(), "the request itself starts no biometric");

    pc.node.set_device_toggle(phone_id, TOGGLE, false).unwrap();
    assert_eq!(refused(request().await), PcUnlockRefusal::Off);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_hears_why_its_pc_wont_unlock() {
    use nectarlink_core::unlock::{FROM_PHONE, FromPhoneRefusal, KEY, PC, PcUnlockRefusal, TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC, FROM_PHONE]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, TOGGLE, true).unwrap();
    phone.node.set_device_toggle(pc_id, TOGGLE, true).unwrap();
    *pc.platform.unlock_initiator.lock().unwrap() = Some(phone_id);

    for (platform, phone_sees) in [
        (FromPhoneRefusal::NotReady, PcUnlockRefusal::NotReady),
        (FromPhoneRefusal::NotLocked, PcUnlockRefusal::NotLocked),
        (FromPhoneRefusal::PasswordFirst, PcUnlockRefusal::PasswordFirst),
        (FromPhoneRefusal::NotEnrolled, PcUnlockRefusal::NotEnrolled),
        (FromPhoneRefusal::Busy, PcUnlockRefusal::Busy),
        (FromPhoneRefusal::TooOften, PcUnlockRefusal::TooOften),
    ] {
        *pc.platform.unlock_from_phone_refusal.lock().unwrap() = Some(platform);
        match unlock_from_phone_when_local(&phone, pc_id).await {
            Err(Error::PcUnlockRefused(reason)) => assert_eq!(reason, phone_sees, "{platform:?}"),
            other => panic!("{platform:?}: expected {phone_sees:?}, got {other:?}"),
        }
    }

    // Reported only: with nothing refusing, the same request goes through.
    *pc.platform.unlock_from_phone_refusal.lock().unwrap() = None;
    phone.node.unlock_from_phone(pc_id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_unlocks_its_pc_only_as_enrolled_and_with_its_biometric() {
    use nectarlink_core::unlock::{MAX_FAILURES, Secret};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let sid = "S-1-5-21-1004336348-1177238915-682003330-1001";
    let password = || Secret::new(b"hunter2 is not my password".to_vec());

    // Neither side offers it yet.
    assert!(matches!(pc.node.unlock_enroll(phone_id, sid, "bee", password()).await, Err(Error::Unsupported)));

    pc.node.update_power(PowerLevel::NotApplicable, vec!["unlock.pc".into()]).await;
    phone.node.update_power(PowerLevel::Basic, vec!["unlock.key".into()]).await;
    // Wait until each side has the other's capabilities.
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.unlock_enroll(phone_id, sid, "bee", password()).await;
        if matches!(r, Err(Error::Denied)) {
            break; // offered both ways now; refused because the toggles are off
        }
        assert!(tokio::time::Instant::now() < deadline, "capabilities never arrived: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // On at the PC only: the phone still refuses, as off there (not declined).
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    assert!(matches!(pc.node.unlock_enroll(phone_id, sid, "bee", password()).await, Err(Error::Unsupported)));
    assert!(phone.platform.unlock_asks.lock().unwrap().is_empty(), "the phone's owner was never asked");

    // On at both: the phone's owner agrees, and only sealed data stays on the PC.
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    with_timeout("enroll", pc.node.unlock_enroll(phone_id, sid, "bee", password())).await.unwrap();
    let ask = phone.platform.unlock_asks.lock().unwrap().last().cloned().unwrap();
    assert_eq!((ask.pc_name.as_str(), ask.user_name.as_str(), ask.user.as_str()), ("Desktop", "bee", sid));
    assert_eq!(pc.node.unlock_users(phone_id).unwrap(), vec![(sid.to_owned(), "bee".to_owned())]);

    // An unlock gets exactly the password back, after the phone asks again.
    let got = with_timeout("unlock", pc.node.unlock_password(phone_id, sid)).await.unwrap();
    assert_eq!(got.expose(), password().expose());
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), 2, "asked for each use");
    assert!(
        matches!(pc.node.unlock_password(phone_id, "S-1-5-21-1-2-3-1002").await, Err(Error::NotFound)),
        "a user who never enrolled"
    );

    // The owner declines: no password.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)));

    // The phone's key is gone (a new fingerprint): enroll again.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::KeyGone;
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::NotFound)));

    // Keys that don't open it count as failures, and enough of them lock it
    // out, even for the right key afterwards.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::WrongKey;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)), "locked out");
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the phone isn't even asked");

    // Turned off on the phone: its keys go, and so does the PC's sealed copy.
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    eventually("the PC kept the sealed password", || pc.node.unlock_users(phone_id).unwrap().is_empty())
        .await;
    // The phone forgets its keys on a task of its own, so it may finish after the PC.
    let forgot = || {
        phone
            .platform
            .unlock_forgotten
            .lock()
            .unwrap()
            .iter()
            .any(|(pc, user)| *pc == pc_id && user.is_none())
    };
    while !forgot() {
        assert!(tokio::time::Instant::now() < deadline, "the phone kept its keys");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn declined_unlock_prompts_count_toward_the_lockout() {
    use nectarlink_core::unlock::{MAX_FAILURES, Secret};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let sid = "S-1-5-21-1004336348-1177238915-682003330-1001";
    pc.node.update_power(PowerLevel::NotApplicable, vec!["unlock.pc".into()]).await;
    phone.node.update_power(PowerLevel::Basic, vec!["unlock.key".into()]).await;
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.unlock_enroll(phone_id, sid, "bee", Secret::new(b"pw".to_vec())).await;
        if r.is_ok() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Someone at the lock screen keeps asking; the phone's owner keeps saying no.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)));
    }
    // Then it stops asking for a while, even if the owner would agree now.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    assert!(pc.node.unlock_locked_out(), "the lock screen can say it's locked out");
    assert!(matches!(pc.node.unlock_password(phone_id, sid).await, Err(Error::Denied)), "locked out");
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the phone isn't asked again");
}

/// A prompt the phone's system closed before its owner answered (#929: the lock
/// screen took it away) is no refusal: neither the PC nor the phone counts it,
/// so it never locks unlocking out, while a real no still does.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_the_phone_closed_by_itself_isnt_counted() {
    use nectarlink_core::unlock::MAX_FAILURES;

    let (pc, phone) = unlock_enrolled().await;
    let phone_id = phone.node.device_id();
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Dismissed;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    for _ in 0..=MAX_FAILURES {
        let r = unlock_when_local(&pc, phone_id).await;
        assert!(matches!(r, Err(Error::Declined)), "{:?}", r.err());
    }
    assert!(!pc.node.unlock_locked_out(), "no lockout on the PC");
    assert_eq!(
        phone.platform.unlock_asks.lock().unwrap().len(),
        asked + MAX_FAILURES + 1,
        "the phone asked its owner every time: it isn't resting either"
    );

    // The owner answers now: it unlocks.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    with_timeout("unlock after dismissed prompts", pc.node.unlock_password(phone_id, UNLOCK_SID))
        .await
        .unwrap();

    // A real no still counts.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, UNLOCK_SID).await, Err(Error::Denied)));
    }
    assert!(pc.node.unlock_locked_out());
}

/// The same for Linux, where the phone keeps the only count: prompts its system
/// closed don't make it back off, refusals do.
#[tokio::test(flavor = "multi_thread")]
async fn a_linux_prompt_the_phone_closed_by_itself_isnt_counted() {
    use nectarlink_core::unlock::MAX_FAILURES;
    use nectarlink_protocol::{
        LinuxUnlockChallenge,
        messages::linux_unlock::{CAP_KEY, CAP_PC},
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[CAP_KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let challenge = LinuxUnlockChallenge { pc: pc_id, phone: phone_id, uid: 1000, nonce: [0x45; 32] };
    with_timeout("Linux unlock enrollment", async {
        loop {
            match pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee").await {
                Ok(_) => break,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    })
    .await;

    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Dismissed;
    for i in 0..=MAX_FAILURES {
        let challenge = LinuxUnlockChallenge { nonce: [i as u8; 32], ..challenge };
        assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let signed = with_timeout("signing after dismissed prompts", pc.node.linux_unlock_sign(challenge)).await;
    assert!(signed.is_ok(), "the phone didn't back off: {:?}", signed.err());

    // Refusals still make it back off, even once the owner would agree.
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    assert!(matches!(pc.node.linux_unlock_sign(challenge).await, Err(Error::Denied)), "backing off");

    // Also when the PC is unpaired, which it can do by itself, and paired again.
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    wait_for(&mut phone, "PC unpaired", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    pair_qr(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    eventually("nothing else in the way", || {
        matches!(pc.node.linux_unlock_refusal(phone_id), Ok(None))
            && matches!(phone.node.linux_unlock_refusal(pc_id), Ok(None))
    })
    .await;
    let asked = phone.platform.linux_unlock_asks.lock().unwrap().len();
    let again =
        with_timeout("asking again", pc.node.linux_unlock_enroll(phone_id, challenge.uid, "bee")).await;
    assert!(matches!(again, Err(Error::Denied)), "still backing off: {:?}", again.err());
    assert_eq!(phone.platform.linux_unlock_asks.lock().unwrap().len(), asked, "the owner isn't asked");
}

const UNLOCK_SID: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

/// Enrolls `UNLOCK_SID` with `phone`, waiting for capabilities and a local path.
async fn unlock_enroll(pc: &TestDevice, phone: nectarlink_core::DeviceId) {
    use nectarlink_core::unlock::Secret;
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.unlock_enroll(phone, UNLOCK_SID, "bee", Secret::new(b"pw".to_vec())).await;
        if r.is_ok() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A PC and a phone, paired, with unlocking on at both and `UNLOCK_SID` enrolled.
async fn unlock_enrolled() -> (TestDevice, TestDevice) {
    use nectarlink_core::unlock::{KEY, PC};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    unlock_enroll(&pc, phone_id).await;
    (pc, phone)
}

/// Asks the phone to unlock, past the moment a fresh connection has no local path yet.
async fn unlock_when_local(
    pc: &TestDevice,
    phone: nectarlink_core::DeviceId,
) -> Result<nectarlink_core::unlock::Secret, Error> {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match pc.node.unlock_password(phone, UNLOCK_SID).await {
            Err(Error::Offline) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            other => return other,
        }
    }
}

/// The phone stops connecting to the PC; both see the other go.
async fn part(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_reconnect(pc_id, false).unwrap();
    for (dev, peer) in [(&mut *phone, pc_id), (&mut *pc, phone_id)] {
        wait_for(dev, "peer offline", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
            _ => None,
        })
        .await;
    }
}

/// The phone connects to the PC again.
async fn rejoin(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(phone, pc_id).await;
    wait_online(pc, phone_id).await;
}

/// A phone with unlocking off (one before 0.1.7 never tells the PC) refuses
/// without asking its owner, and the PC neither counts it nor locks out.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_with_unlocking_off_isnt_asked_or_counted() {
    use nectarlink_core::unlock::{FORGET_UNLOCK, MAX_FAILURES};

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    eventually("the phone keeps the forget for later", || {
        phone.node.debug_unlock_forgets_owed(&pc_id) == vec![(FORGET_UNLOCK.to_owned(), None)]
    })
    .await;
    // As a 0.1.6 phone: the PC is never told.
    phone.node.debug_unlock_forget_unsent(&pc_id, FORGET_UNLOCK, None, false).unwrap();
    rejoin(&mut pc, &mut phone).await;
    assert_eq!(pc.node.unlock_users(phone_id).unwrap().len(), 1);

    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    for _ in 0..=MAX_FAILURES {
        let r = unlock_when_local(&pc, phone_id).await;
        assert!(matches!(r, Err(Error::Unsupported)), "{:?}", r.err());
    }
    assert!(!pc.node.unlock_locked_out(), "not a decline: no lockout");
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the owner was never asked");
}

/// After too many unconfirmed prompts the phone rests; a PC that lost its own
/// count (it restarted) gets that as "can't now", not as declines.
#[tokio::test(flavor = "multi_thread")]
async fn a_resting_phone_isnt_counted() {
    use nectarlink_core::unlock::{MAX_FAILURES, PC};

    let (pc, mut phone) = unlock_enrolled().await;
    let phone_id = phone.node.device_id();
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, UNLOCK_SID).await, Err(Error::Denied)));
    }
    assert!(pc.node.unlock_locked_out());

    pc.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = pc;
    drop(old_node);
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    pc.node.update_power(PowerLevel::NotApplicable, vec!["media.control".into(), PC.into()]).await;
    wait_online_after_start(&mut pc, phone_id).await;
    assert!(!pc.node.unlock_locked_out(), "a new count after the restart");
    let pc_id = pc.node.device_id();
    wait_online_after_start(&mut phone, pc_id).await;

    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    for _ in 0..=MAX_FAILURES {
        let r = unlock_when_local(&pc, phone_id).await;
        assert!(matches!(r, Err(Error::Unsupported)), "{:?}", r.err());
    }
    assert!(!pc.node.unlock_locked_out());
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the resting phone didn't ask");
}

/// Unpairing doesn't end that rest: a PC can do it by itself, and paired again it waits like
/// before.
#[tokio::test(flavor = "multi_thread")]
async fn a_resting_phone_still_rests_when_its_pc_is_paired_again() {
    use nectarlink_core::unlock::{MAX_FAILURES, PC};

    let (pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Declines;
    for _ in 0..MAX_FAILURES {
        assert!(matches!(pc.node.unlock_password(phone_id, UNLOCK_SID).await, Err(Error::Denied)));
    }
    *phone.platform.unlock_answer.lock().unwrap() = FakeKeystore::Works;

    // Restarted, the PC has lost its own count.
    pc.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = pc;
    drop(old_node);
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    pc.node.update_power(PowerLevel::NotApplicable, vec!["media.control".into(), PC.into()]).await;
    wait_online_after_start(&mut pc, phone_id).await;
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    wait_for(&mut phone, "PC unpaired", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    pair_qr(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    unlock_enroll(&pc, phone_id).await;
    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    let r = unlock_when_local(&pc, phone_id).await;
    assert!(matches!(r, Err(Error::Unsupported)), "{:?}", r.err());
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked, "the resting phone didn't ask");
}

/// Turned off on the phone while the PC is away: the PC drops its sealed
/// password as soon as they connect again, without trying to unlock.
#[tokio::test(flavor = "multi_thread")]
async fn unlocking_turned_off_on_an_away_phone_reaches_the_pc_later() {
    use nectarlink_core::unlock::FORGET_UNLOCK;

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    eventually("the phone keeps the forget for later", || {
        phone.node.debug_unlock_forgets_owed(&pc_id) == vec![(FORGET_UNLOCK.to_owned(), None)]
    })
    .await;
    assert_eq!(pc.node.unlock_users(phone_id).unwrap().len(), 1, "the PC hasn't heard yet");

    let asked = phone.platform.unlock_asks.lock().unwrap().len();
    rejoin(&mut pc, &mut phone).await;
    eventually("the PC drops the sealed password", || pc.node.unlock_users(phone_id).unwrap().is_empty())
        .await;
    eventually("sent once", || phone.node.debug_unlock_forgets_owed(&pc_id).is_empty()).await;
    assert_eq!(phone.platform.unlock_asks.lock().unwrap().len(), asked);
}

/// A user forgotten on the PC while the phone is away: the phone drops that
/// key when it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_forgotten_while_the_phone_is_away_is_forgotten_there_later() {
    use nectarlink_core::unlock::FORGET_UNLOCK;

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    pc.node.unlock_forget(phone_id, Some(UNLOCK_SID)).await.unwrap();
    assert!(pc.node.unlock_users(phone_id).unwrap().is_empty());
    assert_eq!(
        pc.node.debug_unlock_forgets_owed(&phone_id),
        vec![(FORGET_UNLOCK.to_owned(), Some(UNLOCK_SID.to_owned()))]
    );
    assert!(phone.platform.unlock_forgotten.lock().unwrap().is_empty());

    rejoin(&mut pc, &mut phone).await;
    let forgot = || {
        phone
            .platform
            .unlock_forgotten
            .lock()
            .unwrap()
            .iter()
            .any(|(pc, user)| *pc == pc_id && user.as_deref() == Some(UNLOCK_SID))
    };
    eventually("the phone drops the key", forgot).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "sent once");
}

/// A forget that couldn't be sent, then the same user set up again before
/// the phone reconnects: the old forget must not drop the new key.
#[tokio::test(flavor = "multi_thread")]
async fn a_forget_that_wasnt_sent_doesnt_undo_a_new_enrollment() {
    use nectarlink_core::unlock::FORGET_UNLOCK;

    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.debug_unlock_forget_unsent(&phone_id, FORGET_UNLOCK, Some(UNLOCK_SID), true).unwrap();
    assert!(pc.node.unlock_users(phone_id).unwrap().is_empty());
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id).len(), 1);

    unlock_enroll(&pc, phone_id).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "the new enrollment replaces it");

    part(&mut pc, &mut phone).await;
    rejoin(&mut pc, &mut phone).await;
    let got = unlock_when_local(&pc, phone_id).await.unwrap();
    assert_eq!(got.expose(), b"pw");
    // Nothing to wait on for a forget that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !phone.platform.unlock_forgotten.lock().unwrap().iter().any(|(pc, _)| *pc == pc_id),
        "the phone was never told to drop the new key"
    );
}

/// The same for Linux unlock: turned off on the PC while the phone is away,
/// the phone drops its keys when it's back; a lost forget followed by a new
/// enrollment leaves the new key alone.
#[tokio::test(flavor = "multi_thread")]
async fn linux_unlock_forgets_reach_an_away_phone_later() {
    use nectarlink_core::unlock::{FORGET_LINUX, FORGET_UNLOCK};
    use nectarlink_protocol::messages::linux_unlock::{CAP_KEY, CAP_PC};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[CAP_KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let enroll = || async {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let r = pc.node.linux_unlock_enroll(phone_id, 1000, "bee").await;
            if r.is_ok() {
                break;
            }
            assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    enroll().await;

    // Lost on the way, then set up again: the new key stays.
    pc.node.debug_unlock_forget_unsent(&phone_id, FORGET_LINUX, Some("1000"), true).unwrap();
    enroll().await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "the new enrollment replaces it");

    // Off on the PC while the phone is away.
    part(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone_id, "unlock", false).unwrap();
    eventually("the PC keeps the forget for later", || {
        pc.node.debug_unlock_forgets_owed(&phone_id)
            == vec![(FORGET_LINUX.to_owned(), None), (FORGET_UNLOCK.to_owned(), None)]
    })
    .await;
    assert!(!phone.platform.linux_unlock_keys.lock().unwrap().is_empty(), "the phone hasn't heard yet");

    rejoin(&mut pc, &mut phone).await;
    eventually("the phone drops its Linux keys", || {
        phone.platform.linux_unlock_keys.lock().unwrap().is_empty()
    })
    .await;
    eventually("sent once", || pc.node.debug_unlock_forgets_owed(&phone_id).is_empty()).await;
}

/// Turned off and straight back on, on either side while the other is away,
/// before anything in the background has run: nothing is owed, and the other
/// side isn't told to drop what's set up afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn unlocking_turned_off_and_straight_back_on_owes_nothing() {
    let (mut pc, mut phone) = unlock_enrolled().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    part(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone_id, "unlock", false).unwrap();
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", false).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty());
    assert!(phone.node.debug_unlock_forgets_owed(&pc_id).is_empty());
    // The background part of "off" has had its time: still nothing owed.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty());
    assert!(phone.node.debug_unlock_forgets_owed(&pc_id).is_empty());
    let forgotten = phone.platform.unlock_forgotten.lock().unwrap().len();

    // "Off" dropped the PC's sealed password; set up again once connected.
    assert!(pc.node.unlock_users(phone_id).unwrap().is_empty());
    rejoin(&mut pc, &mut phone).await;
    unlock_enroll(&pc, phone_id).await;
    // Nothing to wait on for a forget that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.node.unlock_users(phone_id).unwrap().len(), 1, "the phone sent no forget");
    assert_eq!(phone.platform.unlock_forgotten.lock().unwrap().len(), forgotten, "the PC sent no forget");
    let got = unlock_when_local(&pc, phone_id).await.unwrap();
    assert_eq!(got.expose(), b"pw");
}

/// An owed forget stays noted until the other side has it: a delivery cut
/// off half way leaves it for the next connection, and one whose forget was
/// dropped meanwhile (unlocking turned back on) doesn't bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn an_owed_forget_stays_until_delivered_and_isnt_brought_back() {
    use nectarlink_core::unlock::FORGET_LINUX;
    use nectarlink_protocol::messages::linux_unlock::{CAP_KEY, CAP_PC};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[CAP_KEY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    phone.node.set_device_toggle(pc_id, "unlock", true).unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = pc.node.linux_unlock_enroll(phone_id, 1000, "bee").await;
        if r.is_ok() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "never enrolled: {r:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let owed_1000 = vec![(FORGET_LINUX.to_owned(), Some("1000".to_owned()))];

    // Removed on the PC while the phone is away: noted, not an error.
    part(&mut pc, &mut phone).await;
    pc.node.linux_unlock_forget(phone_id, 1000).await.unwrap();
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id), owed_1000);

    // Back, the phone stalls removing it, and the connection drops: still owed.
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_forget_pause.lock().unwrap() = Some((started, wait_resume));
    rejoin(&mut pc, &mut phone).await;
    with_timeout("the phone started removing the key", wait_started).await.unwrap();
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id), owed_1000, "kept while on its way");
    part(&mut pc, &mut phone).await;
    resume.send(()).unwrap();
    // The stalled removal finishes after the connection dropped; nothing marks
    // that on the PC, so give it time to (wrongly) clear what is owed.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(pc.node.debug_unlock_forgets_owed(&phone_id), owed_1000, "kept when it didn't get through");

    // The next connection delivers it, once.
    rejoin(&mut pc, &mut phone).await;
    eventually("delivered", || pc.node.debug_unlock_forgets_owed(&phone_id).is_empty()).await;

    // Turned off on the PC; the phone stalls; turned back on; the connection
    // drops. The stalled delivery mustn't note the dropped forget again.
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let (resume, wait_resume) = std::sync::mpsc::channel();
    *phone.platform.linux_forget_pause.lock().unwrap() = Some((started, wait_resume));
    pc.node.set_device_toggle(phone_id, "unlock", false).unwrap();
    with_timeout("the phone started removing the keys", wait_started).await.unwrap();
    pc.node.set_device_toggle(phone_id, "unlock", true).unwrap();
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty());
    part(&mut pc, &mut phone).await;
    resume.send(()).unwrap();
    // The stalled removal finishes after the connection dropped; nothing marks
    // that on the PC, so give it time to (wrongly) bring the forget back.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pc.node.debug_unlock_forgets_owed(&phone_id).is_empty(), "not brought back");
}
