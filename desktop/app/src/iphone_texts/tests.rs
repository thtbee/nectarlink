// SPDX-License-Identifier: GPL-3.0-or-later
//! The pretend iPhone's texts all the way to what the pages ask for.

use std::sync::mpsc::{Receiver, channel};

use nectarlink_iphone_texts::fake::{ADDRESS, Iphone};

use super::*;

const PHONE: DeviceId = DeviceId([5; 32]);
const WITHIN: Duration = Duration::from_secs(10);

struct Test {
    phones: Arc<Phones>,
    said: Receiver<News>,
}

impl Test {
    fn new(phone: &Iphone) -> Test {
        let (say, said) = channel();
        let say = Mutex::new(say);
        let iphone = phone.clone();
        let phones = Arc::new(Phones {
            all: Mutex::default(),
            reach: Box::new(move || Some(iphone.reach())),
            news: Box::new(move |_, what| {
                let _ = say.lock().unwrap().send(what);
            }),
        });
        let saved = Saved { device: PHONE.to_string(), address: ADDRESS.into(), texts: false, calls: false };
        phones.add(PHONE, saved);
        Test { phones, said }
    }

    fn until(&self, what: &str, done: impl Fn(&Test) -> bool) {
        let until = Instant::now() + WITHIN;
        while !done(self) {
            assert!(Instant::now() < until, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn parts(&self) -> (BridgePart, BridgePart) {
        self.phones.all()[&PHONE].parts()
    }

    fn hand(&self) -> Hand {
        Hand(self.phones.clone())
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        self.phones.remove(&PHONE);
    }
}

#[test]
fn the_pages_get_an_iphones_texts_like_any_phones() {
    let phone = Iphone::default();
    phone.knows("Anna M", &[("CELL", "+49 170 1234567")]);
    phone.gets("", "+491701234567", "Hello", "20261224T080000");
    phone.gets("", "+491701234567", "Are you there?", "20261224T080100");
    phone.gets("Bank", "72727", "Your code is 1", "20261223T080000");
    let t = Test::new(&phone);
    t.until("both work", |t| t.parts() == (BridgePart::On, BridgePart::On));
    let hand = t.hand();
    t.until("the texts, with names", |_| {
        hand.threads(PHONE, 10).first().is_some_and(|t| t.names == ["Anna M"])
    });
    let threads = hand.threads(PHONE, 10);
    assert_eq!(threads.len(), 2);
    assert_eq!((threads[0].snippet.as_str(), threads[0].unread), ("Are you there?", 2));
    // The core takes only digits for a conversation.
    assert!(threads.iter().all(|t| t.id.bytes().all(|b| b.is_ascii_digit()) && t.id.len() <= 18));
    let messages = hand.messages(PHONE, &threads[0].id, None, 10);
    assert_eq!(messages.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(), ["Are you there?", "Hello"]);
    assert!(messages.iter().all(|m| m.thread == threads[0].id));

    let sent = hand.send(PHONE, "0170 1234567".into(), "Yes".into()).blocking_recv();
    assert!(matches!(sent, Ok(Ok(()))));
    let latest = &hand.messages(PHONE, &threads[0].id, None, 1)[0];
    assert!(latest.outgoing && latest.body == "Yes" && latest.status.as_deref() == Some("sent"));
    let nobody = hand.send(PHONE, "Bank".into(), "x".into()).blocking_recv();
    assert!(matches!(nobody, Ok(Err(Error::Unsupported))), "a word is no number");

    hand.mark_read(PHONE, threads[0].id.clone());
    t.until("read there too", |_| phone.texts().iter().filter(|t| !t.read).count() == 1);
    assert!(t.said.try_iter().any(|n| n == News::Save), "it's kept that it worked");
}

#[test]
fn calls_and_contacts_are_asked_for_once_in_a_while() {
    let phone = Iphone::default();
    phone.knows("Anna", &[("CELL", "+1555"), ("WORK", "+1666")]);
    phone.called("DIALED", "Ben", "+1777", "20261224T090000Z");
    phone.called("MISSED", "", "", "20261224T100000Z");
    let t = Test::new(&phone);
    let hand = t.hand();
    let calls = hand.calls(PHONE).blocking_recv().unwrap().unwrap();
    let seen: Vec<_> = calls.iter().map(|c| (c.direction.as_str(), c.number.as_str(), c.date)).collect();
    assert_eq!(seen, [("missed", "", 1_798_106_400_000), ("outgoing", "+1777", 1_798_102_800_000)]);
    let contacts = hand.contacts(PHONE).blocking_recv().unwrap().unwrap();
    let labels: Vec<_> = contacts[0].numbers.iter().map(|n| n.label.as_deref()).collect();
    assert_eq!(labels, [Some("mobile"), Some("work")]);
    let opened = phone.opened().len();
    hand.calls(PHONE).blocking_recv().unwrap().unwrap();
    hand.contacts(PHONE).blocking_recv().unwrap().unwrap();
    assert_eq!(phone.opened().len(), opened, "what's at hand is good enough");
}

#[test]
fn what_the_iphone_doesnt_give_is_said_for_each() {
    let phone = Iphone::default();
    phone.how(|h| h.gives_texts = false);
    let t = Test::new(&phone);
    t.until("calls without texts", |t| t.parts() == (BridgePart::Blocked, BridgePart::On));
    let sent = t.hand().send(PHONE, "+1555".into(), "x".into()).blocking_recv();
    assert!(matches!(sent, Ok(Err(Error::Denied))));

    let phone = Iphone::default();
    phone.how(|h| h.gives_book = false);
    let t = Test::new(&phone);
    t.until("texts without calls", |t| t.parts() == (BridgePart::On, BridgePart::Blocked));
    // Away, what worked stays on.
    phone.how(|h| h.in_reach = false);
    t.phones.handle(&PHONE).unwrap().look();
    t.until("away", |t| t.phones.state(&PHONE) == State::Away);
    assert_eq!(t.parts().0, BridgePart::On);
    // One it isn't on for has nothing.
    assert!(t.hand().threads(DeviceId([6; 32]), 5).is_empty());
    assert!(matches!(t.hand().calls(DeviceId([6; 32])).blocking_recv(), Ok(Err(Error::Offline))));
}
