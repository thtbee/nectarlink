// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The bytes are written out from Apple's and the Bluetooth SIG's public
//! formats; the pretend iPhone answers by them.

use std::time::Duration;

use crate::{
    Channel, Service, ams,
    ams::Command,
    ancs::{self, Action, Answer, Attribute, Flags, Happened, Progress},
    battery,
    clock::{parse_date, write_date},
    fake::{Bench, Iphone, Note, Song, list, posted},
    radio::{Adapter, address_text, parse_address},
    runner::{Msg, Status},
    session::{Act, ActError, CallStage, Event, Part},
    uuid_text,
};

const SMS: &str = "com.apple.MobileSMS";
const WHATSAPP: &str = "net.whatsapp.WhatsApp";
const PHONE: &str = "com.apple.mobilephone";

// ---- Bytes ----

#[test]
fn the_services_are_apples_and_the_sigs() {
    assert_eq!(uuid_text(Service::Notifications.uuid()), "7905f431-b5ce-4e99-a40f-4b1e122d00d0");
    assert_eq!(uuid_text(Service::Media.uuid()), "89d3502b-0f36-433a-8ef4-c502ad55f8dc");
    assert_eq!(uuid_text(Service::Battery.uuid()), "0000180f-0000-1000-8000-00805f9b34fb");
    assert_eq!(uuid_text(Channel::BatteryLevel.uuid()), "00002a19-0000-1000-8000-00805f9b34fb");
}

#[test]
fn a_notification_event_is_eight_bytes_little_endian() {
    let event = ancs::event(&[0, 0b1_1100, 4, 3, 0x78, 0x56, 0x34, 0x12]).unwrap();
    assert_eq!(event.happened, Happened::Added);
    assert_eq!((event.category, event.count, event.uid), (4, 3, 0x1234_5678));
    assert!(event.flags.has(Flags::PRE_EXISTING) && event.flags.has(Flags::NEGATIVE_ACTION));
    assert!(!event.flags.has(Flags::SILENT));
    assert_eq!(ancs::event(&[2, 0, 1, 0, 1, 0, 0, 0]).unwrap().happened, Happened::Removed);
    for cut in 0..8 {
        assert_eq!(ancs::event(&[0, 0, 4, 1, 1, 0, 0, 0][..cut]), None, "cut at {cut}");
    }
    assert_eq!(ancs::event(&[3, 0, 4, 1, 1, 0, 0, 0]), None, "an event nobody knows");
}

const ALL: [Attribute; 7] = [
    Attribute::App,
    Attribute::Title,
    Attribute::Subtitle,
    Attribute::Message,
    Attribute::Date,
    Attribute::PositiveLabel,
    Attribute::NegativeLabel,
];

#[test]
fn commands_are_written_as_apple_says() {
    let command = ancs::notification_attributes(0x0102_0304, &[Attribute::App, Attribute::Title]);
    assert_eq!(command, [0, 4, 3, 2, 1, 0, 1, 0x00, 0x02]);
    assert_eq!(ancs::app_name("com.a"), b"\x01com.a\0\0");
    // A zero inside would end it early.
    assert_eq!(ancs::app_name("com\0.a"), b"\x01com.a\0\0");
    assert_eq!(ancs::perform(7, Action::Negative), [2, 7, 0, 0, 0, 1]);
}

fn answer_bytes(uid: u32, values: &[(u8, &str)]) -> Vec<u8> {
    let mut bytes = vec![0];
    bytes.extend(uid.to_le_bytes());
    for (id, value) in values {
        bytes.push(*id);
        bytes.extend((value.len() as u16).to_le_bytes());
        bytes.extend(value.as_bytes());
    }
    bytes
}

const VALUES: [(u8, &str); 7] = [
    (0, "net.whatsapp.WhatsApp"),
    (1, "Zoë 🐝"),
    (2, ""),
    (3, "Où es-tu ? 你好"),
    (5, "20261224T101500"),
    (6, "Mark as Read"),
    (7, "Clear"),
];

#[test]
fn an_answer_is_whole_wherever_it_was_cut() {
    let bytes = answer_bytes(9, &VALUES);
    let whole = Progress::Done(VALUES.iter().map(|(_, v)| (*v).to_owned()).collect());
    for a in 0..bytes.len() {
        let mut answer = Answer::to_notification(9, &ALL);
        let first = answer.push(&bytes[..a]);
        assert_eq!(first, Progress::More, "cut at {a}");
        assert_eq!(answer.push(&bytes[a..]), whole, "cut at {a}");
    }
    let mut answer = Answer::to_notification(9, &ALL);
    for (i, byte) in bytes.iter().enumerate() {
        let progress = answer.push(&[*byte]);
        assert_eq!(progress == whole, i + 1 == bytes.len(), "byte {i}");
    }
}

#[test]
fn an_answer_to_something_else_is_never_used() {
    // Another notification's: left out until the right one starts.
    let mut answer = Answer::to_notification(9, &ALL);
    assert_eq!(answer.push(&answer_bytes(8, &VALUES)), Progress::More);
    assert!(!answer.has_begun());
    assert!(matches!(answer.push(&answer_bytes(9, &VALUES)), Progress::Done(_)));
    // Attributes in the wrong order, or one that wasn't asked for.
    let mut swapped = VALUES;
    swapped.swap(1, 3);
    assert_eq!(Answer::to_notification(9, &ALL).push(&answer_bytes(9, &swapped)), Progress::Wrong);
    // A length that can't be: it would swallow everything after it.
    let mut lies = answer_bytes(9, &[(0, "a")]);
    lies[6..8].copy_from_slice(&[0xFF, 0xFF]);
    assert_eq!(Answer::to_notification(9, &ALL).push(&lies), Progress::Wrong);
    // An app's name for another app.
    let mut answer = Answer::to_app("com.a");
    assert_eq!(answer.push(b"\x01com.b\0\0\x01\0B"), Progress::More);
    assert_eq!(answer.push(b"\x01com.a\0\0\x01\0A"), Progress::Done(vec!["A".into()]));
}

#[test]
fn no_bytes_at_all_break_the_reading() {
    // Every short value, and a few thousand longer ones from a fixed sequence.
    let mut seed = 0x9E37_79B9_u32;
    for n in 0..5000 {
        let len = n % 40;
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed >> 24) as u8
            })
            .collect();
        let _ = ancs::event(&bytes);
        let _ = ams::update(&bytes);
        let _ = ams::commands(&bytes);
        let _ = battery::level(&bytes);
        let _ = parse_date(&String::from_utf8_lossy(&bytes));
        let _ = ams::playback(&String::from_utf8_lossy(&bytes));
        let mut answer = Answer::to_notification(1, &ALL);
        let mut start = vec![0, 1, 0, 0, 0];
        start.extend(&bytes);
        answer.push(&start);
        answer.push(&bytes);
    }
}

#[test]
fn text_cut_inside_a_character_loses_only_that_one() {
    assert_eq!(crate::text("ab🐝".as_bytes()), "ab🐝");
    assert_eq!(crate::text(&"ab🐝".as_bytes()[..4]), "ab");
    assert_eq!(crate::text(b"a\xFFb"), "a\u{FFFD}b");
}

#[test]
fn dates_are_read_and_written_the_way_ancs_does() {
    assert_eq!(parse_date("19700101T000000"), Some(0));
    assert_eq!(parse_date("20261224T100000"), Some(1_798_106_400));
    assert_eq!(parse_date("20240229T235959"), Some(1_709_251_199));
    for secs in [0, 951_782_400, 1_709_251_199, 1_798_106_400, 4_102_444_799] {
        assert_eq!(parse_date(&write_date(secs)), Some(secs));
    }
    for bad in ["", "T", "2026", "20261224", "20261324T100000", "2026122éT100000", "20261224T1000é0"] {
        assert_eq!(parse_date(bad), None, "{bad}");
    }
}

#[test]
fn a_battery_level_is_one_byte_up_to_100() {
    assert_eq!(battery::level(&[0]), Some(0));
    assert_eq!(battery::level(&[100]), Some(100));
    assert_eq!(battery::level(&[101]), None);
    assert_eq!(battery::level(&[]), None);
    assert_eq!(battery::level(&[50, 1]), None);
}

#[test]
fn what_plays_is_read_as_apple_writes_it() {
    let update = ams::update(b"\x02\x02\x01Bohemian Rhap").unwrap();
    assert_eq!((update.field, update.truncated), (ams::Field::Title, true));
    assert_eq!(update.value, "Bohemian Rhap");
    assert_eq!(ams::update(&[2, 2]), None);
    assert_eq!(ams::update(&[1, 0, 0, b'3']), None, "the queue wasn't asked for");
    let playback = ams::playback("1,1.0,63.512").unwrap();
    assert!(playback.playing);
    assert_eq!((playback.rate, playback.elapsed), (1.0, Some(63.512)));
    assert_eq!(ams::playback("1,1,0,63,5").unwrap().elapsed, Some(63.5), "with decimal commas");
    assert!(!ams::playback("0,0.0,12").unwrap().playing);
    assert_eq!(ams::playback("1,nan,inf").unwrap().elapsed, None);
    assert_eq!(ams::playback("x"), None);
    assert_eq!(ams::commands(&[4, 0, 7, 99]), [Command::Play, Command::Previous]);
}

#[test]
fn addresses_are_written_and_read_alike() {
    let address = parse_address("A4:83:E7:12:34:56").unwrap();
    assert_eq!(address, 0xA483_E712_3456);
    assert_eq!(address_text(address), "A4:83:E7:12:34:56");
    for bad in ["", "A4:83:E7:12:34", "A4:83:E7:12:34:56:78", "A4:83:E7:12:34:XX", "+4:83:E7:12:34:5"] {
        assert_eq!(parse_address(bad), None, "{bad}");
    }
}

// ---- A connection ----

fn note(bench: &Bench, app: &str, title: &str, ago: i64) -> Note {
    Note { date: bench.date(ago), ..Note::new(app, title, &format!("{title} says hello")) }
}

/// A bench that is connected, its first list given out.
fn connected() -> Bench {
    let mut bench = Bench::default();
    bench.secs(17);
    bench.out();
    bench
}

#[test]
fn it_connects_and_says_what_works() {
    let mut bench = Bench::default();
    bench.secs(12);
    let statuses = bench.statuses();
    let Some(Status::Connected(parts)) = statuses.last() else { panic!("{statuses:?}") };
    assert_eq!((parts.notifications, parts.battery), (Part::On, Part::On));
    assert_eq!(parts.media, Part::On);
}

#[test]
fn what_was_there_before_comes_as_one_list_and_is_never_new() {
    let mut bench = Bench::default();
    bench.phone.post(note(&bench, SMS, "Anna", 7200));
    bench.phone.post(note(&bench, WHATSAPP, "Ben", 3600));
    bench.secs(12);
    let events = bench.events();
    assert!(posted(&events).is_empty());
    let list = list(&events).unwrap();
    assert_eq!(list.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(), ["Anna", "Ben"]);
    assert_eq!(list[0].app_name, "Messages");
    assert!(list[0].clears && list[0].negative.is_none());
    assert_eq!(list[1].when, (crate::fake::START - 3600) * 1000);
}

#[test]
fn a_new_one_comes_at_once_with_its_apps_name() {
    let mut bench = connected();
    let date = bench.date(0);
    bench.phone.post(Note {
        subtitle: "Family".into(),
        positive: "Mark as Read".into(),
        date,
        ..Note::new(WHATSAPP, "Ben", "Dinner?")
    });
    bench.run(Duration::from_millis(100));
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    assert_eq!((alert.app_name.as_str(), alert.subtitle.as_str()), ("WhatsApp", "Family"));
    assert_eq!(alert.positive.as_deref(), Some("Mark as Read"));
    assert!(!alert.silent);
}

#[test]
fn leaving_and_coming_back_ten_times_shows_nothing_twice() {
    let mut bench = connected();
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.phone.post(note(&bench, SMS, "Ben", 0));
    bench.secs(1);
    let events = bench.events();
    assert_eq!(posted(&events), ["Anna", "Ben"]);
    let mut keys: Option<Vec<String>> = None;
    for turn in 0..10 {
        bench.phone.in_reach(false);
        bench.secs(300);
        bench.phone.in_reach(true);
        bench.secs(130);
        let events = bench.events();
        assert!(posted(&events).is_empty(), "turn {turn}");
        let now: Vec<String> = list(&events).unwrap().iter().map(|a| a.key.clone()).collect();
        assert_eq!(now.len(), 2, "turn {turn}");
        assert_eq!(*keys.get_or_insert_with(|| now.clone()), now, "the keys stay the same");
    }
}

#[test]
fn an_iphone_that_forgets_to_say_what_is_old_shows_nothing_twice_either() {
    let mut bench = connected();
    bench.phone.how(|h| h.forgets_pre_existing = true);
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    // Without a date only its words tell that it's the same one.
    bench.phone.post(Note::new(SMS, "Undated", "Hi"));
    bench.secs(1);
    let events = bench.events();
    assert_eq!(posted(&events).len(), 2);
    bench.phone.in_reach(false);
    bench.secs(60);
    // It came while the iPhone was away.
    bench.phone.post(note(&bench, SMS, "Missed", 50));
    bench.secs(60);
    bench.phone.in_reach(true);
    bench.secs(60);
    let events = bench.events();
    assert!(posted(&events).is_empty(), "{:?}", posted(&events));
    assert_eq!(list(&events).unwrap().len(), 3);
}

#[test]
fn what_went_away_meanwhile_is_missing_from_the_next_list() {
    let mut bench = connected();
    let anna = bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.phone.post(note(&bench, SMS, "Ben", 0));
    bench.secs(1);
    bench.phone.in_reach(false);
    bench.secs(5);
    bench.phone.remove(anna);
    bench.out();
    bench.phone.in_reach(true);
    bench.secs(60);
    let events = bench.events();
    let titles: Vec<&str> = list(&events).unwrap().iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["Ben"]);
}

#[test]
fn an_empty_iphone_takes_the_list_away_only_after_a_while() {
    let mut bench = Bench::default();
    bench.secs(5);
    assert_eq!(list(&bench.events()), None, "it may still be on its way");
    bench.secs(12);
    assert_eq!(list(&bench.events()).map(<[_]>::len), Some(0));
}

#[test]
fn it_goes_when_it_goes_on_the_iphone() {
    let mut bench = connected();
    let uid = bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    let key = alert.key.clone();
    bench.phone.remove(uid);
    bench.secs(1);
    assert_eq!(bench.events(), [Event::Removed(key)]);
}

#[test]
fn a_changed_one_keeps_its_key() {
    let mut bench = connected();
    let uid = bench.phone.post(note(&bench, WHATSAPP, "Ben", 0));
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(first)] = events.as_slice() else { panic!("{events:?}") };
    let key = first.key.clone();
    bench.phone.change(uid, |n| n.message = "2 new messages".into());
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(second)] = events.as_slice() else { panic!("{events:?}") };
    assert_eq!((second.key.as_str(), second.message.as_str()), (key.as_str(), "2 new messages"));
    // Said again without a change: nothing to tell.
    bench.phone.change(uid, |_| {});
    bench.secs(1);
    assert_eq!(bench.events(), []);
}

#[test]
fn the_same_words_twice_are_one_and_go_with_the_last() {
    let mut bench = connected();
    let same = note(&bench, SMS, "Anna", 0);
    let first = bench.phone.post(same.clone());
    let second = bench.phone.post(same);
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    let key = alert.key.clone();
    bench.phone.remove(first);
    bench.secs(1);
    assert_eq!(bench.events(), []);
    bench.phone.remove(second);
    bench.secs(1);
    assert_eq!(bench.events(), [Event::Removed(key)]);
}

#[test]
fn repeats_and_tiny_pieces_change_nothing() {
    let phone = Iphone::default();
    phone.how(|h| {
        h.repeats = 3;
        h.piece = 1;
    });
    let mut bench = Bench::with(phone);
    bench.phone.post(note(&bench, SMS, "Old", 7200));
    bench.secs(12);
    let events = bench.events();
    assert_eq!(list(&events).unwrap().len(), 1);
    bench.phone.post(note(&bench, WHATSAPP, "New", 0));
    bench.secs(1);
    let events = bench.events();
    assert_eq!(posted(&events), ["New"]);
}

#[test]
fn events_in_the_wrong_order_leave_nothing_behind() {
    let mut bench = connected();
    // Its end before its beginning.
    bench.phone.send_raw(Channel::NotificationSource, &[2, 0, 4, 0, 99, 0, 0, 0]);
    bench.phone.send_raw(Channel::NotificationSource, &[0, 0, 4, 1, 99, 0, 0, 0]);
    // A change of one nobody announced: it's shown like a new one.
    let uid = bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.phone.change(uid, |n| n.message = "Edited".into());
    // An answer nobody asked for.
    bench.phone.send_raw(Channel::DataSource, &answer_bytes(5, &VALUES));
    bench.secs(20);
    let events = bench.events();
    let keys: std::collections::HashSet<_> = events
        .iter()
        .map(|e| match e {
            Event::Posted(a) => a.key.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(keys.len(), 1);
}

#[test]
fn a_question_that_is_never_answered_holds_nothing_up() {
    let mut bench = connected();
    bench.phone.how(|h| h.mute = true);
    bench.phone.post(note(&bench, SMS, "Lost", 0));
    bench.secs(30);
    assert_eq!(bench.events(), []);
    bench.phone.how(|h| h.mute = false);
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.secs(1);
    assert_eq!(posted(&bench.events()), ["Anna"]);
}

#[test]
fn an_app_without_a_name_is_called_by_its_id() {
    let mut bench = connected();
    bench.phone.post(note(&bench, "org.example.podcasts", "Episode 7", 0));
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    assert_eq!(alert.app_name, "Podcasts");
}

#[test]
fn a_time_zone_away_the_time_is_when_it_came() {
    let mut bench = connected();
    let date = write_date(parse_date(&bench.date(0)).unwrap() + 5 * 3600);
    bench.phone.post(Note { date, ..Note::new(SMS, "Abroad", "Hi") });
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    let when = alert.when;
    assert!((when / 1000 - (crate::fake::START + 17)).abs() <= 1, "{when}");
    // And it stays that, so what was cleared is known again.
    bench.phone.in_reach(false);
    bench.secs(5);
    bench.phone.in_reach(true);
    bench.secs(30);
    assert_eq!(list(&bench.events()).unwrap()[0].when, when);
}

// ---- Acting ----

#[test]
fn clearing_here_clears_it_there() {
    let mut bench = connected();
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    let key = alert.key.clone();
    assert_eq!(bench.act(Act::Clear(key.clone())), Some(Ok(())));
    assert!(bench.phone.titles().is_empty());
    assert_eq!(bench.events(), [Event::Removed(key.clone())]);
    assert_eq!(bench.act(Act::Clear(key)), Some(Err(ActError::Gone)));
}

#[test]
fn a_second_button_that_does_something_else_isnt_pressed_to_clear() {
    let mut bench = connected();
    let invite = Note {
        positive: "Accept".into(),
        negative: "Decline".into(),
        ..note(&bench, "com.apple.mobilecal", "Meeting", 0)
    };
    bench.phone.post(invite);
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(alert)] = events.as_slice() else { panic!("{events:?}") };
    assert!(!alert.clears);
    assert_eq!(alert.negative.as_deref(), Some("Decline"));
    let key = alert.key.clone();
    assert_eq!(bench.act(Act::Clear(key.clone())), Some(Err(ActError::Unsupported)));
    assert!(bench.phone.pressed().is_empty());
    assert_eq!(bench.act(Act::Press(key, Action::Negative)), Some(Ok(())));
    assert_eq!(bench.phone.pressed(), [("Meeting".to_owned(), Action::Negative)]);
}

#[test]
fn clear_in_the_iphones_language_is_learned_from_two_apps() {
    let mut bench = connected();
    let german = |bench: &Bench, app: &str, title: &str| Note {
        negative: "Löschen".into(),
        ..note(bench, app, title, 0)
    };
    bench.phone.post(german(&bench, SMS, "Anna"));
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(anna)] = events.as_slice() else { panic!("{events:?}") };
    let key = anna.key.clone();
    assert_eq!(bench.act(Act::Clear(key.clone())), Some(Err(ActError::Unsupported)));
    bench.phone.post(german(&bench, WHATSAPP, "Ben"));
    bench.secs(1);
    let events = bench.events();
    let [Event::Posted(ben)] = events.as_slice() else { panic!("{events:?}") };
    assert!(ben.clears && ben.negative.is_none());
    assert_eq!(bench.act(Act::Clear(key)), Some(Ok(())));
}

#[test]
fn nothing_can_be_done_while_it_is_away() {
    let mut bench = connected();
    bench.phone.in_reach(false);
    bench.secs(1);
    assert_eq!(bench.act(Act::Clear("ancs:x".into())), Some(Err(ActError::NotConnected)));
}

// ---- Calls ----

fn call(events: &[Event]) -> &crate::session::Call {
    events
        .iter()
        .rev()
        .find_map(|e| if let Event::Call(c) = e { Some(c) } else { None })
        .unwrap_or_else(|| panic!("no call in {events:?}"))
}

#[test]
fn a_call_rings_is_answered_and_ends() {
    let mut bench = connected();
    bench.phone.post(Note::call(PHONE, "Anna"));
    bench.secs(1);
    let events = bench.events();
    assert_eq!(events.len(), 1, "a call is no notification: {events:?}");
    let ringing = call(&events).clone();
    assert_eq!((ringing.stage, ringing.name.as_str()), (CallStage::Ringing, "Anna"));
    assert!(ringing.incoming && ringing.answers && ringing.ends);
    assert_eq!(ringing.app_name, "Phone");

    assert_eq!(bench.act(Act::Call(ringing.id, Action::Positive)), Some(Ok(())));
    let events = bench.events();
    let active = call(&events).clone();
    assert_eq!((active.id, active.stage), (ringing.id, CallStage::Active), "the same call goes on");
    assert!(active.ends && !active.answers);

    assert_eq!(bench.act(Act::Call(ringing.id, Action::Negative)), Some(Ok(())));
    let events = bench.events();
    assert_eq!((call(&events).id, call(&events).stage), (ringing.id, CallStage::Ended));
    assert_eq!(
        bench.phone.pressed(),
        [("Anna".to_owned(), Action::Positive), ("Anna".to_owned(), Action::Negative)]
    );
}

#[test]
fn declining_presses_no_and_nothing_else_can() {
    let mut bench = connected();
    bench.phone.post(Note::call(PHONE, "Anna"));
    bench.phone.post(note(&bench, SMS, "Ben", 0));
    bench.secs(1);
    let events = bench.events();
    let id = call(&events).id;
    // Clear all goes by keys, and no call has one.
    assert_eq!(posted(&events), ["Ben"]);
    bench.step(Msg::ListAgain);
    let events = bench.events();
    assert_eq!(list(&events).unwrap().len(), 1, "a call isn't in the list");
    assert_eq!(bench.act(Act::Call(id, Action::Negative)), Some(Ok(())));
    bench.secs(4);
    assert_eq!(call(&bench.events()).stage, CallStage::Ended);
}

#[test]
fn a_call_answered_elsewhere_or_given_up_ends_here() {
    let mut bench = connected();
    let uid = bench.phone.post(Note::call(PHONE, "Anna"));
    bench.secs(1);
    bench.out();
    bench.phone.remove(uid);
    bench.secs(1);
    assert_eq!(bench.events(), [], "an active call can still take its place");
    bench.secs(3);
    assert_eq!(call(&bench.events()).stage, CallStage::Ended);
    // Out of reach while it rings.
    bench.phone.post(Note::call(PHONE, "Ben"));
    bench.secs(1);
    bench.out();
    bench.phone.in_reach(false);
    bench.secs(1);
    assert_eq!(call(&bench.events()).stage, CallStage::Ended);
}

#[test]
fn another_call_can_ring_during_one() {
    let mut bench = connected();
    let active =
        Note { category: 12, positive: String::new(), negative: "End".into(), ..Note::call(PHONE, "Anna") };
    bench.phone.post(active);
    bench.secs(1);
    let events = bench.events();
    let anna = call(&events).clone();
    assert_eq!((anna.stage, anna.incoming), (CallStage::Active, false));
    bench.phone.post(Note::call(WHATSAPP, "Ben"));
    bench.secs(1);
    let events = bench.events();
    assert_eq!(events.len(), 1, "Anna's goes on: {events:?}");
    assert_ne!(call(&events).id, anna.id);
}

// ---- Music and battery ----

fn song() -> Song {
    Song {
        app: "Music".into(),
        title: "Flight of the Bumblebee".into(),
        artist: "Rimsky-Korsakov".into(),
        album: "The Tale of Tsar Saltan".into(),
        playing: true,
        elapsed: 60.0,
        duration: 84.5,
    }
}

fn media(events: &[Event]) -> Option<&crate::session::Media> {
    events
        .iter()
        .rev()
        .find_map(|e| if let Event::Media(m) = e { Some(m.as_ref()) } else { None })
        .unwrap_or_else(|| panic!("no music in {events:?}"))
}

#[test]
fn what_plays_comes_together_and_is_steered() {
    let mut bench = Bench::default();
    bench.phone.play(Some(song()));
    bench.secs(12);
    let events = bench.events();
    let playing = media(&events).unwrap().clone();
    assert_eq!((playing.app.as_str(), playing.title.as_str()), ("Music", "Flight of the Bumblebee"));
    assert_eq!(playing.duration, Some(84_500));
    assert!((60_000..60_500).contains(&playing.position.unwrap()));
    assert!(playing.playing && playing.commands.contains(&Command::VolumeUp));

    assert_eq!(bench.act(Act::Media(Command::Pause)), Some(Ok(())));
    let events = bench.events();
    assert!(!media(&events).unwrap().playing);
    assert_eq!(bench.act(Act::Media(Command::SkipForward)), Some(Err(ActError::Unsupported)));
    assert_eq!(bench.phone.played(), [Command::Pause]);

    bench.phone.play(None);
    bench.secs(1);
    assert_eq!(media(&bench.events()), None);
}

#[test]
fn a_long_title_is_read_to_its_end() {
    let phone = Iphone::default();
    phone.how(|h| h.piece = 20);
    let title = "Zwölf Variationen über ein französisches Lied, in der Fassung für zwei Klaviere".to_owned();
    phone.play(Some(Song { title: title.clone(), ..song() }));
    let mut bench = Bench::with(phone);
    bench.secs(12);
    assert_eq!(media(&bench.events()).unwrap().title, title);
}

#[test]
fn a_track_doesnt_play_past_its_end() {
    let mut bench = Bench::default();
    bench.phone.play(Some(song()));
    bench.secs(200);
    bench.out();
    // Something small changes long after the track would have ended.
    bench.phone.takes(&[0, 1]);
    bench.secs(1);
    assert_eq!(media(&bench.events()).unwrap().position, Some(84_500));
}

#[test]
fn the_battery_is_read_and_followed() {
    let mut bench = Bench::default();
    bench.secs(3);
    assert!(bench.events().contains(&Event::Battery(80)));
    bench.phone.set_battery(79);
    bench.phone.send_raw(Channel::BatteryLevel, &[240]);
    bench.secs(1);
    assert_eq!(bench.events(), [Event::Battery(79)]);
}

#[test]
fn music_stops_showing_when_it_leaves() {
    let mut bench = Bench::default();
    bench.phone.play(Some(song()));
    bench.secs(5);
    bench.out();
    bench.phone.in_reach(false);
    bench.secs(1);
    assert_eq!(bench.events(), [Event::Media(None)]);
}

// ---- What can be wrong ----

#[test]
fn not_allowed_is_said_and_noticed_once_it_is() {
    let phone = Iphone::default();
    phone.allow(false);
    let mut bench = Bench::with(phone);
    bench.secs(12);
    let statuses = bench.statuses();
    let Some(Status::Connected(parts)) = statuses.last() else { panic!("{statuses:?}") };
    assert_eq!(parts.notifications, Part::Blocked);
    assert_eq!(parts.battery, Part::On, "the battery needs no permission");
    bench.phone.allow(true);
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.secs(20);
    let events = bench.events();
    assert_eq!(list(&events).unwrap().len(), 1);
}

#[test]
fn a_silent_no_is_asked_again() {
    let phone = Iphone::default();
    phone.how(|h| {
        h.allowed = false;
        h.refuses_silently = true;
    });
    let mut bench = Bench::with(phone);
    bench.secs(12);
    let statuses = bench.statuses();
    let Some(Status::Connected(parts)) = statuses.last() else { panic!("{statuses:?}") };
    assert!(parts.notifications == Part::On && !parts.heard, "it can't be told from a quiet iPhone");
    bench.phone.allow(true);
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.secs(60);
    let statuses = bench.statuses();
    let Some(Status::Connected(parts)) = statuses.last() else { panic!("{statuses:?}") };
    assert!(parts.heard);
}

#[test]
fn a_hidden_service_is_said_after_a_while_and_found_when_it_comes() {
    let phone = Iphone::default();
    phone.how(|h| h.hides_notifications = true);
    let mut bench = Bench::with(phone);
    bench.secs(10);
    assert!(!bench.statuses().iter().any(|s| matches!(s, Status::NoNotifications(_))), "it can be slow");
    bench.secs(60);
    assert!(matches!(bench.statuses().last(), Some(Status::NoNotifications(_))));
    bench.phone.how(|h| h.hides_notifications = false);
    bench.phone.services_changed();
    bench.secs(5);
    let statuses = bench.statuses();
    let Some(Status::Connected(parts)) = statuses.last() else { panic!("{statuses:?}") };
    assert_eq!(parts.notifications, Part::On);
}

#[test]
fn bluetooth_off_and_on_again() {
    let mut bench = connected();
    bench.phone.how(|h| h.adapter = Adapter::Off);
    bench.phone.in_reach(false);
    bench.secs(40);
    assert_eq!(bench.statuses().last(), Some(&Status::BluetoothOff));
    bench.phone.how(|h| h.adapter = Adapter::On);
    bench.phone.how(|h| h.in_reach = true);
    bench.secs(20);
    assert!(matches!(bench.statuses().last(), Some(Status::Connected(_))));
}

#[test]
fn after_the_pc_slept_the_link_is_made_anew() {
    let mut bench = connected();
    bench.phone.post(note(&bench, SMS, "Anna", 0));
    bench.secs(1);
    bench.out();
    let opened = bench.phone.opened();
    bench.sleep(Duration::from_secs(8 * 3600));
    bench.secs(20);
    assert_eq!(bench.phone.opened(), opened + 1);
    let events = bench.events();
    assert!(posted(&events).is_empty());
    assert_eq!(list(&events).unwrap().len(), 1);
}

#[test]
fn a_pairing_that_is_gone_is_said() {
    let phone = Iphone::default();
    phone.how(|h| h.bonded = false);
    let mut bench = Bench::with(phone);
    bench.secs(5);
    assert_eq!(bench.statuses().last(), Some(&Status::NotPaired));
    bench.phone.how(|h| h.bonded = true);
    bench.step(Msg::Refresh);
    bench.secs(5);
    assert!(matches!(bench.statuses().last(), Some(Status::Connected(_))));
}

#[test]
fn a_whole_day_in_and_out_of_the_room_misses_nothing() {
    let mut bench = connected();
    let mut seen = std::collections::HashSet::new();
    for n in 0..200 {
        let title = format!("Message {n}");
        bench.phone.post(note(&bench, SMS, &title, 0));
        bench.secs(120);
        if n % 20 == 19 {
            bench.phone.in_reach(false);
            bench.secs(600);
            bench.phone.in_reach(true);
            bench.secs(130);
        }
        for title in posted(&bench.events()) {
            assert!(seen.insert(title.to_owned()), "{title} came twice");
        }
    }
    assert_eq!(seen.len(), 200);
}

#[test]
fn what_it_says_never_gets_into_a_log() {
    let mut bench = connected();
    bench.phone.post(note(&bench, SMS, "Secret", 0));
    bench.phone.post(Note::call(PHONE, "Secret"));
    bench.phone.play(Some(Song { title: "Secret".into(), ..song() }));
    bench.secs(1);
    let events = bench.events();
    assert_eq!(events.len(), 3);
    assert!(!format!("{events:?}").contains("Secret"));
}
