// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

fn text(id: &str, body: &str, date: i64, outgoing: bool, status: Option<&str>) -> super::SmsMessage {
    super::SmsMessage {
        id: id.into(),
        thread: "1".into(),
        address: "+100".into(),
        body: body.into(),
        date,
        outgoing,
        status: status.map(Into::into),
        parts: Vec::new(),
        sim: None,
    }
}

/// Then an empty answer is asked for again (`calls::asked_twice`).
#[test]
fn only_texts_of_the_phone_in_the_open_conversation_could_be_emptied() {
    let mut s = super::State {
        generation: 4,
        thread: Some("1".into()),
        messages: vec![text("sms:1", "Hi", 10, false, None)],
        ..super::State::default()
    };
    assert!(super::shows_texts(&s, 4, "1"));
    assert!(!super::shows_texts(&s, 3, "1"), "another phone's since");
    assert!(!super::shows_texts(&s, 4, "2"), "another conversation since");
    s.messages = vec![text("local:1", "Hi", 10, true, Some("failed"))];
    assert!(!super::shows_texts(&s, 4, "1"), "one sent from here stays anyway");
}

#[test]
fn an_open_conversation_that_could_not_be_read_is_told_from_an_empty_one() {
    let failed = Error::Protocol("no answer".into());
    let mut s = State {
        status: Status::Ready,
        thread: Some("1".into()),
        threads: vec![sms_thread("1", "Ada", "+100", "Hi", 10)],
        ..State::default()
    };
    note_unreadable(&mut s, &failed, false);
    assert!(s.read_failed);
    assert_eq!(s.status, Status::Ready, "the others are still there");
    note_unreadable(&mut s, &Error::Timeout, false);
    assert!(s.read_failed);
    assert_eq!(s.status, Status::Ready, "too late for one, the others still open and send");
    s.leave_thread();
    assert!(!s.read_failed, "nothing of the next one");

    // One sent from here isn't the phone's.
    s.thread = Some("1".into());
    s.messages = vec![text("local:1", "Hi", 10, true, Some("failed"))];
    note_unreadable(&mut s, &failed, false);
    assert!(s.read_failed);

    // With its texts here, nothing is missing.
    s.messages.push(text("sms:1", "Hi", 5, false, None));
    note_unreadable(&mut s, &failed, true);
    assert!(!s.read_failed);
}

#[test]
fn a_list_the_phone_is_late_with_leaves_the_one_shown_usable() {
    let after = |threads: Vec<SmsThread>, status, error| {
        let mut s = State { status, threads, ..State::default() };
        note_unlisted(&mut s, error);
        assert!(s.threads_error.is_some(), "asked for again when that can help");
        s.status
    };
    let listed = || vec![sms_thread("1", "Ada", "+100", "Hi", 10)];
    for error in [Error::Timeout, Error::Busy, Error::Protocol("no answer".into())] {
        assert_eq!(after(listed(), Status::Ready, error), Status::Ready);
    }
    // Connected again, and late with the first list since.
    assert_eq!(after(listed(), Status::Offline, Error::Timeout), Status::Ready);
    // These are about the phone, not about one answer.
    assert_eq!(after(listed(), Status::Ready, Error::Denied), Status::Off);
    assert_eq!(after(listed(), Status::Ready, Error::Unsupported), Status::Unsupported);
    assert_eq!(after(listed(), Status::Ready, Error::Offline), Status::Offline);
    // With nothing shown, the page says why.
    assert_eq!(after(Vec::new(), Status::Loading, Error::Timeout), Status::Offline);
    assert_eq!(after(Vec::new(), Status::Loading, Error::Busy), Status::Failed);
}

#[test]
fn a_part_that_is_not_a_picture_counts_as_an_attachment() {
    let part = |id: &str| super::SmsPart { id: id.into(), mime: "image/jpeg".into(), size: 10 };
    let message = super::SmsMessage {
        parts: vec![part("shown"), part("loading"), part("odd")],
        ..text("1", "", 1, false, None)
    };
    let pictures = std::collections::HashMap::from([
        ("shown".to_owned(), std::path::PathBuf::from("C:/cache/sms-part-1.jpg")),
        ("odd".to_owned(), std::path::PathBuf::new()),
    ]);
    let json = super::json::message_json(&message, &pictures, None);
    assert_eq!(json["images"], serde_json::json!(["file:///C:/cache/sms-part-1.jpg", ""]));
    assert_eq!(json["attachments"], 1);
}

#[test]
fn a_text_sent_from_here_stays_until_the_phone_lists_it() {
    let shown = vec![
        text("local:1000:1", "on my way", 1_000, true, Some("sent")),
        text("local:2000:2", "not this one", 2_000, true, Some("failed")),
        text("7", "hi", 500, false, None),
    ];
    // The phone hasn't stored it yet (or never will): both stay.
    let kept = super::unlisted_local(&shown, &[text("7", "hi", 500, false, None)]);
    assert_eq!(kept.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["local:1000:1", "local:2000:2"]);
    // Its stored copy arrived, dated a little later: only the failed one stays.
    let page = vec![text("8", " on my way", 4_000, true, Some("sent")), text("7", "hi", 500, false, None)];
    let kept = super::unlisted_local(&shown, &page);
    assert_eq!(kept.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["local:2000:2"]);
    // An incoming text with the same words, or one sent long before, isn't its copy.
    let page = vec![
        text("9", "on my way", 1_500, false, None),
        text("10", "on my way", 1_000 - super::SENT_MATCH_MS - 1, true, Some("sent")),
    ];
    assert_eq!(super::unlisted_local(&shown, &page).len(), 2);
}

/// The link went before the phone answered: its list decides, so it isn't there twice.
#[test]
fn a_text_that_may_have_gone_out_goes_by_the_phones_list() {
    let shown = [text("local:1000:1", "on my way", 1_000, true, Some("unsure"))];
    assert_eq!(super::unlisted_local(&shown, &[]).len(), 1);
    let page = [text("8", "on my way", 4_000, true, Some("sent"))];
    assert!(super::unlisted_local(&shown, &page).is_empty());
    assert!(super::is_copy(&page[0], "on my way ", 1_000));
    assert!(!super::is_copy(&page[0], "on my way", 1_000 + 2 * super::SENT_MATCH_MS));
}

fn sms_thread(id: &str, name: &str, number: &str, snippet: &str, date: i64) -> super::SmsThread {
    super::SmsThread {
        id: id.into(),
        addresses: vec![number.into()],
        names: vec![name.into()],
        snippet: snippet.into(),
        date,
        unread: 0,
        fresh: None,
        photo: None,
    }
}

fn sms_text(id: &str, body: &str, date: i64, outgoing: bool) -> super::SmsMessage {
    super::SmsMessage {
        id: id.into(),
        thread: "t".into(),
        address: "a".into(),
        body: body.into(),
        date,
        outgoing,
        status: None,
        parts: Vec::new(),
        sim: None,
    }
}

#[test]
fn a_text_notification_finds_its_conversation_by_name_or_number() {
    let threads = vec![
        sms_thread("1", "Alice", "+1 555-0100", "see you", 100),
        sms_thread("2", "", "+44 20 7946 0958", "hello", 200),
        sms_thread("3", "Alice", "+1 555-0199", "on my way", 300),
    ];
    // By the contact's name, preferring the one whose latest text it is.
    assert_eq!(super::thread_for_notification(&threads, "alice", "see you", 400).as_deref(), Some("1"));
    // Otherwise the most recent.
    assert_eq!(super::thread_for_notification(&threads, "Alice", "other", 400).as_deref(), Some("3"));
    // A number, written differently than the phone's.
    assert_eq!(super::thread_for_notification(&threads, "020 7946 0958", "hello", 200).as_deref(), Some("2"));
    assert_eq!(super::thread_for_notification(&threads, "Bob", "hi", 400), None);
    // A title that isn't a number never matches by digits.
    assert_eq!(super::thread_for_notification(&threads, "Order 7946 0958", "hi", 400), None);
}

#[test]
fn a_text_notification_finds_its_message() {
    // Newest first.
    let messages = vec![
        sms_text("3", "ok", 300, true),
        sms_text("2", "On my way, back in ten minutes", 250, false),
        sms_text("1", "On my way, back in ten minutes", 100, false),
    ];
    assert_eq!(
        super::message_for_notification(&messages, "On my way, back in ten minutes", 260).as_deref(),
        Some("2")
    );
    assert_eq!(
        super::message_for_notification(&messages, "On my way, back in ten minutes", 90).as_deref(),
        Some("1")
    );
    // The notification cut a long text short.
    assert_eq!(super::message_for_notification(&messages, "On my way, back in…", 255).as_deref(), Some("2"));
    // What was sent from the phone isn't a notification's.
    assert_eq!(super::message_for_notification(&messages, "ok", 300), None);
    assert_eq!(super::message_for_notification(&messages, "", 300), None);
}

#[test]
fn a_text_goes_out_on_the_sim_picked_then_the_conversations_then_the_default() {
    let sim = |id: &str| nectarlink_core::CallSim { id: id.into(), label: format!("SIM {id}") };
    let message = |sim: Option<&str>| super::SmsMessage {
        id: "m".into(),
        thread: "t".into(),
        address: "a".into(),
        body: "b".into(),
        date: 1,
        outgoing: false,
        status: None,
        parts: Vec::new(),
        sim: sim.map(Into::into),
    };
    // One SIM, or none listed: nothing to pick.
    let mut s = super::State {
        sims: super::CallSims { sims: vec![sim("1")], default: Some("1".into()) },
        ..Default::default()
    };
    assert_eq!(s.sim(), None);

    s.sims = super::CallSims { sims: vec![sim("1"), sim("2")], default: None };
    assert_eq!(s.sim().as_deref(), Some("1"), "the first, with no default");
    s.sims.default = Some("2".into());
    assert_eq!(s.sim().as_deref(), Some("2"), "the phone's default");

    // In a conversation, the SIM its newest message used, skipping ones that don't say.
    s.thread = Some("t".into());
    s.messages = vec![message(None), message(Some("1")), message(Some("2"))];
    assert_eq!(s.sim().as_deref(), Some("1"));
    // A SIM that's gone since doesn't count.
    s.messages = vec![message(Some("9"))];
    assert_eq!(s.sim().as_deref(), Some("2"));

    // Picked here wins, for that conversation only.
    s.chosen_sims.insert("t".into(), "1".into());
    assert_eq!(s.sim().as_deref(), Some("1"));
    s.thread = None;
    s.messages.clear();
    assert_eq!(s.sim().as_deref(), Some("2"), "a new conversation has its own");

    // A kept text goes on with its own SIM, and the new message after it doesn't.
    s.resume_sim(Some("1".into()));
    assert_eq!(s.sim().as_deref(), Some("1"));
    s.end_kept_sim();
    assert_eq!(s.sim().as_deref(), Some("2"));
    s.resume_sim(Some("1".into()));
    s.resume_sim(None);
    assert_eq!(s.sim().as_deref(), Some("2"), "another kept text without one");
    // One picked by hand stays, as before.
    s.chosen_sims.insert(String::new(), "1".into());
    s.end_kept_sim();
    assert_eq!(s.sim().as_deref(), Some("1"));
}

/// Its SIM was taken out: it goes out on another only once the user knows.
#[test]
fn a_kept_text_never_goes_out_on_another_sim_unasked() {
    let sim = |id: &str| nectarlink_core::CallSim { id: id.into(), label: format!("SIM {id}") };
    let list = |sims| super::CallSims { sims, default: Some("1".into()) };
    let mut s = super::State::default();
    s.resume_sim(Some("2".into()));
    // Opened again, the phone's SIMs aren't listed yet: it's still for that one.
    assert_eq!(s.sim().as_deref(), Some("2"));
    assert!(!s.lost_kept_sim());
    (s.sims, s.sims_loaded) = (list(vec![sim("1"), sim("2")]), true);
    assert_eq!(s.sim().as_deref(), Some("2"));
    assert!(!s.lost_kept_sim());

    s.sims = list(vec![sim("1")]);
    assert_eq!(s.kept_sim().map(String::as_str), Some("2"), "set aside again, it's still known");
    assert!(s.lost_kept_sim(), "said before it's sent");
    assert!(!s.lost_kept_sim(), "once");
    assert_eq!(s.sim(), None);
    // The same with others to pick from, unless one was picked.
    s.sims = list(vec![sim("1"), sim("3")]);
    s.resume_sim(Some("2".into()));
    assert!(s.lost_kept_sim());
    assert_eq!(s.sim().as_deref(), Some("1"));
}

/// The user typed it again, and it went out: it isn't offered a second time.
#[test]
fn what_was_sent_again_isnt_brought_back() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let phone = DeviceId([35; 32]);
    let text = |to: &str, body: &str, kind| Kept {
        id: 0,
        device: phone,
        to: to.into(),
        name: String::new(),
        body: body.into(),
        attachment: None,
        sim: None,
        kind,
    };
    let sam = "+1 212 555 0100";
    let with_picture = Kept {
        attachment: Some(StagedAttachment { data: vec![1], ..StagedAttachment::default() }),
        ..text(sam, "on my way", KeptKind::Failed)
    };
    keep(text(sam, "on my way", KeptKind::Failed));
    keep(text(sam, "on my way", KeptKind::Draft));
    keep(text(sam, "something else", KeptKind::Failed));
    keep(text("+447700900123", "on my way", KeptKind::Failed));
    keep(with_picture);
    state(|s| s.unsent = vec![("local:1:1".into(), text(sam, "on my way", KeptKind::Failed))]);
    drop_sent_again(&text("+12125550100", " on my way", KeptKind::Failed));
    assert!(state(|s| std::mem::take(&mut s.unsent)).is_empty());
    let left = kept_json(Some(phone));
    let left: Vec<_> = left
        .as_array()
        .unwrap()
        .iter()
        .map(|k| (k["to"] == sam, k["body"].as_str().unwrap(), k["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        left,
        [
            (true, "on my way", "failed"),
            (false, "on my way", "failed"),
            (true, "something else", "failed"),
            (true, "on my way", "draft")
        ],
        "the first is the one with a picture"
    );
    forget_kept(phone);
}

/// Two lists are on their way at once: the one asked for later stays.
#[test]
fn an_older_list_never_takes_the_place_of_a_newer_one() {
    let s = State { threads_from: 5, ..State::default() };
    assert!(s.list_is_newest(6));
    assert!(!s.list_is_newest(4));
}

#[test]
fn recent_conversations_are_bounded_and_keep_the_latest() {
    let mut s = super::State::default();
    let message = |id: &str| super::SmsMessage {
        id: id.into(),
        thread: "t".into(),
        address: "a".into(),
        body: "b".into(),
        date: 1,
        outgoing: false,
        status: None,
        parts: Vec::new(),
        sim: None,
    };
    for i in 0..(super::RECENT_CONVERSATIONS + 3) {
        super::remember_recent(&mut s, i.to_string(), vec![message("m")]);
    }
    assert_eq!(s.recent.len(), super::RECENT_CONVERSATIONS);
    assert!(!s.recent.iter().any(|(t, _)| t == "0"), "the oldest went");
    super::remember_recent(&mut s, "5".into(), vec![message("new")]);
    assert_eq!(s.recent.last().unwrap().0, "5", "reading one again makes it the latest");
    assert_eq!(s.recent.iter().filter(|(t, _)| t == "5").count(), 1);
}

#[test]
fn a_conversation_read_here_stops_counting_until_something_newer_arrives() {
    let mut s = super::State::default();
    assert!(super::note_seen(&mut s, "t", 100).is_none(), "no phone open, nothing to save");
    assert_eq!(s.seen["t"], 100);
    assert!(super::note_seen(&mut s, "t", 100).is_none(), "already known");
    super::note_seen(&mut s, "t", 200);
    assert_eq!(s.seen["t"], 200);
}

use super::*;

fn thread(addresses: &[&str], names: &[&str]) -> SmsThread {
    SmsThread {
        id: "1".into(),
        addresses: addresses.iter().map(|a| (*a).into()).collect(),
        names: names.iter().map(|n| (*n).into()).collect(),
        snippet: String::new(),
        date: 0,
        unread: 0,
        fresh: None,
        photo: None,
    }
}

#[test]
fn conversations_are_named_by_contact_or_number() {
    assert_eq!(title_of(&thread(&["+1555"], &["Sam"])), "Sam");
    assert_eq!(title_of(&thread(&["+1555", "+1666"], &["Sam", ""])), "Sam, +1666");
    assert_eq!(title_of(&thread(&["+1555"], &[])), "+1555");
}

#[test]
fn the_badge_counts_the_new_texts_and_the_rest_are_only_unread() {
    let mut t = thread(&["+1555"], &["Sam"]);
    t.unread = 3;
    let json = thread_json(&t, None, 1);
    assert_eq!((json["unread"].as_u64(), json["fresh"].as_u64()), (Some(3), Some(1)));
}

fn conversations(count: usize) -> Vec<SmsThread> {
    // Two of each date; the higher number comes first.
    (0..count)
        .map(|i| {
            let id = (5000 - i).to_string();
            sms_thread(&id, "Person", &format!("+1555{id}"), "hi", 900_000 - (i / 2) as i64)
        })
        .collect()
}

fn ids_of(threads: &[SmsThread]) -> Vec<&str> {
    threads.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn older_conversations_follow_and_stay_when_the_latest_are_read_again() {
    let all = conversations(150);
    let mut s = State { status: Status::Ready, ..State::default() };
    s.set_first_page(all[..60].to_vec());
    assert!(s.can_list_older());
    // A page ends between the two of a date.
    let last = place_of(&all[59]);
    assert_eq!(s.take_older(&last, all[60..119].to_vec()), Some(()));
    assert_eq!(ids_of(&s.threads), ids_of(&all[..119]));
    // The answer for a list that went on meanwhile changes nothing.
    assert_eq!(s.take_older(&last, all[60..70].to_vec()), None);
    assert_eq!(s.threads.len(), 119);
    assert!(s.can_list_older());

    // One further down got a text: it's at the top, once, and the others stay.
    let mut first = all[..59].to_vec();
    first.insert(0, SmsThread { date: 999_999, ..all[100].clone() });
    s.set_first_page(first);
    assert_eq!(s.threads.len(), 119);
    assert_eq!(s.threads.iter().filter(|t| t.id == all[100].id).count(), 1);
    assert_eq!(s.threads.last().map(|t| t.id.clone()), Some(all[118].id.clone()));

    // An empty page is the end, and more isn't asked for.
    let last = place_of(s.threads.last().unwrap());
    assert_eq!(s.take_older(&last, Vec::new()), Some(()));
    assert!(s.threads_at_end && !s.can_list_older());
}

#[test]
fn a_list_never_paged_is_replaced_whole() {
    let all = conversations(60);
    let mut s = State { status: Status::Ready, ..State::default() };
    s.set_first_page(all.clone());
    // Some were deleted on the phone: fewer than asked for are all there are.
    s.set_first_page(all[..10].to_vec());
    assert_eq!(s.threads.len(), 10);
    assert!(!s.can_list_older());
}

/// The phone has as many as the list asks for, and then one more.
#[test]
fn one_that_drops_off_the_first_page_can_still_be_scrolled_to() {
    let all = conversations(61);
    let mut s = State { status: Status::Ready, ..State::default() };
    s.set_first_page(all[1..].to_vec());
    s.take_older(&place_of(&all[60]), Vec::new());
    assert!(!s.can_list_older(), "those were all");
    s.set_first_page(all[1..].to_vec());
    assert!(!s.can_list_older(), "the same again isn't asked further");
    s.set_first_page(all[..60].to_vec());
    assert!(s.can_list_older());
    assert_eq!(s.take_older(&place_of(&all[59]), all[60..].to_vec()), Some(()));
    assert_eq!(ids_of(&s.threads), ids_of(&all));
}

#[test]
fn conversations_gone_from_the_phone_go_when_all_are_read_again() {
    let all = conversations(200);
    let mut s = State { status: Status::Ready, ..State::default() };
    s.set_first_page(all[..60].to_vec());
    s.take_older(&place_of(&all[59]), all[60..160].to_vec());
    // The 81st is gone; read again to a little further than was listed before.
    let older: Vec<_> = all[60..150].iter().filter(|t| t.id != all[80].id).cloned().collect();
    s.replace_older(&place_of(&all[59]), older, false);
    assert!(!ids_of(&s.threads).contains(&all[80].id.as_str()));
    assert_eq!(s.threads.len(), 159, "those after what was read stay");
    assert!(!s.threads_at_end);
    s.replace_older(&place_of(&all[59]), all[60..70].to_vec(), true);
    assert_eq!(ids_of(&s.threads), ids_of(&all[..70]), "with the end reached, there are no others");
    assert!(s.threads_at_end);
}

/// A number written to long ago: its conversation isn't listed, and isn't taken for a new one.
#[test]
fn a_conversation_from_long_ago_is_asked_for_before_a_new_one_starts() {
    let phone = DeviceId([41; 32]);
    let mut s = State { device: Some(phone), status: Status::Ready, ..State::default() };
    s.set_first_page(conversations(60));
    assert_eq!(select_chat(&mut s, phone, "+1 212 555 0100".into(), "Sam".into()), None);
    assert_eq!(s.wanted_unlisted(), Some(people(&["+1 212 555 0100"])));
    s.know(vec![sms_thread("sam", "Sam", "+12125550100", "long ago", 5)]);
    assert_eq!(s.wanted_unlisted(), None);
    assert_eq!(s.settle_awaited(), Settled::Offered);
    assert_eq!(s.arrived.as_ref().map(|a| a.thread.as_str()), Some("sam"));
    // Open, it's as any other: a text goes to its people.
    s.accept_arrived(phone, s.arrived.as_ref().unwrap().id);
    s.thread = Some("sam".into());
    assert_eq!(s.addresses_of_open(phone, "sam"), Some(people(&["+12125550100"])));
    // And known at once the next time.
    assert_eq!(select_chat(&mut s, phone, "+12125550100".into(), "Sam".into()).as_deref(), Some("sam"));
    // Listed since: once only.
    let mut listed = conversations(59);
    listed.insert(0, sms_thread("sam", "Sam", "+12125550100", "new", 999_999));
    s.set_first_page(listed);
    assert!(s.aside.is_empty());
    // With all of them listed, nobody is asked for.
    s.threads_at_end = true;
    assert_eq!(select_chat(&mut s, phone, "+13125550100".into(), String::new()), None);
    assert_eq!(s.wanted_unlisted(), None);
}

fn found_text(thread: &str, id: &str, date: i64, text: &str) -> SmsFound {
    SmsFound { thread: thread.into(), message: id.into(), date, outgoing: false, text: text.into() }
}

#[test]
fn what_is_found_is_shown_page_by_page_without_what_was_deleted_here() {
    let mut s = State { threads: conversations(3), ..State::default() };
    assert!(s.start_search(" t ").is_none(), "too little to look for");
    let ask = s.start_search(" tea ").unwrap();
    assert_eq!((ask.1.as_str(), ask.2.clone()), ("tea", None));
    let page: Vec<_> =
        (0..50).map(|i| found_text("5000", &format!("sms:{}", 100 - i), 100 - i, "tea")).collect();
    let old = sms_thread("old", "Ada", "+1777", "tea", 1);
    assert!(s.take_found(&ask, Ok((page.clone(), Vec::new()))));
    assert_eq!(s.search.state, Searching::Done);

    // More: after the last one. Asked for once.
    let more = s.search_on().unwrap();
    assert_eq!(more.2, Some(SmsPlace { date: 51, id: "sms:51".into() }));
    assert!(s.search_on().is_none());
    assert!(s.take_found(&more, Ok((vec![found_text("old", "mms:3", 1, "tea")], vec![old]))));
    assert!(!s.search.may_have_more(), "a short page is the last");
    let mut local = messages_local::Local::default();
    assert_eq!(s.found_json(&local).as_array().map(Vec::len), Some(51));
    assert_eq!(s.found_json(&local)[50]["title"], "Ada");

    // Deleted here only: the phone still finds them.
    local.delete_messages("5000", [("sms:100", 100)], None);
    local.delete_thread("old", 1);
    let shown = s.found_json(&local);
    assert_eq!((shown.as_array().map(Vec::len), &shown[0]["id"]), (Some(49), &json!("sms:99")));

    // Typed on: what still fits stays until the phone answers; an answer to the first doesn't count.
    let next = s.start_search("team").unwrap();
    assert!(s.search.found.is_empty());
    assert!(!s.take_found(&ask, Ok((page, Vec::new()))));
    assert!(s.take_found(&next, Err(Searching::Offline)));
    assert_eq!(s.search.state.as_str(), "offline");
    // Cleared, nothing is left of it, nor of the conversations only it knew.
    assert!(s.start_search("").is_none());
    assert_eq!(s.search.state, Searching::Idle);
    assert!(s.aside.is_empty());
}

#[test]
fn what_is_looked_for_never_prints() {
    let mut s = State::default();
    s.start_search("secret").unwrap();
    s.at = Some(found_text("1", "sms:1", 1, "a secret"));
    assert!(!format!("{s:?}").contains("secret"));
}

#[test]
fn a_long_search_is_cut_between_letters() {
    let mut s = State::default();
    let (_, text, _) = s.start_search(&"ж".repeat(400)).unwrap();
    assert_eq!(text.len(), nectarlink_core::SMS_MAX_SEARCH_BYTES);
}

/// Around a message from long ago, the messages here don't reach the newest: nothing may take
/// them for the conversation's latest.
#[test]
fn messages_around_a_found_one_never_mix_with_the_newest() {
    let at = found_text("1", "sms:5", 5, "Hi");
    let mut s = State { thread: Some("1".into()), ..State::default() };
    s.messages = vec![text("sms:90", "new", 90, false, None)];
    s.show_at(Some(at.clone()));
    assert_eq!((s.at.as_ref(), s.focus_message.as_ref()), (Some(&at), None), "not here: to be read");
    // Read, with a text from here that failed.
    s.messages = vec![text("local:1", "?", 95, true, Some("failed")), text("sms:5", "Hi", 5, false, None)];
    s.window = true;
    s.show_at(Some(at));
    assert_eq!((s.at.as_ref(), s.focus_message.as_deref()), (None, Some("sms:5")), "here already");
    assert!(s.window);
    // To the newest: only what was sent from here stays.
    assert!(s.leave_window());
    assert_eq!(s.messages.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["local:1"]);
    assert_eq!(s.focus_message, None);
    assert!(!s.leave_window());
    // Left for another conversation, they aren't kept as its latest.
    s.messages = vec![text("sms:5", "Hi", 5, false, None)];
    s.window = true;
    s.leave_thread();
    assert!(s.recent.is_empty() && !s.window);
}

/// Pictures and photos go after a while, what was read doesn't; and unpairing a phone forgets
/// only what was read on that one.
#[test]
fn old_pictures_go_and_what_was_read_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (gone, other) = (DeviceId([31; 32]), DeviceId([32; 32]));
    let seen = |d: DeviceId| format!("sms-seen-{d}.json");
    let put = |name: &str, days: u64| {
        let path = dir.path().join(name);
        std::fs::write(&path, b"x").unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 3600);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    };
    for name in ["sms-part-1.jpg", "call-1.jpg", "contact-1.jpg", "0123456789abcdef.pic"] {
        put(name, 100);
    }
    put("chat-avatar-1.png", 10);
    put(&seen(gone), 100);
    put(&seen(other), 100);
    let left = || {
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let sorted = |names: &[String]| {
        let mut names = names.to_vec();
        names.sort();
        names
    };
    prune_files_in(dir.path(), std::time::Duration::from_secs(90 * 24 * 3600));
    let kept = ["0123456789abcdef.pic".to_owned(), "chat-avatar-1.png".to_owned(), seen(gone), seen(other)];
    assert_eq!(left(), sorted(&kept));
    clear_files(dir.path(), Some(gone));
    assert_eq!(left(), sorted(&["0123456789abcdef.pic".to_owned(), seen(other)]));
    clear_files(dir.path(), None);
    assert_eq!(left(), ["0123456789abcdef.pic"]);
}

#[test]
fn drafts_outlive_the_page_and_go_when_emptied() {
    save_draft("dev|t1".into(), "half a reply".into());
    assert_eq!(draft("dev|t1"), "half a reply");
    assert_eq!(draft("dev|t2"), "");
    save_draft("dev|t1".into(), String::new());
    assert_eq!(draft("dev|t1"), "");
}

#[test]
fn a_reply_that_didnt_go_out_stays_when_the_conversation_is_read_again() {
    let record = |id: i64, text: &str| ChatMessageRecord {
        id,
        peer: DeviceId([1; 32]),
        thread_id: "chat:a".into(),
        sender: None,
        text: text.into(),
        time_ms: 1,
        self_sent: true,
        avatar: None,
    };
    let shown = |phone| State { device: Some(DeviceId([phone; 32])), ..State::default() };
    let mut s = State { failed_replies: vec![record(-5, "unsent")], ..shown(1) };
    set_chat_messages(&mut s, "chat:a", vec![record(1, "from the phone")]);
    assert_eq!(s.chat_messages.len(), 2);
    assert_eq!(chat_message_json(&s.chat_messages[1], Some("failed"))["status"], "failed");
    assert_eq!(chat_message_json(&record(-6, "x"), None)["status"], "pending");
    set_chat_messages(&mut s, "chat:b", Vec::new());
    assert!(s.chat_messages.is_empty(), "only in its own conversation");

    // The window was closed, or another phone picked, with a chat of the same name.
    let mut s = State { device: Some(DeviceId([2; 32])), ..s.emptied() };
    set_chat_messages(&mut s, "chat:a", Vec::new());
    assert!(s.chat_messages.is_empty(), "another phone's chat, though it's called the same");
    let mut s = State { device: Some(DeviceId([1; 32])), ..s.emptied() };
    set_chat_messages(&mut s, "chat:a", Vec::new());
    assert_eq!(s.chat_messages, [record(-5, "unsent")]);

    // One the phone may have sent goes once the chat has it, and not before.
    s.unsure_replies.insert(-5);
    set_chat_messages(&mut s, "chat:a", vec![record(1, "something else")]);
    assert_eq!(s.chat_messages.len(), 2);
    set_chat_messages(&mut s, "chat:a", vec![record(2, "unsent")]);
    assert_eq!(s.chat_messages.len(), 1);
    assert!(s.failed_replies.is_empty());
}

#[test]
fn only_the_latest_pick_can_finish_in_the_same_composer() {
    let pending = |id| StagedAttachment { pending: Some(id), name: "same.jpg".into(), ..Default::default() };
    let mut s = State { staged_attachment: Some(pending(2)), ..Default::default() };
    assert!(!s.finish_attachment(1, Some(StagedAttachment::default())));
    assert!(s.pending_attachment(2));
    s.staged_attachment = None;
    assert!(!s.finish_attachment(2, Some(StagedAttachment::default())));
    s.staged_attachment = Some(pending(3));
    assert!(s.finish_attachment(3, Some(StagedAttachment::default())));
    assert!(!s.pending_attachment(3));
}

#[test]
fn a_growing_attachment_stops_after_the_first_excess_byte() {
    assert_eq!(read_attachment(std::io::repeat(1), 9).unwrap().len(), 10);
    assert_eq!(read_attachment(&b"fits"[..], 9).unwrap(), b"fits");
}

#[test]
fn a_deleted_chat_stays_hidden_when_a_notification_brings_its_messages_back() {
    let record = |id: i64, time_ms: i64| ChatMessageRecord {
        id,
        peer: DeviceId([1; 32]),
        thread_id: "chat:a".into(),
        sender: Some("Ana".into()),
        text: format!("message {id}"),
        time_ms,
        self_sent: false,
        avatar: None,
    };
    let mut local = crate::messages_local::Local::default();
    local.delete_thread("chat:a", 200);
    // The store has them again (stored anew, so with new row IDs) next to a new one.
    let stored = [record(9, 300), record(7, 100), record(8, 200)];
    let shown = shown_chat_messages(&stored, &local, "chat:a");
    assert_eq!(shown.iter().map(|m| m.id).collect::<Vec<_>>(), [9], "only what came after");
    let shown = shown_chat_messages(&stored, &crate::messages_local::Local::default(), "chat:a");
    assert_eq!(shown.iter().map(|m| m.id).collect::<Vec<_>>(), [7, 8, 9], "oldest first otherwise");
}

#[test]
fn one_time_codes_are_found() {
    let found = |body: &str| one_time_code(body);
    assert_eq!(
        found(
            "Dear Customer,
243928 is your one time password (OTP)."
        ),
        Some("243928".into())
    );
    assert_eq!(found("840941 is your OTP to create JioID"), Some("840941".into()));
    assert_eq!(found("740421 is OTP for Aadhaar (XX3465) valid for 10 mins"), Some("740421".into()));
    // Google's "G-482193" is typed without the "G-".
    assert_eq!(found("G-482193 is your Google verification code."), Some("482193".into()));
    assert_eq!(found("Your code is AB4821CD"), None, "letters stuck to it");
    assert_eq!(found("Use code 1234-5678"), Some("12345678".into()));
    assert_eq!(found("Payment received for Rs. 2000 - thanks"), None, "no code words");
    assert_eq!(found("Your code is ready. Pay Rs.5000 at the counter"), None, "an amount");
    assert_eq!(found("OTP 12"), None, "too short");
    assert_eq!(found("PIN 1,234 used"), None, "a formatted number");
}

#[test]
fn a_named_recipient_replaces_the_previous_chat_without_losing_read_dates() {
    let phone = DeviceId([5; 32]);
    let mut s = State { device: Some(phone), thread: Some("old".into()), ..State::default() };
    s.seen.insert("old".into(), 99);
    assert_eq!(select_chat(&mut s, phone, "BANK-ALERT".into(), String::new()), None);
    assert_eq!(s.thread, None);
    assert_eq!(s.compose_to.as_deref(), Some("BANK-ALERT"));
    assert_eq!(s.seen["old"], 99);
}

fn sam_and_ada(phone: DeviceId) -> State {
    State {
        device: Some(phone),
        threads: vec![
            sms_thread("sam", "Sam", "+1 212 555 0100", "hi", 100),
            sms_thread("ada", "Ada", "+1 312 555 0100", "hello", 200),
        ],
        ..State::default()
    }
}

fn people(numbers: &[&str]) -> Vec<String> {
    numbers.iter().map(|n| (*n).to_owned()).collect()
}

/// A first text's answer comes while someone else is being written to: their conversation
/// isn't opened, whatever the list says later.
#[test]
fn a_sent_text_opens_its_conversation_only_if_nobody_else_was_picked() {
    let phone = DeviceId([21; 32]);
    let sam = people(&["+12125550100"]);
    let mut s = sam_and_ada(phone);

    let (generation, visit) = (s.generation, s.visit);
    s.moved(); // New message, for Ada.
    assert!(!s.await_sent(generation, visit, &sam));
    assert_eq!(s.settle_awaited(), Settled::Nothing);

    // Nobody else: offered, and only the page opens it.
    let visit = s.visit;
    assert!(s.await_sent(generation, visit, &sam));
    assert_eq!(s.settle_awaited(), Settled::Offered);
    assert_eq!(s.thread, None);
    let id = s.arrived.as_ref().unwrap().id;
    assert_eq!(s.arrived.as_ref().unwrap().thread, "sam");
    assert_eq!(s.settle_awaited(), Settled::Nothing, "asked once");

    // New message between the list and the page's answer: too late.
    let mut late = sam_and_ada(phone);
    late.await_sent(0, 0, &sam);
    late.settle_awaited();
    let late_id = late.arrived.as_ref().unwrap().id;
    late.moved();
    assert_eq!(late.accept_arrived(phone, late_id), None);

    // Nor for another phone, whose conversations have the same IDs, nor over a picture.
    assert_eq!(s.accept_arrived(DeviceId([22; 32]), id), None);
    s.staged_attachment = Some(StagedAttachment::default());
    assert_eq!(s.accept_arrived(phone, id), None);
    assert!(s.wanted.is_none() && s.arrived.is_none());
}

/// What was sent goes by the phone and conversation the page showed, not by what opened since.
#[test]
fn a_text_goes_only_to_the_conversation_the_page_shows() {
    let phone = DeviceId([23; 32]);
    let mut s = sam_and_ada(phone);
    s.thread = Some("ada".into());
    assert_eq!(s.addresses_of_open(phone, "ada"), Some(people(&["+1 312 555 0100"])));
    assert_eq!(s.addresses_of_open(phone, "sam"), None, "the page still shows Sam");
    assert_eq!(s.addresses_of_open(DeviceId([24; 32]), "ada"), None);
    assert!(!s.shows(phone, None), "a new message, and a conversation opened under it");
}

#[test]
fn a_text_that_failed_says_so_in_the_conversation_it_was_for() {
    let mut s = sam_and_ada(DeviceId([25; 32]));
    s.thread = Some("sam".into());
    s.messages = vec![text("local:1:1", "for Sam", 1, true, Some("pending"))];
    s.leave_thread();
    s.thread = Some("ada".into());
    assert!(s.set_status("local:1:1", "failed"));
    assert!(!s.set_status("local:2:2", "failed"), "in no conversation here");
    assert!(s.messages.is_empty());
    assert_eq!(s.recent[0].0, "sam");
    assert_eq!(s.recent[0].1[0].status.as_deref(), Some("failed"));
}

/// Minimized, the open conversation isn't being read: what comes counts on the badge, and what
/// was read before doesn't.
#[test]
fn an_open_conversation_counts_again_while_the_window_is_minimized() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let phone = DeviceId([34; 32]);
    state(|s| *s = State { thread: Some("sam".into()), ..sam_and_ada(phone) });
    let came = |date| state(|s| s.threads[0].date = date);
    let seen = || state(|s| s.seen.get("sam").copied());

    set_on_screen(true);
    assert_eq!(open_thread_of(phone).as_deref(), Some("sam"));
    assert_eq!(seen(), Some(100));
    came(300);
    set_on_screen(false);
    assert_eq!(open_thread_of(phone), None);
    assert_eq!(seen(), Some(300), "read before the window was minimized");
    // Then closed to the tray without being looked at.
    came(400);
    set_on_screen(false);
    assert_eq!(seen(), Some(300));
    set_on_screen(true);
    assert_eq!(seen(), Some(400));

    set_on_screen(false);
    state(|s| *s = State::default());
}

/// At a message from long ago, what came in since isn't on the screen: it stays new until the
/// user goes to it.
#[test]
fn a_found_message_doesnt_make_the_newest_read() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let phone = DeviceId([35; 32]);
    set_on_screen(false);
    state(|s| *s = State { thread: Some("sam".into()), window: true, ..sam_and_ada(phone) });
    let seen = || state(|s| s.seen.get("sam").copied());

    set_on_screen(true);
    assert_eq!(open_thread_of(phone), None, "it counts on the badge");
    set_on_screen(false);
    assert_eq!(seen(), None);
    // On its way there it isn't either.
    state(|s| (s.window, s.at) = (false, Some(found_text("sam", "sms:1", 1, "hi"))));
    set_on_screen(true);
    assert_eq!((open_thread_of(phone), note_open_seen().is_some()), (None, false));

    // The newest: read, and again from then on.
    state(|s| s.at = None);
    assert_eq!(open_thread_of(phone).as_deref(), Some("sam"));
    assert!(note_open_seen().is_some());
    assert_eq!(seen(), Some(100));

    set_on_screen(false);
    state(|s| *s = State::default());
}

/// Opened from the search, a conversation keeps its new messages new; opened in the list, not.
#[test]
fn opening_at_a_found_message_leaves_the_new_ones_new() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let phone = DeviceId([36; 32]);
    let mut s = sam_and_ada(phone);
    s.show_at(Some(found_text("sam", "sms:1", 1, "hi")));
    assert!(!s.shows_newest());
    s.show_at(None);
    assert!(s.shows_newest());
}

/// Another phone was picked, or the window closed: what says "Not sent" in a conversation waits
/// above the list, with its picture, and what was deleted or went out after all doesn't.
#[test]
fn a_reply_that_failed_outlives_the_conversation_shown() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let phone = DeviceId([33; 32]);
    let unsent = |body: &str| Kept {
        id: 0,
        device: phone,
        to: "+1 212 555 0100".into(),
        name: "Sam".into(),
        body: body.into(),
        attachment: Some(StagedAttachment::default()),
        sim: Some("2".into()),
        kind: KeptKind::Failed,
    };
    let mut s = sam_and_ada(phone);
    s.thread = Some("sam".into());
    s.messages = vec![
        text("local:4:4", "open", 4, true, Some("failed")),
        text("local:3:3", "deleted", 3, true, Some("failed")),
    ];
    s.recent = vec![("ada".into(), vec![text("local:2:2", "left", 2, true, Some("failed"))])];
    s.unsent = vec![
        ("local:1:1".into(), unsent("on the phone's list since")),
        ("local:2:2".into(), unsent("left")),
        ("local:3:3".into(), unsent("deleted")),
        ("local:4:4".into(), unsent("open")),
    ];
    messages_local::update(phone, |l| l.delete_messages("1", [("local:3:3", 3)], None));
    let generation = s.generation;
    state(|shown| *shown = s);
    state(|s| *s = s.emptied());
    assert_eq!(state(|s| (s.messages.len(), s.unsent.len(), s.left.len())), (0, 0, 0));
    assert_ne!(state(|s| s.generation), generation, "an answer still to come knows");
    let waiting = kept_json(Some(phone));
    let said: Vec<_> =
        waiting.as_array().unwrap().iter().map(|k| (k["body"].as_str(), k["state"].as_str())).collect();
    assert_eq!(said, [(Some("open"), Some("failed")), (Some("left"), Some("failed"))]);
    assert_eq!(waiting[0]["name"], "Sam");
    assert_eq!(waiting[0]["attachment"], true);

    forget_kept(phone);
    messages_local::forget(phone);
    state(|s| *s = State::default());
}

/// A conversation with a text that didn't go out isn't the one forgotten for newer ones.
#[test]
fn a_recent_conversation_with_an_unsent_text_stays() {
    let mut s = State::default();
    remember_recent(&mut s, "unsent".into(), vec![text("local:1:1", "hi", 1, true, Some("failed"))]);
    for i in 0..RECENT_CONVERSATIONS + 3 {
        remember_recent(&mut s, i.to_string(), vec![text("1", "hi", 1, false, None)]);
    }
    assert_eq!(s.recent.len(), RECENT_CONVERSATIONS);
    assert_eq!(s.recent[0].0, "unsent");
}

/// Who a message starts with is handed over once: later it would replace whoever was picked.
#[test]
fn a_recipient_is_handed_to_the_page_once() {
    let phone = DeviceId([26; 32]);
    let mut s = State { device: Some(phone), ..State::default() };
    select_chat(&mut s, phone, "+12125550100".into(), "Sam".into());
    assert_eq!(s.take_compose(DeviceId([27; 32])), None);
    assert_eq!(s.take_compose(phone), Some(("+12125550100".into(), "Sam".into())));
    assert_eq!(s.take_compose(phone), None);
}

/// A picture for the conversation left doesn't go along to someone new.
#[test]
fn a_new_message_starts_without_the_last_ones_picture() {
    let phone = DeviceId([28; 32]);
    let mut s = sam_and_ada(phone);
    s.thread = Some("sam".into());
    s.staged_attachment = Some(StagedAttachment::default());
    assert_eq!(select_chat(&mut s, phone, "+447700900123".into(), String::new()), None);
    assert_eq!(s.staged_attachment, None);
}

/// A link's text waits for its own conversation and goes nowhere else.
#[test]
fn a_links_text_goes_only_where_the_link_does() {
    let phone = DeviceId([29; 32]);
    let link = |s: &mut State| {
        s.moved();
        s.wanted = Some(people(&["+12125550100"]));
        s.link_body = Some("See you at 6".into());
    };
    let mut s = sam_and_ada(phone);
    link(&mut s);
    s.settle_awaited();
    assert!(!s.release_link_body(), "it goes with the conversation offered");
    let id = s.arrived.as_ref().unwrap().id;
    assert_eq!(s.accept_arrived(phone, id), Some(("sam".into(), Some("See you at 6".into()))));

    // Another conversation was opened first.
    link(&mut s);
    s.moved();
    assert!(!s.release_link_body());
    assert_eq!(s.compose_body, None);

    // Not listed: it's for the new message.
    link(&mut s);
    s.threads.clear();
    s.settle_awaited();
    assert!(s.release_link_body());
    assert_eq!(s.compose_body.as_deref(), Some("See you at 6"));
}

/// A list older than the notification doesn't pick one of two people called the same.
#[test]
fn a_clicked_notification_waits_for_the_list_when_unsure() {
    let threads = vec![
        sms_thread("1", "Alex", "+12125550100", "see you", 100),
        sms_thread("2", "Alex", "+13125550100", "on my way", 300),
        sms_thread("3", "Lin", "+13125550199", "ok", 300),
    ];
    assert_eq!(sure_thread_for_notification(&threads, "Alex", "new one"), None);
    assert_eq!(sure_thread_for_notification(&threads, "Alex", "see you").as_deref(), Some("1"));
    assert_eq!(sure_thread_for_notification(&threads, "Lin", "new one").as_deref(), Some("3"));
}

/// Two people whose numbers end alike are two people.
#[test]
fn a_conversation_is_found_only_by_its_own_numbers() {
    for (a, b) in [
        ("+1 (212) 555-0100", "2125550100"),
        ("+33 6 12 34 56 78", "06 12 34 56 78"),
        ("0033612345678", "+33612345678"),
        ("+44 20 7946 0958", "020 7946 0958"),
        ("8 912 345 67 89", "+7 912 345-67-89"),
        ("+52 1 55 1234 5678", "+52 55 1234 5678"),
        ("AMAZON", "Amazon"),
    ] {
        assert!(same_number(a, b), "{a} is {b}");
    }
    for (a, b) in [
        ("+12125550100", "+13125550100"),
        ("2125550100", "3125550100"),
        ("+447911123456", "+17911123456"),
        ("BANK", "AMAZON"),
        ("sam1@example.com", "ada1@example.com"),
        ("BANK 24", "24"),
    ] {
        assert!(!same_number(a, b), "{a} isn't {b}");
    }
    let phone = DeviceId([30; 32]);
    let s = sam_and_ada(phone);
    assert_eq!(conversation_with(&s.threads, &people(&["3125550100"])).as_deref(), Some("ada"));
    // A number without its country that fits two: none, unless written as one of them.
    let threads = vec![
        sms_thread("fr", "", "+33612345678", "", 1),
        sms_thread("es", "", "+34612345678", "", 2),
        sms_thread("local", "", "0612345678", "", 3),
    ];
    assert_eq!(conversation_with(&threads[..2], &people(&["0612345678"])), None);
    assert_eq!(conversation_with(&threads, &people(&["0612345678"])).as_deref(), Some("local"));
    // A group, in any order.
    assert!(same_people(&people(&["+12125550100", "+13125550100"]), &people(&["3125550100", "2125550100"])));
    assert!(!same_people(&people(&["+12125550100"]), &people(&["2125550100", "3125550100"])));
}

/// A number saved without its country can end like a stranger's from another one.
#[test]
fn a_contacts_number_never_opens_another_contacts_conversation() {
    let phone = DeviceId([31; 32]);
    let threads = vec![
        sms_thread("es", "Lucía", "+34612345678", "", 2),
        sms_thread("unknown", "", "+44612345679", "", 1),
    ];
    let with = |number: &str, name: &str| conversation_with_person(&threads, number, name);
    assert_eq!(with("06 12 34 56 78", "Marie"), None);
    for name in ["Lucía", " lucía", "", "0612345678"] {
        assert_eq!(with("06 12 34 56 78", name).as_deref(), Some("es"), "{name}");
    }
    assert_eq!(with("+34 612 345 678", "Lu").as_deref(), Some("es"), "the same number, another name for it");
    assert_eq!(with("0612345679", "Marie").as_deref(), Some("unknown"), "it has no name to go by");

    // A new message instead, and it isn't offered the stranger's later either.
    let mut s = State { device: Some(phone), threads, ..State::default() };
    assert_eq!(select_chat(&mut s, phone, "0612345678".into(), "Marie".into()), None);
    assert_eq!(s.settle_awaited(), Settled::Nothing);
    s.threads.push(sms_thread("fr", "Marie", "+33612345678", "hi", 3));
    assert_eq!(s.settle_awaited(), Settled::Offered);
    assert_eq!(s.arrived.as_ref().unwrap().thread, "fr");
}

#[test]
fn numbers_match_however_they_are_written() {
    assert_eq!(digits("+1 (555) 010-0100"), digits("5550100100"));
    assert_eq!(digits("12"), "12");
}

#[test]
fn a_picture_too_big_for_a_message_is_made_to_fit() {
    use crate::platform::image::{Bitmap, encode_png};
    // Noise, so the PNG is big and a JPEG of it still isn't small.
    let (width, height) = (1600u32, 1200u32);
    let mut seed = 0x2545_F491_u32;
    let bgra: Vec<u8> = (0..width * height * 4)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            if i % 4 == 3 { 255 } else { (seed >> 24) as u8 }
        })
        .collect();
    let png = encode_png(&Bitmap { width, height, bgra }).expect("a PNG");
    assert!(png.len() > MAX_ATTACHMENT_BYTES);
    let Some(jpeg) = shrink_to_fit("image/png", &png) else {
        // Qt without its JPEG writer (a bare test environment) can't shrink.
        eprintln!("no JPEG writer in this Qt: skipped");
        return;
    };
    assert!(jpeg.len() <= MAX_ATTACHMENT_BYTES);
    assert!(jpeg.starts_with(b"\xff\xd8\xff"));
    assert_eq!(shrink_to_fit("image/png", &png[..1000]), None, "what already fits is left alone");
    assert_eq!(shrink_to_fit("image/gif", &png), None, "an animation isn't flattened");
}

#[test]
fn attachment_sizes_and_url_paths_are_formatted() {
    assert_eq!(format_attachment_size(512), "512 B");
    assert_eq!(format_attachment_size(245 * 1024), "245 KB");
    assert_eq!(format_attachment_size(1_468_006), "1.4 MB");
    if cfg!(windows) {
        assert_eq!(
            url_to_path("file:///C:/Users/Sam/My%20Photo.png"),
            PathBuf::from("C:/Users/Sam/My Photo.png")
        );
    }
    // Linux and macOS paths stay absolute.
    assert_eq!(
        url_to_path("file:///home/alice/Pictures/a%20b.png"),
        PathBuf::from("/home/alice/Pictures/a b.png")
    );
    assert_eq!(url_to_path("file://server/share/a.png"), PathBuf::from("//server/share/a.png"));
    assert_eq!(url_to_path("/already/a/path.png"), PathBuf::from("/already/a/path.png"));
}

#[test]
fn what_was_done_to_a_conversation_shows_in_its_row() {
    let mut local = messages_local::Local::default();
    let mut row = json!({ "unread": 0, "snippet": "see you" });
    mark_thread(&mut row, &local, "7", 100);
    assert_eq!((row["unread"].as_u64(), row["markedUnread"].as_bool()), (Some(0), Some(false)));

    // Marked unread counts as one text, and more when the phone has more.
    local.mark_unread("7");
    local.delete_messages("7", [("sms:1", 100)], Some(100));
    mark_thread(&mut row, &local, "7", 100);
    assert_eq!((row["unread"].as_u64(), row["markedUnread"].as_bool()), (Some(1), Some(true)));
    assert_eq!(row["snippet"].as_str(), Some(""));
    let mut busy = json!({ "unread": 4, "snippet": "x" });
    mark_thread(&mut busy, &local, "7", 100);
    assert_eq!(busy["unread"], 4);

    // A newer message: its own text.
    let mut fresh = json!({ "unread": 1, "snippet": "new text" });
    mark_thread(&mut fresh, &local, "7", 200);
    assert_eq!(fresh["snippet"].as_str(), Some("new text"));
}

#[test]
fn texts_deleted_on_the_phone_go_here_too() {
    let shown = || ["30", "20", "10"].map(|id| sms_text(id, "hello", id.parse().unwrap(), false)).to_vec();
    let ids = |texts: Vec<SmsMessage>| texts.into_iter().map(|m| m.id).collect::<Vec<_>>();
    let page = [sms_text("30", "hello", 30, false), sms_text("20", "hello", 20, false)];
    assert_eq!(ids(older_than_page(&mut shown(), &page)), ["10"], "read before, and not in the page");
    assert!(older_than_page(&mut shown(), &[]).is_empty(), "the phone has none left");
}

/// Tests that set the page's state take turns: it's one for the whole app.
static PAGE_STATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A deleted conversation leaves the list, and shows again with a newer message.
#[test]
fn a_deleted_conversation_leaves_the_list_until_a_newer_message() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let device = DeviceId([9; 32]);
    let threads = ["1", "2", "3"]
        .map(|id| sms_thread(id, "Person", &format!("+1555{id}"), "hello", 100 + id.parse::<i64>().unwrap()));
    state(|s| {
        *s = State { device: Some(device), threads: threads.to_vec(), ..State::default() };
    });
    messages_local::update(device, |l| l.delete_thread("2", 102));
    let ids = |v: &View| -> Vec<String> {
        v.threads.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect()
    };

    assert_eq!(ids(&view()), ["3", "1"]);
    state(|s| s.threads[1].date = 500);
    assert_eq!(ids(&view()), ["2", "3", "1"]);

    messages_local::forget(device);
    state(|s| *s = State::default());
}

#[test]
fn a_conversation_back_after_a_deletion_counts_only_newer_texts() {
    // Four unread on the phone, one received after the deletion at 100.
    assert_eq!(unread_after(4, 100, [300, 90, 80, 70]), 1);
    assert_eq!(unread_after(4, 100, [300, 200, 150, 120, 110]), 4, "never more than the phone says");
    assert_eq!(unread_after(2, 100, []), 0);
}

/// What the page asks about a phone no longer shown, or a conversation no
/// longer open, is dropped: IDs repeat from phone to phone.
#[test]
fn a_request_for_another_phone_changes_nothing() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let shown = DeviceId([10; 32]);
    let before = DeviceId([11; 32]);
    let threads = ["1", "2"].map(|id| sms_thread(id, "Person", "+15550", "hello", 100));
    state(|s| {
        *s = State {
            device: Some(shown),
            threads: threads.to_vec(),
            thread: Some("1".into()),
            ..State::default()
        };
    });
    delete_threads(before, vec!["1".into()], false);
    mark_threads_unread(before, vec!["2".into()]);
    delete_messages(before, "1".into(), vec!["sms:1".into()], false);
    delete_messages(shown, "2".into(), vec!["sms:1".into()], false);
    assert_eq!(messages_local::read(before), messages_local::Local::default());
    assert_eq!(messages_local::read(shown), messages_local::Local::default());
    assert_eq!(state(|s| s.thread.clone()).as_deref(), Some("1"), "still open");
    state(|s| *s = State::default());
}

#[test]
fn a_phone_that_could_not_delete_is_told_in_words_and_never_by_its_own_reason() {
    let said = |e: Error| delete_problem(&e);
    for e in [Error::Offline, Error::Timeout, Error::NotPaired, Error::Network("x".into())] {
        assert!(said(e).contains("isn't connected"));
    }
    assert!(said(Error::Denied).contains("Messages are off"));
    assert!(said(Error::Unsupported).contains("doesn't allow"));
    let refused = said(Error::Protocol("INTERNAL: the phone couldn't do it".into()));
    assert!(refused.contains("refused"), "{refused}");
    // The PC's own side is always said to be done, and the phone's reason is not repeated.
    for e in [Error::Offline, Error::Denied, Error::Unsupported, Error::Protocol("secret".into())] {
        let text = said(e);
        assert!(text.starts_with("Deleted on this PC only."), "{text}");
        assert!(!text.contains("secret") && !text.contains("INTERNAL"));
    }
}

#[test]
fn a_picture_is_saved_under_its_own_kind_of_name() {
    assert_eq!(picture_mime(b"\x89PNG\r\n\x1a\nrest"), "image/png");
    assert_eq!(picture_mime(b"\xff\xd8\xff\xe0"), "image/jpeg");
    assert_eq!(picture_mime(b""), "image/jpeg");
    let suggestion = picture_save_suggestion("file:///cache/sms-part-1.png");
    assert!(suggestion.starts_with("file://") && suggestion.ends_with("/Picture.png"), "{suggestion}");
    assert!(picture_save_suggestion("file:///cache/sms-part-2").ends_with("/Picture.jpg"));
}

#[test]
fn hiding_chat_apps_keeps_sms_and_rcs_in_view() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let device = DeviceId([12; 32]);
    let make_chat =
        |thread_id: &str, app: &str, app_name: &str, title: &str, updated_ms: i64| ChatThreadRecord {
            peer: device,
            thread_id: thread_id.into(),
            app: app.into(),
            app_name: app_name.into(),
            notification_key: thread_id.into(),
            reply_action_id: Some("r1".into()),
            title: title.into(),
            is_group: false,
            snippet: "hi".into(),
            last_sender: None,
            updated_ms,
            unread: 1,
            active: true,
            avatar: None,
            app_icon: None,
        };
    let rcs = make_chat(
        "chat:com.google.android.apps.messaging:carol",
        "com.google.android.apps.messaging",
        "Google Messages",
        "Carol",
        150,
    );
    let telegram =
        make_chat("chat:org.telegram.messenger:alice", "org.telegram.messenger", "Telegram", "Alice", 200);
    set_show_chat_apps(true);
    state(|s| {
        *s = State {
            device: Some(device),
            threads: vec![sms_thread("1", "Bob", "+1555", "sms", 100)],
            chat_threads: vec![telegram.clone(), rcs.clone()],
            thread: Some(telegram.thread_id.clone()),
            app_filter: String::new(),
            status: Status::Ready,
            ..State::default()
        };
    });

    let shown = view();
    assert_eq!(shown.threads.as_array().unwrap().len(), 3);
    assert!(shown.has_chat_threads);
    assert_eq!(shown.available_apps.as_array().unwrap().len(), 4);

    // With a third-party chat and filter active, turning chat apps off hides Telegram
    // and closes/clears them while keeping SMS and RCS threads from the phone's SMS app.
    state(|s| s.app_filter = "org.telegram.messenger".into());
    set_show_chat_apps(false);
    let sms_and_rcs = view();
    let ids: Vec<&str> =
        sms_and_rcs.threads.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["chat:com.google.android.apps.messaging:carol", "1"]);
    assert!(sms_and_rcs.has_chat_threads);
    assert_eq!(sms_and_rcs.thread, None, "an open third-party chat closes when chat apps are turned off");
    assert_eq!(sms_and_rcs.app_filter, "");
    assert_eq!(sms_and_rcs.available_apps.as_array().unwrap().len(), 3);
    assert!(chat_app_visible("com.google.android.apps.messaging"));
    assert!(!chat_app_visible("org.telegram.messenger"));
    // The local API gives out the same ones, so its list and its total agree.
    let hidden = BTreeSet::from(["com.google.android.apps.messaging".to_owned()]);
    assert!(lists_chats_of("com.google.android.apps.messaging", &BTreeSet::new()));
    assert!(!lists_chats_of("com.google.android.apps.messaging", &hidden));
    assert!(!lists_chats_of("org.telegram.messenger", &BTreeSet::new()));

    // An open RCS chat from an SMS app stays open when turning third-party chat apps off.
    set_show_chat_apps(true);
    state(|s| s.thread = Some(rcs.thread_id.clone()));
    set_show_chat_apps(false);
    assert_eq!(state(|s| s.thread.clone()), Some(rcs.thread_id.clone()));

    // Without RCS threads, only SMS remains and chat filter chips hide.
    state(|s| {
        s.chat_threads = vec![telegram];
        s.thread = None;
    });
    let sms_only = view();
    let ids: Vec<&str> =
        sms_only.threads.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["1"]);
    assert!(!sms_only.has_chat_threads);
    assert_eq!(sms_only.available_apps.as_array().unwrap().len(), 2);

    set_show_chat_apps(true);
    state(|s| *s = State::default());
}

#[test]
fn mark_all_read_respects_active_app_filter_and_hidden_apps() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let device = DeviceId([13; 32]);
    let make_chat = |thread_id: &str, app: &str, unread: u32| ChatThreadRecord {
        peer: device,
        thread_id: thread_id.into(),
        app: app.into(),
        app_name: app.into(),
        notification_key: thread_id.into(),
        reply_action_id: None,
        title: thread_id.into(),
        is_group: false,
        snippet: "hi".into(),
        last_sender: None,
        updated_ms: 200,
        unread,
        active: true,
        avatar: None,
        app_icon: None,
    };
    let mut s = State {
        device: Some(device),
        threads: vec![SmsThread { unread: 2, ..sms_thread("t1", "Sam", "+1555", "hi", 150) }],
        chat_threads: vec![
            make_chat("chat:com.whatsapp:1", "com.whatsapp", 3),
            make_chat("chat:org.telegram.messenger:1", "org.telegram.messenger", 4),
        ],
        ..State::default()
    };

    assert!(filter_matches_sms(""));
    assert!(filter_matches_sms(" sms "));
    assert!(!filter_matches_sms("com.whatsapp"));
    assert!(filter_matches_chat("", "com.whatsapp"));
    assert!(!filter_matches_chat("sms", "com.whatsapp"));
    assert!(filter_matches_chat("com.whatsapp", "com.whatsapp"));
    assert!(!filter_matches_chat("com.whatsapp", "org.telegram.messenger"));

    // Filter to WhatsApp: only WhatsApp chat is cleared; SMS and Telegram remain untouched.
    let hidden = std::collections::BTreeSet::from(["org.telegram.messenger".to_owned()]);
    let done = mark_read_in_state(&mut s, &hidden, ReadScope::Filter("com.whatsapp"));
    assert!(!done.seen_changed);
    assert_eq!(done.clear_local, ["chat:com.whatsapp:1"]);
    assert!(done.sms_for_phone.is_empty());
    assert_eq!(done.chats_read, ["chat:com.whatsapp:1"]);
    assert_eq!(s.chat_threads[0].unread, 0);
    assert_eq!(s.chat_threads[1].unread, 4);
    assert!(!s.seen.contains_key("t1"));

    // Filter to "sms": SMS seen timestamp advances, hidden Telegram stays unread.
    let done = mark_read_in_state(&mut s, &hidden, ReadScope::Filter("sms"));
    assert!(done.seen_changed);
    assert_eq!(done.clear_local, ["t1"]);
    assert_eq!(done.sms_for_phone, [("t1".to_owned(), 150)]);
    assert!(done.chats_read.is_empty());
    assert_eq!(s.seen.get("t1").copied(), Some(150));

    // A filter on an app since hidden marks what the list shows: everything still shown.
    let done = mark_read_in_state(&mut s, &hidden, ReadScope::Filter("org.telegram.messenger"));
    assert_eq!(done.clear_local, ["t1", "chat:com.whatsapp:1"]);
    assert!(done.chats_read.is_empty());
    assert_eq!(s.chat_threads[1].unread, 4);

    state(|s| *s = State::default());
}

/// Mark as read on chosen conversations: only those, and the phone is asked only about the
/// texts it calls unread.
#[test]
fn mark_read_on_chosen_conversations_marks_only_those() {
    // Which chats are shown is the app's: another test may be changing it.
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let device = DeviceId([14; 32]);
    let chat = |thread_id: &str, app: &str, unread: u32| ChatThreadRecord {
        peer: device,
        thread_id: thread_id.into(),
        app: app.into(),
        app_name: app.into(),
        notification_key: thread_id.into(),
        reply_action_id: None,
        title: thread_id.into(),
        is_group: false,
        snippet: "hi".into(),
        last_sender: None,
        updated_ms: 200,
        unread,
        active: true,
        avatar: None,
        app_icon: None,
    };
    let mut s = State {
        device: Some(device),
        threads: vec![
            SmsThread { unread: 2, ..sms_thread("t1", "Sam", "+1555", "hi", 150) },
            sms_thread("t2", "Ada", "+1556", "hi", 160),
            SmsThread { unread: 1, ..sms_thread("t3", "Lin", "+1557", "hi", 170) },
        ],
        chat_threads: vec![
            chat("chat:com.whatsapp:1", "com.whatsapp", 3),
            chat("chat:com.whatsapp:2", "com.whatsapp", 5),
        ],
        ..State::default()
    };
    let hidden = std::collections::BTreeSet::new();
    let ids: std::collections::BTreeSet<String> =
        ["t1", "t2", "chat:com.whatsapp:1"].map(String::from).into();
    let done = mark_read_in_state(&mut s, &hidden, ReadScope::Ids(&ids));
    assert!(done.seen_changed);
    assert_eq!(done.clear_local, ["t1", "t2", "chat:com.whatsapp:1"]);
    assert_eq!(done.sms_for_phone, [("t1".to_owned(), 150)], "t2 is read on the phone already");
    assert_eq!(done.chats_read, ["chat:com.whatsapp:1"]);
    assert_eq!((s.seen.get("t1").copied(), s.seen.get("t2").copied()), (Some(150), Some(160)));
    assert!(!s.seen.contains_key("t3"), "not chosen");
    assert_eq!((s.chat_threads[0].unread, s.chat_threads[1].unread), (0, 5));

    // Again: nothing new to save; the phone still calls t1 unread until it says otherwise.
    let done = mark_read_in_state(&mut s, &hidden, ReadScope::Ids(&ids));
    assert!(!done.seen_changed);
    assert!(done.chats_read.is_empty());
    assert_eq!(done.sms_for_phone, [("t1".to_owned(), 150)]);
}

/// Archived conversations are listed apart, still with their unread count.
#[test]
fn archived_conversations_are_listed_apart() {
    let _turn = PAGE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let device = DeviceId([15; 32]);
    let threads = ["1", "2", "3"].map(|id| SmsThread {
        unread: 1,
        ..sms_thread(id, "Person", &format!("+1555{id}"), "hello", 100 + id.parse::<i64>().unwrap())
    });
    state(|s| {
        *s = State { device: Some(device), threads: threads.to_vec(), ..State::default() };
    });
    messages_local::update(device, |l| {
        l.archive_thread("1");
        l.archive_thread("3");
    });
    let ids = |list: &Value| -> Vec<String> {
        list.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect()
    };
    let v = view();
    assert_eq!(ids(&v.threads), ["2"]);
    assert_eq!(ids(&v.archived_threads), ["3", "1"], "newest first");
    assert!(v.archived_threads.as_array().unwrap().iter().all(|t| t["archived"] == true));
    assert_eq!(v.archived_threads[0]["unread"], 1);
    assert_eq!(v.threads[0]["archived"], false);

    messages_local::update(device, |l| l.unarchive_thread("3"));
    let v = view();
    assert_eq!(ids(&v.threads), ["3", "2"]);
    assert_eq!(ids(&v.archived_threads), ["1"]);

    messages_local::forget(device);
    state(|s| *s = State::default());
}

#[test]
fn a_text_link_starts_on_a_phone_that_can_text() {
    use super::pick_link_phone as pick;
    // Each phone: (can text from here, connected).
    let phones = [(true, false), (false, true), (true, true), (true, true)];
    assert_eq!(pick(Some(3), &phones), Some(3), "the one shown");
    assert_eq!(pick(Some(1), &phones), Some(2), "the one shown can't text");
    assert_eq!(pick(Some(0), &phones), Some(2), "the one shown is away");
    assert_eq!(pick(None, &phones), Some(2));
    assert_eq!(pick(Some(9), &phones), Some(2), "gone from the list");
    let away = [(false, true), (true, false), (true, false)];
    assert_eq!(pick(Some(2), &away), Some(2), "none connected: the one shown");
    assert_eq!(pick(Some(0), &away), Some(1), "none connected: the first that can text");
    assert_eq!(pick(Some(0), &[(false, true), (false, false)]), None);
    assert_eq!(pick(None, &[]), None);
}

/// A chat's notification asks for the texts again only when the phone may give them now, and
/// one that doesn't allow it is asked once it does (#1729).
#[test]
fn the_phones_list_is_asked_for_again_only_when_that_can_help() {
    use super::Error;
    let after = |threads_error| {
        let s = super::State { threads_error, ..super::State::default() };
        (s.list_owed(), s.list_refused())
    };
    // Read, and there are none.
    assert_eq!(after(None), (false, false));
    for error in [Error::Denied, Error::Unsupported] {
        assert_eq!(after(Some(error)), (false, true));
    }
    for error in [Error::Timeout, Error::Offline, Error::Busy] {
        assert_eq!(after(Some(error)), (true, false));
    }
}

/// An app that starts without its chats (#1810) has no pictures of them, and still knows
/// which of the phone's texts were read.
#[test]
fn starting_without_chats_takes_their_pictures() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("cache").join("images");
    super::clear_files_at(data.path());
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["sms-part-1.jpg", "mms-2.jpg", "chat-avatar-1.png", "sms-seen-a.json", "call-1.jpg"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    super::clear_files_at(data.path());
    let mut left: Vec<_> =
        std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["call-1.jpg", "sms-seen-a.json"]);
}

/// The plain copies of chats' pictures are only there while the app runs.
#[test]
fn the_plain_copies_of_chats_pictures_go() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("cache").join("images");
    super::clear_chat_pictures_at(data.path());
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["chat-avatar-1.png", "chat-avatar-2.jpg", "chat-app-1.png", "sms-1.jpg"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    super::clear_chat_pictures_at(data.path());
    assert!(!dir.join("chat-avatar-1.png").exists() && !dir.join("chat-avatar-2.jpg").exists());
    assert!(dir.join("chat-app-1.png").exists() && dir.join("sms-1.jpg").exists());
}

#[test]
fn leaving_a_conversation_and_stale_pages_preserve_loading_older() {
    let mut s = super::State {
        generation: 3,
        thread: Some("1".into()),
        loading_older: true,
        older_load: 1,
        more: true,
        ..super::State::default()
    };

    // Switching away clears the previous conversation's in-flight older-page flag
    // and invalidates its request token.
    s.leave_thread();
    assert!(!s.loading_older);

    // In the newly opened conversation, stale older-page responses from another
    // conversation or generation must not clear its active `loading_older` flag.
    s.thread = Some("2".into());
    s.older_load = s.older_load.wrapping_add(1);
    let b_token = s.older_load;
    s.loading_older = true;
    assert!(!super::accept_messages_page(&mut s, 3, "1", Some(1)));
    assert!(s.loading_older);
    assert!(!super::accept_messages_page(&mut s, 2, "2", Some(b_token)));
    assert!(s.loading_older);

    // A refresh of the active conversation leaves `loading_older` on until its own load finishes.
    assert!(super::accept_messages_page(&mut s, 3, "2", None));
    assert!(s.loading_older);
    assert!(super::accept_messages_page(&mut s, 3, "2", Some(b_token)));
    assert!(!s.loading_older);

    // A -> B -> A reopen sequence: leaving A and reopening A must reject the
    // earlier visit's in-flight older-page reply (same generation and thread ID)
    // so it cannot clear the reopened visit's load or merge duplicate IDs.
    s.leave_thread();
    s.thread = Some("1".into());
    assert!(!super::accept_messages_page(&mut s, 3, "1", Some(1)));
    s.older_load = s.older_load.wrapping_add(1);
    let reopened_token = s.older_load;
    s.loading_older = true;
    assert!(!super::accept_messages_page(&mut s, 3, "1", Some(1)));
    assert!(s.loading_older);
    assert!(super::accept_messages_page(&mut s, 3, "1", Some(reopened_token)));
    assert!(!s.loading_older);
}
