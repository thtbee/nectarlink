// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The formats against bytes and words written out by hand, and the whole way
//! to the pretend iPhone and back.

use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use crate::{
    fake::{ADDRESS, How, Iphone, pipe},
    map::{Folder, Mailbox, hear, when},
    message,
    obex::{Client, Error, Header, To, headers},
    pbap::{CallKind, PhoneBook},
    runner::{self, Clock, Failed, Handle, Out, State},
    store::{Store, Text, thread_of},
    vcard, *,
};

const WITHIN: Duration = Duration::from_secs(10);
const NOW: i64 = 1_798_113_600_000;

fn open(phone: &Iphone, door: Door) -> Box<dyn Stream> {
    phone.reach().open(ADDRESS, door).unwrap()
}

// ---- OBEX ----

#[test]
fn headers_are_written_as_the_specification_shows() {
    let bytes = headers(&[
        Header::Connection(0x0102_0304),
        Header::Name("Hé".into()),
        Header::Type("x-bt/message".into()),
        Header::Name(String::new()),
        Header::EndOfBody(vec![9]),
    ]);
    let mut expected = vec![0xCB, 1, 2, 3, 4];
    expected.extend([0x01, 0, 9, 0, b'H', 0, 0xE9, 0, 0]);
    expected.extend([0x42, 0, 16]);
    expected.extend(b"x-bt/message\0");
    expected.extend([0x01, 0, 3, 0x49, 0, 4, 9]);
    assert_eq!(bytes, expected);
    assert_eq!(Header::read_all(&bytes).unwrap().len(), 5);
    // Ones nobody here knows are stepped over: a byte, four bytes, bytes, text.
    let others = [&[0x97, 1, 0xC3, 0, 0, 0, 5, 0x44, 0, 4, 1, 0x05, 0, 3][..], &[0x49, 0, 4, 7]].concat();
    assert_eq!(Header::read_all(&others).unwrap(), [Header::EndOfBody(vec![7])]);
    for cut in 1..bytes.len() {
        // Cut anywhere, it's what came before or an error, never a panic.
        let _ = Header::read_all(&bytes[..cut]);
    }
    assert!(Header::read_all(&[0x42, 0, 2]).is_err(), "shorter than itself");
}

#[test]
fn a_link_that_says_nothing_or_nonsense_ends() {
    let (ours, theirs) = pipe(Duration::from_millis(50));
    assert!(matches!(Client::connect(Box::new(ours), &[0; 16]), Err(e) if e.ends_it()));
    drop(theirs);
    for answer in [&[][..], &[0xA0], &[0xA0, 0, 2], &[0xA0, 0, 4, 1], &[0xA0, 0, 8, 0x10, 0, 0, 100, 0x42]] {
        let (ours, mut theirs) = pipe(Duration::from_millis(50));
        theirs.write_all(answer).unwrap();
        let result = Client::connect(Box::new(ours), &[0; 16]);
        assert!(matches!(&result, Err(e) if e.ends_it()), "{answer:?}: {result:?}");
    }
    let (ours, mut theirs) = pipe(Duration::from_millis(50));
    theirs.write_all(&[0xC3, 0, 3]).unwrap();
    assert!(matches!(Client::connect(Box::new(ours), &[0; 16]), Err(Error::Refused(0xC3))));
}

#[test]
fn a_folder_that_isnt_there_is_no_reason_to_hang_up() {
    let phone = Iphone::default();
    let mut client = Client::connect(open(&phone, Door::Messages), &map::MAP_TARGET).unwrap();
    client.go(To::Into("telecom")).unwrap();
    assert!(matches!(client.go(To::Into("nowhere")), Err(Error::Refused(0xC4))));
    client.go(To::Into("msg")).unwrap();
    client.end();
}

// ---- The formats ----

#[test]
fn a_new_text_is_counted_as_the_specification_counts() {
    let bytes = message::compose("+49 (170) 123-45", "Hé\nyou").unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    // From BEGIN:MSG to the end of END:MSG's line.
    let from = text.find("BEGIN:MSG").unwrap();
    let to = text.find("END:MSG\r\n").unwrap() + "END:MSG\r\n".len();
    assert!(text.contains(&format!("LENGTH:{}\r\n", to - from)), "{text}");
    assert!(text.contains("TEL:+4917012345\r\n") && text.contains("BEGIN:MSG\r\nHé\r\nyou\r\nEND:MSG"));
    let back = message::read(&bytes).unwrap();
    assert_eq!((back.text.as_str(), back.to[0].1.as_str()), ("Hé\nyou", "+4917012345"));
    for number in ["", "Anna", "+49170\r\nEND:VCARD", "1;2", &"1".repeat(40)] {
        assert!(message::compose(number, "x").is_none(), "{number:?}");
    }
}

/// A text can't end itself early, or be taken for something else.
#[test]
fn a_text_that_looks_like_the_format_stays_a_text() {
    for text in ["END:MSG\r\nEND:BBODY", "a\nEND:MSG\nb", "BEGIN:MSG", "", "\n", "x\n\ny", "FOLDER:x\nTEL:1"]
    {
        let bytes = message::compose("1", text).unwrap();
        assert_eq!(message::read(&bytes).unwrap().text, text.replace("\r\n", "\n"), "{text:?}");
    }
    for bytes in [&b""[..], b"BEGIN:MSG", b"hello", b"\xFF\xFE", b"BEGIN:VCARD\r\nBEGIN:MSG\r\nx\r\nEND:MSG"]
    {
        assert!(message::read(bytes).is_none());
    }
}

#[test]
fn dates_are_read_with_and_without_a_zone() {
    let none = |_| 0;
    assert_eq!(when("20261224T120000Z", none), Some(1_798_113_600_000));
    assert_eq!(when("20261224T120000", none), Some(1_798_113_600_000));
    assert_eq!(when("20261224T130000+0100", none), Some(1_798_113_600_000));
    assert_eq!(when("20261224T063000-0530", none), Some(1_798_113_600_000));
    assert_eq!(when("20261224T130000", |_| 3_600_000), Some(1_798_113_600_000), "the PC's own zone");
    assert_eq!(when("19700101T000000", none), Some(0));
    assert_eq!(when("20240229T000001", none), Some(1_709_164_801_000));
    for bad in ["", "2026", "20261324T120000", "20261224T250000", "20261224 120000", "2026é224T120000"] {
        assert_eq!(when(bad, none), None, "{bad}");
    }
}

#[test]
fn cards_are_read_however_theyre_written() {
    let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:M\\;ller;Anna;;Dr.;\r\nitem1.TEL;TYPE=pref:+49 170\r\n  1\r\n\
                TEL;type=\"HOME,VOICE\":030 1\r\nTEL;CELL:+49 170 1\r\nTEL:\r\nEND:VCARD\r\nBEGIN:VCARD\r\n\
                FN:No end";
    let cards = vcard::cards(text);
    assert_eq!(cards.len(), 1);
    assert_eq!(vcard::name(&cards[0]).unwrap(), "Dr. Anna M;ller");
    assert_eq!(
        vcard::numbers(&cards[0]),
        [("+49 170 1".to_owned(), String::new()), ("030 1".to_owned(), "HOME".to_owned())]
    );
}

#[test]
fn a_person_has_one_conversation_however_their_number_is_written() {
    let one = thread_of("+49 170 1234567");
    assert!(one.len() <= 15 && one.bytes().all(|b| b.is_ascii_digit()));
    for same in ["0170 1234567", "+491701234567", "0049-170-1234567"] {
        assert_eq!(thread_of(same), one, "{same}");
    }
    for other in ["+49 170 1234568", "1234567", "Bank", "anna@example.org", ""] {
        assert_ne!(thread_of(other), one, "{other}");
    }
    assert_eq!(thread_of("BANK"), thread_of("Bank"));
    assert_ne!(thread_of("72727"), thread_of("Shop 72727"));
}

#[test]
fn only_so_many_texts_are_kept() {
    let mut store = Store::default();
    for i in 0..2100 {
        let handle = format!("{i:04}");
        store.put(Text { handle, address: "1".into(), date: i64::from(i), ..Text::default() });
    }
    assert!(!store.has("0099") && store.has("0100"));
    let page = store.texts(&thread_of("1"), Some(2000), 10);
    assert_eq!((page.len(), page[0].date, page[9].date), (10, 1999, 1990));
}

// ---- Against the pretend iPhone ----

#[test]
fn long_lists_and_texts_come_in_pieces() {
    let phone = Iphone::default();
    phone.how(|h| h.packet = 255);
    for i in 0..50 {
        phone.gets("Anna & <Ben>", "+1555", &format!("Text \"{i}\""), &format!("20261224T1000{i:02}"));
    }
    let long = "Ein sehr langer Text. ".repeat(100);
    phone.gets("Anna", "+1555", &long, "20261224T110000");
    let mut mailbox = Mailbox::open(open(&phone, Door::Messages)).unwrap();
    let list = mailbox.list(Folder::Inbox, 30).unwrap();
    assert_eq!(list.len(), 30);
    assert_eq!((list[1].subject.as_str(), list[1].sender.0.as_str()), ("Text \"49\"", "Anna & <Ben>"));
    assert!(list[0].size > list[0].subject.len());
    assert_eq!(mailbox.read(&list[0].handle).unwrap().text, long);
    assert!(matches!(mailbox.read("0"), Err(Error::Refused(0xC4))), "and it goes on after a no");
    // A long one goes out in pieces too.
    let handle = mailbox.send("+1666", &long).unwrap().unwrap().unwrap();
    let sent = phone.texts().into_iter().find(|t| t.handle == handle).unwrap();
    assert!(sent.outgoing && sent.body == long && sent.who.1 == "+1666");
    mailbox.close();
}

#[test]
fn the_phone_book_comes_whole() {
    let phone = Iphone::default();
    phone.knows("Me", &[]);
    for i in 0..1100 {
        phone.knows(
            &format!("Person {i}"),
            &[("CELL", &format!("+1555{i:04}")), ("HOME", &format!("030{i}"))],
        );
    }
    phone.called("MISSED", "Anna", "+15550001", "20261224T090000");
    phone.called("DIALED", "+15550002", "+15550002", "20261224T100000Z");
    phone.called("RECEIVED", "", "", "20261224T110000");
    let mut book = PhoneBook::open(open(&phone, Door::PhoneBook)).unwrap();
    let contacts = book.contacts().unwrap();
    assert_eq!(contacts.len(), 1100, "not the one without a number");
    assert_eq!(contacts[1099].name, "Person 1099");
    assert_eq!(contacts[0].numbers[0], ("+15550000".to_owned(), "CELL".to_owned()));
    let calls = book.calls(50).unwrap();
    let kinds: Vec<_> = calls.iter().map(|c| (c.kind, c.number.as_str(), c.name.as_deref())).collect();
    assert_eq!(
        kinds,
        [
            (CallKind::Incoming, "", None),
            (CallKind::Outgoing, "+15550002", None),
            (CallKind::Missed, "+15550001", Some("Anna")),
        ]
    );
    book.close();
}

#[test]
fn news_is_heard_and_nothing_else_is_taken() {
    let phone = Iphone::default();
    let mut count = 0;
    hear(&mut phone.brings_news(), || count += 1).unwrap();
    assert_eq!(count, 1);
    // Someone who greets another service is turned away.
    let (ours, mut theirs) = pipe(Duration::from_millis(200));
    let stranger = std::thread::spawn(move || Client::connect(Box::new(ours), &[1; 16]).is_err());
    let _ = hear(&mut theirs, || panic!("no news from a stranger"));
    assert!(stranger.join().unwrap());
}

// ---- Kept at hand ----

struct Kept {
    handle: Handle,
    inbox: Receiver<Out>,
}

impl Kept {
    fn new(phone: &Iphone) -> Kept {
        let (out, inbox) = channel();
        let clock = Clock { unix_ms: Box::new(|| NOW), offset_ms: Box::new(|_| 0) };
        let handle = runner::start(phone.reach(), ADDRESS, clock, move |o| {
            let _ = out.send(o);
        });
        Kept { handle: handle.unwrap(), inbox }
    }

    fn wait<T>(&self, what: &str, pick: impl Fn(Out) -> Option<T>) -> T {
        let until = Instant::now() + WITHIN;
        while let Ok(out) = self.inbox.recv_timeout(until.saturating_duration_since(Instant::now())) {
            if let Some(found) = pick(out) {
                return found;
            }
        }
        panic!("never came: {what}");
    }

    fn is(&self, state: State) {
        self.wait("the state", |o| (o == Out::State(state)).then_some(()));
    }

    fn changed(&self) -> Vec<Text> {
        self.wait("a change", |o| match o {
            Out::Changed { new } => Some(new),
            Out::State(_) => None,
        })
    }

    fn sends(&self, to: &str, body: &str) -> Result<(), Failed> {
        let (done, went) = channel();
        self.handle.send(to.into(), body.into(), move |r| {
            let _ = done.send(r);
        });
        went.recv_timeout(WITHIN).unwrap()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.handle.stop();
    }
}

#[test]
fn what_was_there_isnt_new_and_what_comes_is() {
    let phone = Iphone::default();
    phone.gets("Anna", "+49 170 1234567", "Old", "20261224T080000");
    let kept = Kept::new(&phone);
    kept.is(State::On);
    assert_eq!(kept.changed(), [], "it was there before");
    assert!(phone.wants_news());

    let long = "Zweite Nachricht, ".repeat(20);
    phone.gets("Anna", "0170 1234567", &long, "20261224T090000");
    kept.handle.look();
    let new = kept.changed();
    assert_eq!((new.len(), new[0].body.as_str()), (1, long.as_str()), "whole, not its beginning");
    let threads = kept.handle.store().threads(10);
    assert_eq!((threads.len(), threads[0].name.as_str(), threads[0].unread), (1, "Anna", 2));

    // Read here, it's read there, and stays read here if the iPhone won't.
    let thread = threads[0].id.clone();
    kept.handle.mark_read(thread.clone());
    assert_eq!(kept.changed(), []);
    let until = Instant::now() + WITHIN;
    while phone.texts().iter().any(|t| !t.read) {
        assert!(Instant::now() < until, "the iPhone never heard of it");
        std::thread::sleep(Duration::from_millis(5));
    }
    phone.how(|h| h.marks_read = false);
    phone.gets("Anna", "0170 1234567", "Third", "20261224T093000");
    kept.handle.look();
    assert_eq!(kept.changed().len(), 1);
    kept.handle.mark_read(thread.clone());
    kept.changed();
    assert_eq!(kept.sends("0170 1234567", "Ok"), Ok(()));
    assert_eq!(kept.handle.store().threads(10)[0].unread, 0);
    let last = kept.handle.store().texts(&thread, None, 1);
    assert!(last[0].outgoing && last[0].body == "Ok" && last[0].date == NOW);
}

#[test]
fn a_text_sent_from_here_shows_once() {
    let phone = Iphone::default();
    let kept = Kept::new(&phone);
    kept.is(State::On);
    assert_eq!(kept.sends("Anna", "x"), Err(Failed::NotANumber));
    assert_eq!(kept.sends("+1555", "Hi"), Ok(()));
    kept.handle.look();
    phone.gets("", "+1555", "Hi back", "20261224T130000");
    kept.handle.look();
    kept.wait("the answer", |o| matches!(o, Out::Changed { new } if new.len() == 1).then_some(()));
    let bodies: Vec<String> =
        kept.handle.store().texts(&thread_of("+1555"), None, 10).into_iter().map(|t| t.body).collect();
    assert_eq!(bodies, ["Hi back", "Hi"]);
}

#[test]
fn it_says_why_there_are_none_and_comes_back() {
    let phone = Iphone::default();
    phone.gets("Anna", "+1555", "Old", "20261224T080000");
    phone.how(|h| h.gives_texts = false);
    let kept = Kept::new(&phone);
    kept.is(State::NotAllowed);
    assert_eq!(kept.sends("+1555", "x"), Err(Failed::NotAllowed));
    phone.how(|h| h.gives_texts = true);
    kept.handle.retry();
    kept.is(State::On);
    assert_eq!(kept.changed(), [], "it was there before");
    phone.how(|h| h.in_reach = false);
    kept.handle.look();
    kept.is(State::Away);
    assert_eq!(kept.sends("+1555", "x"), Err(Failed::Away));
    phone.how(|h| h.in_reach = true);
    phone.gets("Anna", "+1555", "While you were away", "20261224T130000");
    kept.handle.retry();
    kept.is(State::On);
    assert_eq!(kept.changed().len(), 1, "that one is news");
}

/// It leaves in the middle of an answer, or stays and says nothing: what was
/// asked for fails, and the next time it all works.
#[test]
fn an_iphone_that_goes_in_the_middle_holds_nothing_up() {
    type Goes = fn(&mut How, bool);
    let ways: [Goes; 2] = [|h, on| h.answers = !on, |h, on| h.cuts_lists = on];
    for goes in ways {
        let phone = Iphone::default();
        phone.how(|h| (h.packet, h.patience) = (255, Duration::from_millis(200)));
        for i in 0..30 {
            phone.gets("Anna", "+1555", &format!("Text {i}"), &format!("20251224T1000{i:02}"));
        }
        let kept = Kept::new(&phone);
        kept.is(State::On);
        kept.changed();
        phone.how(|h| goes(h, true));
        kept.handle.look();
        kept.is(State::Away);
        let (done, went) = channel();
        kept.handle.contacts(move |r| {
            let _ = done.send(r.map(|c| c.len()));
        });
        let book = went.recv_timeout(WITHIN).expect("an answer, whatever it is");
        assert!(matches!(book, Err(Failed::Away) | Ok(0)), "{book:?}");
        phone.how(|h| goes(h, false));
        assert_eq!(kept.sends("+1555", "Back again"), Ok(()));
    }
}

/// Nobody waits for ever for something that was asked before the end.
#[test]
fn stopping_answers_everyone() {
    let phone = Iphone::default();
    let kept = Kept::new(&phone);
    kept.is(State::On);
    kept.handle.stop();
    let (done, went) = channel::<Result<(), Failed>>();
    kept.handle.send("+1555".into(), "x".into(), move |r| {
        let _ = done.send(r);
    });
    assert_eq!(went.recv_timeout(WITHIN), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
}

/// Whoever keeps asking for something else doesn't hold up the texts.
#[test]
fn other_questions_dont_put_off_the_texts() {
    for _ in 0..20 {
        let phone = Iphone::default();
        phone.gets("Anna", "+1555", "Hi", "20261224T080000");
        let kept = Kept::new(&phone);
        for _ in 0..5 {
            kept.handle.calls(|_| {});
        }
        kept.is(State::On);
        assert_eq!(kept.changed(), []);
    }
}

/// Contacts and calls need no mailbox, and the link to them is closed after.
#[test]
fn contacts_and_calls_are_fetched_when_asked() {
    let phone = Iphone::default();
    phone.how(|h| h.gives_texts = false);
    phone.knows("Anna", &[("CELL", "+1555")]);
    phone.called("MISSED", "Anna", "+1555", "20261224T090000");
    let kept = Kept::new(&phone);
    let (done, went) = channel();
    kept.handle.contacts(move |r| {
        let _ = done.send(r);
    });
    assert_eq!(went.recv_timeout(WITHIN).unwrap().unwrap()[0].name, "Anna");
    let (done, went) = channel();
    kept.handle.calls(move |r| {
        let _ = done.send(r);
    });
    assert_eq!(went.recv_timeout(WITHIN).unwrap().unwrap()[0].kind, CallKind::Missed);
    phone.how(|h| h.gives_book = false);
    let (done, went) = channel();
    kept.handle.contacts(move |r| {
        let _ = done.send(r);
    });
    assert_eq!(went.recv_timeout(WITHIN).unwrap(), Err(Failed::NotAllowed));
    assert_eq!(phone.opened(), [Door::PhoneBook, Door::PhoneBook]);
}
