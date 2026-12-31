// SPDX-License-Identifier: MPL-2.0

use super::*;

/// A phone's texts, contacts and call log are for a PC: a paired tablet gets
/// none, although no switch is off, and the phone isn't even asked for them.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_tablet_gets_no_texts_calls_or_contacts() {
    use nectarlink_protocol::{Envelope, messages::types};
    let mut tablet = device("Tab", DeviceKind::Tablet).await;
    let caps = [nectarlink_core::SMS_READ, nectarlink_core::CONTACTS_READ, nectarlink_core::CALLS_LOG];
    let mut phone = device_with("Pixel", DeviceKind::Phone, &caps).await;
    pair_qr(&mut tablet, &mut phone).await;
    let phone_id = phone.node.device_id();
    // As an app that doesn't check what it's talking to would ask.
    for t in [types::SMS_THREADS, types::CONTACTS_LIST, types::CALL_LOG, types::PHOTOS_LIST] {
        let asked = tablet.node.request_for_test(phone_id, Envelope::empty(t));
        let answer = with_timeout("answer", asked).await;
        assert!(matches!(answer, Err(Error::Denied)), "{t}: {answer:?}");
    }
}

fn chat_notes(dev: &TestDevice, peer: nectarlink_core::DeviceId) -> Vec<(bool, String)> {
    let page = dev
        .node
        .timeline_page(&nectarlink_core::TimelineQuery {
            kind: Some(nectarlink_core::TimelineKind::Message),
            device: Some(peer),
            ..nectarlink_core::TimelineQuery::default()
        })
        .unwrap();
    page.entries.into_iter().map(|e| (e.incoming, e.detail)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_between_two_devices_sends_edits_and_deletes_notes() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let id = with_timeout("send", phone.node.send_chat(pc_id, "on my way".into())).await.expect("sent");
    let received = wait_for(&mut pc, "the note", |e| match e {
        NodeEvent::ChatReceived { device, id, text } if *device == phone_id => {
            Some((id.clone(), text.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(received, (id.clone(), "on my way".to_owned()));
    assert_eq!(chat_notes(&pc, phone_id), vec![(true, "on my way".to_owned())]);
    assert_eq!(chat_notes(&phone, pc_id), vec![(false, "on my way".to_owned())]);

    // Its writer changes it; the other device can't.
    let not_mine =
        with_timeout("edit someone else's", pc.node.edit_chat(phone_id, id.clone(), "hacked".into())).await;
    assert!(matches!(not_mine, Err(Error::NotFound)), "{not_mine:?}");
    with_timeout("edit", phone.node.edit_chat(pc_id, id.clone(), "on my way, 5 min".into()))
        .await
        .expect("edited");
    eventually("edit arrives", || chat_notes(&pc, phone_id) == vec![(true, "on my way, 5 min".to_owned())])
        .await;

    // Either deletes it, on both.
    with_timeout("delete", pc.node.delete_chat(phone_id, id.clone())).await.expect("deleted");
    assert!(chat_notes(&pc, phone_id).is_empty());
    eventually("delete arrives", || chat_notes(&phone, pc_id).is_empty()).await;
    let gone = with_timeout("gone", phone.node.delete_chat(pc_id, id)).await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");

    let empty = with_timeout("empty", phone.node.send_chat(pc_id, "  ".into())).await;
    assert!(matches!(empty, Err(Error::Protocol(_))), "{empty:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_backs_up_texts_once_both_allow_it_and_keeps_each_once() {
    use nectarlink_core::backup::{self, BackupSet, Counts, Vault};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[backup::SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[backup::READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Off by default on the PC: nothing is asked.
    assert!(matches!(pc.node.backup_list(phone_id, BackupSet::Sms, 0, 10).await, Err(Error::Denied)));
    pc.node.set_device_toggle(phone_id, backup::TOGGLE, true).unwrap();
    // And on the phone: it refuses.
    assert!(matches!(
        with_timeout("refused", pc.node.backup_list(phone_id, BackupSet::Sms, 0, 10)).await,
        Err(Error::Denied)
    ));
    phone.node.set_device_toggle(pc_id, backup::TOGGLE, true).unwrap();

    let mut vault = Vault::in_memory(&PlainKeyProtector).unwrap();
    let mut pages = 0;
    let report =
        with_timeout("backup", backup::run(&pc.node, phone_id, &mut vault, |_| pages += 1)).await.unwrap();
    assert_eq!(report.added, Counts { sms: 250, mms: 1, calls: 0 });
    assert_eq!(report.skipped, vec![BackupSet::Calls], "the phone may not read its call log");
    assert_eq!(report.unread, 1, "a part the phone couldn't read is said, and doesn't hold the message back");
    assert!(report.failed.is_empty());
    assert!(pages >= 3, "{pages}");
    assert!(vault.last_backup().unwrap().is_some());

    // The picture came in pieces and is whole; the unreadable part is kept without its bytes.
    let mut picture = None;
    vault
        .for_each(BackupSet::Mms, |id, item| {
            assert_eq!(item.parts.len(), 3);
            assert!(item.parts[1].data && !item.parts[2].data);
            picture = Some(*id);
            Ok(())
        })
        .unwrap();
    let picture = picture.unwrap();
    let bytes = vault.part(&picture, 1).unwrap().unwrap();
    assert_eq!(bytes.len(), 700 * 1024);
    assert!(bytes.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
    assert_eq!(vault.part(&picture, 2).unwrap(), None);

    // A second backup keeps nothing twice.
    let again = with_timeout("again", backup::run(&pc.node, phone_id, &mut vault, |_| {})).await.unwrap();
    assert_eq!(again.added, Counts::default());
    assert_eq!(vault.counts().unwrap(), Counts { sms: 250, mms: 1, calls: 0 });
    assert_eq!(again.unread, 1, "still not readable");

    // The part can be read now (the phone was only busy): the next backup fills it in.
    phone.platform.backup_part_back.store(true, std::sync::atomic::Ordering::Relaxed);
    let filled = with_timeout("filled", backup::run(&pc.node, phone_id, &mut vault, |_| {})).await.unwrap();
    assert_eq!((filled.added, filled.unread), (Counts::default(), 0));
    assert_eq!(vault.part(&picture, 2).unwrap().as_deref(), Some(&b"\x89PNG"[..]));
    let whole = |vault: &Vault| {
        let mut whole = false;
        vault
            .for_each(BackupSet::Mms, |_, item| {
                whole = item.parts[2].data;
                Ok(())
            })
            .unwrap();
        whole
    };
    assert!(whole(&vault));

    // Texts failing don't stop picture messages, and the last backup's time stays.
    phone.platform.backup_texts_fail.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut fresh = Vault::in_memory(&PlainKeyProtector).unwrap();
    let partly =
        with_timeout("texts failing", backup::run(&pc.node, phone_id, &mut fresh, |_| {})).await.unwrap();
    assert_eq!(partly.failed, vec![BackupSet::Sms]);
    assert_eq!(partly.added, Counts { sms: 0, mms: 1, calls: 0 });
    assert!(!partly.complete());
    assert_eq!(fresh.last_backup().unwrap(), None, "not a whole backup");
    phone.platform.backup_texts_fail.store(false, std::sync::atomic::Ordering::Relaxed);

    // Texts also need Messages on at the phone.
    phone.node.set_device_toggle(pc_id, "messages", false).unwrap();
    let without =
        with_timeout("without texts", backup::run(&pc.node, phone_id, &mut vault, |_| {})).await.unwrap();
    assert_eq!(without.skipped, vec![BackupSet::Sms, BackupSet::Mms, BackupSet::Calls]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_backs_up_contacts_once_both_allow_it_and_reads_them_only_when_they_changed() {
    use nectarlink_core::backup;
    use std::sync::atomic::Ordering::Relaxed;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[backup::CONTACTS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[backup::CONTACTS]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.platform.backup_people.store(250, Relaxed);

    // Off by default on both sides, and the texts' switch doesn't count for it.
    pc.node.set_device_toggle(phone_id, backup::TOGGLE, true).unwrap();
    phone.node.set_device_toggle(pc_id, backup::TOGGLE, true).unwrap();
    assert!(matches!(pc.node.backup_contacts(phone_id, 0, None).await, Err(Error::Denied)));
    pc.node.set_device_toggle(phone_id, backup::CONTACTS_TOGGLE, true).unwrap();
    assert!(matches!(
        with_timeout("refused", pc.node.backup_contacts(phone_id, 0, None)).await,
        Err(Error::Denied)
    ));
    phone.node.set_device_toggle(pc_id, backup::CONTACTS_TOGGLE, true).unwrap();

    let mut pages = 0;
    let book = with_timeout("contacts", backup::read_contacts(&pc.node, phone_id, None, |_| pages += 1))
        .await
        .unwrap()
        .expect("a first backup reads them");
    assert_eq!((book.cards.len(), book.left_out), (249, 1), "one couldn't be read, and is said");
    assert!(pages >= 3, "{pages}");
    let vcf = String::from_utf8(book.to_vcf()).unwrap();
    assert!(vcf.starts_with("BEGIN:VCARD\r\nFN:P1\r\n") && vcf.contains("\r\nFN:P250\r\n"));

    // Nothing changed: the phone says so and reads nobody.
    let read = phone.platform.backup_cards_read.load(Relaxed);
    let again =
        with_timeout("again", backup::read_contacts(&pc.node, phone_id, book.mark.clone(), |_| {})).await;
    assert_eq!(again.unwrap(), None);
    assert_eq!(phone.platform.backup_cards_read.load(Relaxed), read);
    phone.platform.backup_people.store(251, Relaxed);
    let changed =
        with_timeout("changed", backup::read_contacts(&pc.node, phone_id, book.mark.clone(), |_| {})).await;
    assert_eq!(changed.unwrap().map(|b| b.cards.len()), Some(250));

    // Without Android's permission, or with Contacts off at the phone, there's nothing to read.
    phone.platform.backup_people.store(0, Relaxed);
    let not_allowed = with_timeout("no permission", pc.node.backup_contacts(phone_id, 0, None)).await;
    assert!(matches!(not_allowed, Err(Error::Unsupported)), "{not_allowed:?}");
    phone.node.set_device_toggle(pc_id, "contacts", false).unwrap();
    let off = with_timeout("contacts off", pc.node.backup_contacts(phone_id, 0, None)).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
}

/// Every conversation, however old, a page at a time, with two of each date; those with somebody;
/// and what a phone that only lists its latest says.
#[tokio::test(flavor = "multi_thread")]
async fn older_conversations_come_page_by_page_and_all_texts_are_searched() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::SMS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::SMS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone.platform.many_conversations.store(150, std::sync::atomic::Ordering::Relaxed);

    let first = with_timeout("latest", pc.node.sms_threads(phone_id, 60)).await.unwrap();
    assert_eq!(first.len(), 60);
    let after = |t: &nectarlink_core::SmsThread| nectarlink_core::SmsPlace { date: t.date, id: t.id.clone() };
    let place = after(&first[59]);
    let somebody = vec!["+15550900".to_owned()];
    // An older app would answer with its latest again: it isn't asked.
    let old = with_timeout("older", pc.node.sms_threads_before(phone_id, place.clone(), 60)).await;
    assert!(matches!(old, Err(Error::Unsupported)), "{old:?}");
    let old = with_timeout("with", pc.node.sms_threads_with(phone_id, somebody.clone())).await;
    assert!(matches!(old, Err(Error::Unsupported)), "{old:?}");
    let old = with_timeout("search", pc.node.sms_search(phone_id, "at".into(), None, 60)).await;
    assert!(matches!(old, Err(Error::Unsupported)), "{old:?}");

    let caps = vec![nectarlink_core::SMS_READ.into(), nectarlink_core::SMS_HISTORY.into()];
    phone.node.update_power(PowerLevel::NotApplicable, caps).await;
    let mut all = first;
    let mut place = place;
    // A page ends between the two of a date: neither is left out, nor given twice.
    for (limit, more) in [(59, 59), (60, 31), (60, 0)] {
        let page = loop {
            match with_timeout("page", pc.node.sms_threads_before(phone_id, place.clone(), limit)).await {
                Ok(page) => break page,
                // Until the PC has heard what the phone offers now.
                Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
                Err(e) => panic!("{e}"),
            }
        };
        assert_eq!(page.len(), more);
        all.extend(page);
        place = after(all.last().unwrap());
    }
    let mut ids: Vec<&str> = all.iter().map(|t| t.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!((all.len(), ids.len()), (150, 150));

    let theirs = with_timeout("with", pc.node.sms_threads_with(phone_id, somebody)).await.unwrap();
    assert_eq!(theirs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["900"]);
    let nobody = pc.node.sms_threads_with(phone_id, vec!["+15551".into()]);
    assert!(with_timeout("nobody", nobody).await.unwrap().is_empty());

    // A search goes on from its last message, until nothing comes.
    let search = |before| pc.node.sms_search(phone_id, "at 9".into(), before, 6);
    let first = with_timeout("search", search(None)).await.unwrap();
    assert_eq!(first.found.iter().map(|f| f.date).collect::<Vec<_>>(), [99, 98, 97, 96, 95, 94]);
    assert_eq!((first.threads.len(), first.found[0].text.as_str()), (1, "at 99"));
    let next = with_timeout("more", search(first.found.last().map(|f| f.place()))).await.unwrap();
    assert_eq!(next.found.iter().map(|f| f.date).collect::<Vec<_>>(), [93, 92, 91, 90, 9]);
    let end = with_timeout("end", search(next.found.last().map(|f| f.place()))).await.unwrap();
    assert_eq!(end, Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_reads_and_sends_texts_through_the_phone() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::SMS_SHOW]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::SMS_READ, nectarlink_core::SMS_SEND])
            .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let threads = with_timeout("threads", pc.node.sms_threads(phone_id, 3)).await.unwrap();
    assert_eq!(threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["0", "1", "2"]);

    // Paging back through a conversation.
    let latest = pc.node.sms_messages(phone_id, "1".into(), None, 10).await.unwrap();
    assert_eq!((latest[0].date, latest.len()), (99, 10));
    let older = pc.node.sms_messages(phone_id, "1".into(), Some(latest[9].date), 10).await.unwrap();
    assert_eq!(older[0].date, 89);

    let (mime, data) = pc.node.sms_part(phone_id, "p1".into()).await.unwrap();
    assert_eq!((mime.as_str(), data.as_slice()), ("image/jpeg", [1u8, 2, 3].as_slice()));

    pc.node.sms_send(phone_id, vec!["+15550100".into()], "On my way".into()).await.unwrap();
    assert_eq!(
        *phone.platform.texts.lock().unwrap(),
        [(vec!["+15550100".to_owned()], "On my way".to_owned())]
    );
    assert!(matches!(pc.node.sms_send(phone_id, vec![], "x".into()).await, Err(Error::Protocol(_))));

    // A phone that doesn't list its SIMs has none to pick, and a SIM named
    // anyway isn't sent: it texts on its default (#474).
    assert_eq!(with_timeout("no sims", pc.node.sms_sims(phone_id)).await.unwrap(), Default::default());
    let on_sim = |sim: &str| {
        pc.node.send_sms_on(phone_id, vec!["+15550100".into()], "Hi".into(), Vec::new(), Some(sim.into()))
    };
    with_timeout("text on a sim", on_sim("2")).await.unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last().map(|t| t.1.as_str()), Some("Hi"));

    // With `sms.sims`, the PC sees them and the phone texts on the one picked.
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
            ],
        )
        .await;
    let sims = loop {
        let sims = with_timeout("sims", pc.node.sms_sims(phone_id)).await.unwrap();
        if !sims.sims.is_empty() {
            break sims;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!((sims.sims.len(), sims.default.as_deref()), (2, Some("1")));
    with_timeout("text on sim 2", on_sim("2")).await.unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last().map(|t| t.1.as_str()), Some("Hi on 2"));

    // A group text (#720): never through a phone without `sms.group`, which
    // would text each number, and several numbers without `group` are still
    // a text to each, as before.
    let two = || vec!["+15550100".to_owned(), "+15550199".to_owned()];
    let texts_before = phone.platform.texts.lock().unwrap().len();
    assert!(!pc.node.peer_sends_group_sms(phone_id));
    let refused = pc.node.send_group_sms(phone_id, two(), "Dinner?".into(), Vec::new(), None).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert_eq!(phone.platform.texts.lock().unwrap().len(), texts_before, "nothing reached the phone");
    with_timeout("each", pc.node.send_sms_on(phone_id, two(), "Each".into(), Vec::new(), None))
        .await
        .unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last(), Some(&(two(), "Each".to_owned())));

    // Marking a conversation read is only for a phone that offers it.
    assert!(matches!(pc.node.sms_mark_read(phone_id, "3".into()).await, Err(Error::Unsupported)));
    assert!(phone.platform.marked_read.lock().unwrap().is_empty());
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
                nectarlink_core::SMS_MARK_READ.into(),
            ],
        )
        .await;
    loop {
        match with_timeout("mark read", pc.node.sms_mark_read(phone_id, "3".into())).await {
            Ok(()) => break,
            Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(e) => panic!("can't mark read: {e:?}"),
        }
    }
    assert_eq!(*phone.platform.marked_read.lock().unwrap(), ["3"]);

    // With `sms.group`, one group text on the SIM picked; one number alone is
    // a plain text.
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
                nectarlink_core::SMS_MARK_READ.into(),
                nectarlink_core::SMS_GROUP.into(),
            ],
        )
        .await;
    loop {
        match with_timeout(
            "group",
            pc.node.send_group_sms(phone_id, two(), "Dinner?".into(), Vec::new(), Some("2".into())),
        )
        .await
        {
            Ok(()) => break,
            Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(e) => panic!("no group text: {e:?}"),
        }
    }
    assert!(pc.node.peer_sends_group_sms(phone_id));
    assert_eq!(phone.platform.texts.lock().unwrap().last(), Some(&(two(), "group: Dinner? on 2".to_owned())));
    let alone = vec!["+15550100".to_owned()];
    with_timeout(
        "alone",
        pc.node.send_group_sms(phone_id, alone.clone(), "Just you".into(), Vec::new(), None),
    )
    .await
    .unwrap();
    assert_eq!(phone.platform.texts.lock().unwrap().last(), Some(&(alone, "Just you".to_owned())));

    // A conversation is a number: nothing else goes to the phone.
    assert!(matches!(pc.node.sms_mark_read(phone_id, "3 OR 1=1".into()).await, Err(Error::Protocol(_))));
    assert_eq!(phone.platform.marked_read.lock().unwrap().len(), 1);

    // Marking unread and deleting are offered on their own: a phone that offers neither
    // (the helper isn't running) is asked for nothing.
    assert!(matches!(pc.node.sms_mark_unread(phone_id, "3".into(), None).await, Err(Error::Unsupported)));
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec![], Some(1_700_000_000_000)).await,
        Err(Error::Unsupported)
    ));
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                nectarlink_core::SMS_READ.into(),
                nectarlink_core::SMS_SEND.into(),
                nectarlink_core::SMS_SIMS.into(),
                nectarlink_core::SMS_MARK_READ.into(),
                nectarlink_core::SMS_MARK_UNREAD.into(),
                nectarlink_core::SMS_DELETE.into(),
            ],
        )
        .await;
    loop {
        match with_timeout("mark unread", pc.node.sms_mark_unread(phone_id, "3".into(), Some("mms:9".into())))
            .await
        {
            Ok(()) => break,
            Err(Error::Unsupported) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            Err(e) => panic!("can't mark unread: {e:?}"),
        }
    }
    pc.node.sms_mark_unread(phone_id, "3".into(), None).await.unwrap();
    assert_eq!(
        *phone.platform.marked_unread.lock().unwrap(),
        [("3".to_owned(), Some("mms:9".to_owned())), ("3".to_owned(), None)]
    );
    pc.node.sms_delete(phone_id, "4".into(), vec!["sms:7".into(), "mms:8".into()], None).await.unwrap();
    // A whole conversation, as far as the PC showed it.
    pc.node.sms_delete(phone_id, "5".into(), vec![], Some(1_700_000_000_000)).await.unwrap();
    // A whole conversation without that bound is never sent.
    assert!(matches!(pc.node.sms_delete(phone_id, "3".into(), vec![], None).await, Err(Error::Protocol(_))));
    // Nor named messages with one.
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec!["sms:7".into()], Some(1_700_000_000_000)).await,
        Err(Error::Protocol(_))
    ));
    assert_eq!(
        *phone.platform.deleted.lock().unwrap(),
        [
            ("4".to_owned(), vec!["sms:7".to_owned(), "mms:8".to_owned()], None),
            ("5".to_owned(), vec![], Some(1_700_000_000_000)),
        ]
    );
    // Only numbers reach the phone, and the PC never sends anything else.
    for bad in ["3 OR 1=1", "", "3;reboot"] {
        assert!(matches!(pc.node.sms_mark_unread(phone_id, bad.into(), None).await, Err(Error::Protocol(_))));
        assert!(matches!(
            pc.node.sms_delete(phone_id, bad.into(), vec![], Some(1_700_000_000_000)).await,
            Err(Error::Protocol(_))
        ));
    }
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec!["sms:1) OR (1=1".into()], None).await,
        Err(Error::Protocol(_))
    ));
    assert_eq!(phone.platform.deleted.lock().unwrap().len(), 2);
    // A phone whose messages refuse the delete says so, and the PC hears it as a failure.
    phone.platform.delete_refused.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        pc.node.sms_delete(phone_id, "3".into(), vec![], Some(1_700_000_000_000)).await,
        Err(Error::Protocol(_))
    ));
    phone.platform.delete_refused.store(false, std::sync::atomic::Ordering::Relaxed);

    // The phone says what changed.
    phone.node.sms_changed(Some("1".into())).await;
    let changed = wait_for(&mut pc, "a change", |e| match e {
        NodeEvent::SmsChanged { device, thread } if *device == phone_id => Some(thread.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed.as_deref(), Some("1"));

    // The phone's user turned messages off for this PC.
    phone.node.set_device_toggle(pc_id, "messages", false).unwrap();
    assert!(matches!(pc.node.sms_threads(phone_id, 3).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_show_on_the_pc_which_can_answer_them() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let ringing = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: Some("+15550100".into()),
        name: Some("Sam".into()),
        photo: Some(vec![0xff, 0xd8]),
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    // The call in `state` (a PC that just connected may hear the earlier
    // one again).
    async fn next_call(pc: &mut TestDevice, phone_id: nectarlink_core::DeviceId, state: &str) -> CallState {
        wait_for(pc, state, |e| match e {
            NodeEvent::Call { device, call } if *device == phone_id && call.state == state => {
                Some(call.clone())
            }
            _ => None,
        })
        .await
    }

    phone.node.call_changed(ringing.clone()).await.unwrap();
    assert_eq!(next_call(&mut pc, phone_id, "ringing").await, ringing);
    with_timeout("answer", pc.node.call_command(phone_id, "c1".into(), CallCommand::Answer)).await.unwrap();
    assert_eq!(*phone.platform.calls.lock().unwrap(), [("c1".to_owned(), CallCommand::Answer)]);
    // Only the call in progress.
    assert!(matches!(
        pc.node.call_command(phone_id, "c0".into(), CallCommand::Decline).await,
        Err(Error::NotFound)
    ));

    let active = CallState { state: "active".into(), photo: None, ..ringing.clone() };
    phone.node.call_changed(active.clone()).await.unwrap();
    next_call(&mut pc, phone_id, "active").await;
    // An answered call doesn't ring anymore, but can be hung up.
    assert!(matches!(
        pc.node.call_command(phone_id, "c1".into(), CallCommand::Silence).await,
        Err(Error::NotFound)
    ));
    // The volume works on any phone; mute needs one that controls the call.
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Volume(true)).await.unwrap();
    assert!(matches!(
        pc.node.call_command(phone_id, "c1".into(), CallCommand::Mute(true)).await,
        Err(Error::Unsupported)
    ));
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                "media.control".into(),
                nectarlink_core::CALLS_STATE.into(),
                nectarlink_core::CALLS_CONTROL.into(),
                nectarlink_core::CALLS_IN_CALL.into(),
            ],
        )
        .await;
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Mute(true)).await.unwrap();
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Dtmf('5')).await.unwrap();
    let seen: Vec<CallCommand> = phone.platform.calls.lock().unwrap().iter().map(|(_, c)| *c).collect();
    assert_eq!(seen[1..], [CallCommand::Volume(true), CallCommand::Mute(true), CallCommand::Dtmf('5')]);
    pc.node.call_command(phone_id, "c1".into(), CallCommand::Decline).await.unwrap();

    let ended = CallState { state: "ended".into(), ..active };
    phone.node.call_changed(ended).await.unwrap();
    next_call(&mut pc, phone_id, "ended").await;
    assert!(matches!(
        pc.node.call_command(phone_id, "c1".into(), CallCommand::Decline).await,
        Err(Error::NotFound)
    ));

    // The phone's user turned calls off for this PC.
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    phone.node.call_changed(CallState { id: "c2".into(), ..ringing }).await.unwrap();
    assert!(matches!(
        pc.node.call_command(phone_id, "c2".into(), CallCommand::Answer).await,
        Err(Error::Denied)
    ));
}

/// #1348: a call whose end never reached the PC (the link dropped while it
/// ended) doesn't stay on the PC: hanging it up ends it there, and so does
/// the phone saying it has no call when it connects again.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_whose_end_was_lost_ends_on_the_pc() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let active = |id: &str| CallState {
        id: id.into(),
        state: "active".into(),
        incoming: true,
        number: Some("+15550100".into()),
        name: Some("Sam".into()),
        photo: None,
        missed: false,
        since: Some(1),
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    async fn next_call(pc: &mut TestDevice, phone_id: nectarlink_core::DeviceId, state: &str) -> CallState {
        wait_for(pc, state, |e| match e {
            NodeEvent::Call { device, call } if *device == phone_id && call.state == state => {
                Some(call.clone())
            }
            _ => None,
        })
        .await
    }

    // The call ends on the phone while its end can't reach the PC.
    phone.node.call_changed(active("c1")).await.unwrap();
    next_call(&mut pc, phone_id, "active").await;
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    phone.node.call_changed(CallState { state: "ended".into(), ..active("c1") }).await.unwrap();
    phone.node.set_device_toggle(pc_id, "calls", true).unwrap();
    // The phone has no such call: hanging up ends it on the PC.
    assert!(matches!(
        with_timeout("hang up", pc.node.call_command(phone_id, "c1".into(), CallCommand::Decline)).await,
        Err(Error::NotFound)
    ));
    let ended = next_call(&mut pc, phone_id, "ended").await;
    assert_eq!((ended.id.as_str(), ended.missed), ("c1", false));

    // Another call, and the phone goes away while it ends: it restarts with no call.
    phone.node.call_changed(active("c2")).await.unwrap();
    next_call(&mut pc, phone_id, "active").await;
    phone.node.shutdown().await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    wait_online_after_start(&mut phone, pc_id).await;
    // Connected again, it says it has no call: the one the PC knew of is over.
    let ended = next_call(&mut pc, phone_id, "ended").await;
    assert_eq!(ended.id, "c2");
}

/// A phone call that rings and ends during an app's call ends only itself: the
/// phone says the app's call goes on, and the PC can still end it.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_call_that_ends_leaves_the_apps_call() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_STATE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let in_app = CallState {
        id: "app:1".into(),
        state: "active".into(),
        incoming: true,
        number: None,
        name: Some("Sam".into()),
        photo: None,
        missed: false,
        since: Some(1),
        controls: None,
        app: Some("WhatsApp".into()),
        quiet: None,
        silenced: false,
    };
    let own = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        name: Some("Ada".into()),
        since: None,
        app: None,
        ..in_app.clone()
    };
    for call in [in_app.clone(), own.clone(), CallState { state: "ended".into(), missed: true, ..own }] {
        phone.node.call_changed(call).await.unwrap();
    }
    let mut seen: Vec<String> = Vec::new();
    // Until the app's call is said again after the phone's own ended.
    while !(seen.last().is_some_and(|call| call == "app:1 active")
        && seen.iter().any(|call| call == "c1 ended"))
    {
        let call = wait_for(&mut pc, "a call", |e| match e {
            NodeEvent::Call { device, call } if *device == phone_id => Some(call.clone()),
            _ => None,
        })
        .await;
        seen.push(format!("{} {}", call.id, call.state));
    }
    // What goes on is said once more as the PC connects, which can fall between any two of them.
    let mut first = seen.clone();
    let mut said = std::collections::HashSet::new();
    first.retain(|call| said.insert(call.clone()));
    assert_eq!(first, ["app:1 active", "c1 ringing", "c1 ended"], "{seen:?}");

    with_timeout("end", pc.node.call_command(phone_id, "app:1".into(), CallCommand::Decline)).await.unwrap();
    let asked: Vec<String> = phone.platform.calls.lock().unwrap().iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(asked, ["app:1"]);
}

/// A call in an app (#434): the phone reports it with the app's name, and a
/// PC answers and ends it without the phone offering control of its own
/// calls; a phone call's mute, keypad and silence don't apply.
#[tokio::test(flavor = "multi_thread")]
async fn app_calls_are_answered_without_phone_call_control() {
    use nectarlink_core::{CallCommand, CallState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    // Only calls.state: no permission to control phone calls.
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_STATE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let ringing = CallState {
        id: "app:1".into(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: Some("Sam".into()),
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: Some("WhatsApp".into()),
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(ringing.clone()).await.unwrap();
    let seen = wait_for(&mut pc, "the app call", |e| match e {
        NodeEvent::Call { device, call } if *device == phone_id => Some(call.clone()),
        _ => None,
    })
    .await;
    assert_eq!(seen.app.as_deref(), Some("WhatsApp"));

    for refused in [CallCommand::Silence, CallCommand::Mute(true), CallCommand::Dtmf('1')] {
        assert!(
            matches!(pc.node.call_command(phone_id, "app:1".into(), refused).await, Err(Error::Unsupported)),
            "{refused:?}"
        );
    }
    with_timeout("answer", pc.node.call_command(phone_id, "app:1".into(), CallCommand::Answer))
        .await
        .unwrap();
    phone
        .node
        .call_changed(CallState { state: "active".into(), since: Some(1), ..ringing.clone() })
        .await
        .unwrap();
    pc.node.call_command(phone_id, "app:1".into(), CallCommand::Volume(false)).await.unwrap();
    pc.node.call_command(phone_id, "app:1".into(), CallCommand::Decline).await.unwrap();
    let seen: Vec<CallCommand> = phone.platform.calls.lock().unwrap().iter().map(|(_, c)| *c).collect();
    assert_eq!(seen, [CallCommand::Answer, CallCommand::Volume(false), CallCommand::Decline]);

    // A phone call on the same phone still needs call control.
    phone
        .node
        .call_changed(CallState { id: "c9".into(), number: Some("+15550100".into()), app: None, ..ringing })
        .await
        .unwrap();
    assert!(matches!(
        pc.node.call_command(phone_id, "c9".into(), CallCommand::Answer).await,
        Err(Error::Unsupported)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn call_log_and_dial_work_and_respect_permissions_and_toggles() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_LOG]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let page1 = with_timeout("call log page 1", pc.node.call_log(phone_id, None, 3)).await.unwrap();
    assert_eq!(page1.len(), 3);
    assert_eq!((&*page1[0].id, &*page1[0].direction, page1[0].date), ("log:4", "incoming", 4));
    assert_eq!(page1[0].photo.as_deref(), Some(&[0xff, 0xd8][..]));
    // Entry 3 had an oversized photo: kept without its photo.
    assert_eq!((&*page1[1].id, &*page1[1].direction, page1[1].photo.as_ref()), ("log:3", "rejected", None));
    assert_eq!((&*page1[2].id, &*page1[2].direction), ("log:2", "missed"));

    let page2 = with_timeout("call log page 2", pc.node.call_log(phone_id, Some(2), 3)).await.unwrap();
    assert_eq!(page2.iter().map(|e| e.date).collect::<Vec<_>>(), [1, 0]);

    phone.node.call_log_changed().await;
    wait_for(&mut pc, "call log changed", |e| match e {
        NodeEvent::CallLogChanged { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Without `call.dial` on the phone, dialing from the PC is refused as unsupported.
    assert!(matches!(pc.node.call_dial(phone_id, "+15550100".into(), None).await, Err(Error::Unsupported)));

    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                "media.control".into(),
                nectarlink_core::CALLS_LOG.into(),
                nectarlink_core::CALLS_DIAL.into(),
            ],
        )
        .await;
    wait_for(&mut pc, "call.dial unlocked", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("calls.dial") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    with_timeout("dial", pc.node.call_dial(phone_id, "+15550100".into(), None)).await.unwrap();
    assert_eq!(*phone.platform.dialed.lock().unwrap(), ["+15550100"]);

    // A phone that doesn't list its SIMs has none to pick, and a SIM the PC
    // names anyway isn't sent: it dials on its own default.
    assert_eq!(with_timeout("no sims", pc.node.call_sims(phone_id)).await.unwrap(), Default::default());
    with_timeout("dial on a sim", pc.node.call_dial(phone_id, "+15550101".into(), Some("2".into())))
        .await
        .unwrap();
    assert_eq!(phone.platform.dialed.lock().unwrap().last().map(String::as_str), Some("+15550101"));

    // With `call.sims`, the PC sees the SIMs and the phone dials on the one picked.
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec![
                "media.control".into(),
                nectarlink_core::CALLS_LOG.into(),
                nectarlink_core::CALLS_DIAL.into(),
                nectarlink_core::CALLS_SIMS.into(),
            ],
        )
        .await;
    let sims = loop {
        let sims = with_timeout("sims", pc.node.call_sims(phone_id)).await.unwrap();
        if !sims.sims.is_empty() {
            break sims;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!(
        sims.sims.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(),
        ["SIM 1 · Airtel", "SIM 2 · Jio"]
    );
    with_timeout("dial on sim 2", pc.node.call_dial(phone_id, "+15550102".into(), Some("2".into())))
        .await
        .unwrap();
    assert_eq!(phone.platform.dialed.lock().unwrap().last().map(String::as_str), Some("+15550102 on 2"));

    // Turning `calls` off for this PC blocks both call log and dialing.
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    assert!(matches!(pc.node.call_log(phone_id, None, 3).await, Err(Error::Denied)));
    assert!(matches!(pc.node.call_dial(phone_id, "+15550100".into(), None).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn contacts_list_search_page_and_respect_permissions_and_toggles() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CONTACTS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Without `contacts.read` on the phone, listing contacts is unsupported.
    assert!(matches!(pc.node.contacts(phone_id, None, 0, 10).await, Err(Error::Unsupported)));

    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), nectarlink_core::CONTACTS_READ.into()],
        )
        .await;
    wait_for(&mut pc, "contacts.read unlocked", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == phone_id && m.state("contacts.read") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    let first_two = with_timeout("contacts page 1", pc.node.contacts(phone_id, None, 0, 2)).await.unwrap();
    assert_eq!(first_two.len(), 2);
    assert_eq!((&*first_two[0].name, first_two[0].starred), ("Sam Rivera", true));
    assert_eq!(first_two[0].photo.as_deref(), Some(&[0xff, 0xd8][..]));
    // Oversized photo on c2 was stripped rather than dropping the contact.
    assert_eq!((&*first_two[1].name, first_two[1].photo.as_ref()), ("Alex Chen", None));

    let rest = with_timeout("contacts page 2", pc.node.contacts(phone_id, None, 2, 10)).await.unwrap();
    assert_eq!(rest.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Jordan Patel", "Priya Nair"]);

    let searched = with_timeout("contacts search", pc.node.contacts(phone_id, Some("patel".into()), 0, 10))
        .await
        .unwrap();
    assert_eq!(searched.len(), 1);
    assert_eq!(searched[0].name, "Jordan Patel");

    phone.node.contacts_changed().await;
    wait_for(&mut pc, "contacts changed", |e| match e {
        NodeEvent::ContactsChanged { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // Turning `contacts` off for this PC refuses contact queries.
    phone.node.set_device_toggle(pc_id, "contacts", false).unwrap();
    assert!(matches!(pc.node.contacts(phone_id, None, 0, 10).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn messaging_style_notifications_populate_unified_chat_threads_and_reply() {
    use nectarlink_core::{NotificationChatMessage, NotificationConversation};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;

    let now_ms = 1_760_000_000_000i64;
    let mut wa_note = note("wa|maya", "com.whatsapp", "Maya Lin", true);
    wa_note.app_name = "WhatsApp".into();
    wa_note.when = now_ms - 60_000;
    wa_note.conversation = Some(NotificationConversation {
        v: 1,
        id: None,
        unnamed: false,
        title: "Maya Lin".into(),
        group: false,
        avatar: Some(vec![0xff, 0xd8, 1, 2]),
        messages: vec![
            NotificationChatMessage {
                sender: Some("Maya Lin".into()),
                text: "Are you free for a quick sync?".into(),
                time: now_ms - 120_000,
                self_sent: false,
                avatar: None,
            },
            NotificationChatMessage {
                sender: Some("Maya Lin".into()),
                text: "Sent over the deck too".into(),
                time: now_ms - 60_000,
                self_sent: false,
                avatar: None,
            },
        ],
    });

    phone.node.notification_posted(wa_note).await;
    let changed_thread = wait_for(&mut pc, "chat thread updated from notification", |e| match e {
        NodeEvent::SmsChanged { device, thread: Some(tid) }
            if *device == phone_id && tid.starts_with("chat:") =>
        {
            Some(tid.clone())
        }
        _ => None,
    })
    .await;

    let threads = pc.node.chat_threads(phone_id);
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].thread_id, changed_thread);
    assert_eq!(threads[0].app, "com.whatsapp");
    assert_eq!(threads[0].app_name, "WhatsApp");
    assert_eq!(threads[0].title, "Maya Lin");
    assert!(!threads[0].is_group);
    assert_eq!(threads[0].unread, 2);
    assert!(threads[0].can_reply());
    assert!(threads[0].app_icon.is_some());
    assert!(threads[0].avatar.is_some());

    let msgs = pc.node.chat_messages(phone_id, &changed_thread, 20);
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].text, "Sent over the deck too");
    assert_eq!(msgs[1].text, "Are you free for a quick sync?");

    // Reply directly from the unified conversation thread.
    with_timeout(
        "reply_chat_thread",
        pc.node.reply_chat_thread(phone_id, &changed_thread, "Give me 5 minutes!".into()),
    )
    .await
    .unwrap();
    assert_eq!(
        *phone.platform.actions.lock().unwrap(),
        vec![("wa|maya".into(), "0".into(), Some("Give me 5 minutes!".into()))]
    );

    let after_reply = pc.node.chat_thread(phone_id, &changed_thread).unwrap();
    assert_eq!(after_reply.unread, 0);
    assert_eq!(after_reply.snippet, "You: Give me 5 minutes!");
    let msgs = pc.node.chat_messages(phone_id, &changed_thread, 20);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0].text, "Give me 5 minutes!");
    assert!(msgs[0].self_sent);

    // Removing the notification disables inline reply while keeping local history.
    phone.node.notification_removed("wa|maya".into()).await;
    wait_for(&mut pc, "chat reply availability changed", |e| match e {
        NodeEvent::SmsChanged { device, thread: Some(tid) }
            if *device == phone_id && tid == &changed_thread =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut pc, "notification removed", |e| match e {
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id && key == "wa|maya" => Some(()),
        _ => None,
    })
    .await;
    let after_removed = pc.node.chat_thread(phone_id, &changed_thread).unwrap();
    assert!(!after_removed.can_reply());
    assert!(matches!(
        pc.node.reply_chat_thread(phone_id, &changed_thread, "Still there?".into()).await,
        Err(Error::NotFound)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn mms_image_attachments_send_over_sms_service() {
    use nectarlink_core::{SMS_MAX_ATTACHMENT_BYTES, SmsAttachment};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::SMS_SHOW]).await;
    let mut phone =
        device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::SMS_READ, nectarlink_core::SMS_SEND])
            .await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let jpeg = SmsAttachment { mime: "image/jpeg".into(), data: vec![0xff, 0xd8, 1, 2, 3, 4] };
    let png = SmsAttachment { mime: "image/png".into(), data: vec![0x89, b'P', b'N', b'G', 5, 6] };

    // Send MMS with both caption and a JPEG attachment.
    with_timeout(
        "send mms with caption",
        pc.node.send_sms_with_attachments(
            phone_id,
            vec!["+15550100".into()],
            "Check this out".into(),
            vec![jpeg.clone()],
        ),
    )
    .await
    .unwrap();

    // Send image-only MMS (empty body, PNG attachment).
    with_timeout(
        "send image-only mms",
        pc.node.send_sms_with_attachments(
            phone_id,
            vec!["+15550188".into()],
            String::new(),
            vec![png.clone()],
        ),
    )
    .await
    .unwrap();

    let sent = phone.platform.mms_sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].0, vec!["+15550100".to_owned()]);
    assert_eq!(sent[0].1, "Check this out");
    assert_eq!(sent[0].2, vec![jpeg.clone()]);
    assert_eq!(sent[1].0, vec!["+15550188".to_owned()]);
    assert_eq!(sent[1].1, "");
    assert_eq!(sent[1].2, vec![png.clone()]);

    // Unsupported MIME type is rejected as a protocol error; oversized or too many attachments return TooLarge.
    let bad_mime = SmsAttachment { mime: "application/x-executable".into(), data: vec![1, 2, 3] };
    assert!(matches!(
        pc.node
            .send_sms_with_attachments(phone_id, vec!["+15550100".into()], String::new(), vec![bad_mime])
            .await,
        Err(Error::Protocol(_))
    ));
    assert!(matches!(
        pc.node
            .send_sms_with_attachments(phone_id, vec!["+15550100".into()], String::new(), vec![jpeg, png])
            .await,
        Err(Error::TooLarge)
    ));
    let oversized =
        SmsAttachment { mime: "image/jpeg".into(), data: vec![0u8; SMS_MAX_ATTACHMENT_BYTES + 1] };
    assert!(matches!(
        pc.node
            .send_sms_with_attachments(phone_id, vec!["+15550100".into()], String::new(), vec![oversized])
            .await,
        Err(Error::TooLarge)
    ));
}
