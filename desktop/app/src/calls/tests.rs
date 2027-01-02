// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn concurrent_dials_share_one_start_per_phone_and_number() {
    let starts = DialStarts::default();
    let phone = DeviceId([1; 32]);
    let now = Instant::now();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| starts.claim(phone, "123", now));
        let second = scope.spawn(|| starts.claim(phone, "123", now));
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    assert!(starts.claim(phone, "124", now));
    assert!(starts.claim(DeviceId([2; 32]), "123", now));
    assert!(!starts.claim(phone, "123", now + Duration::from_millis(1999)));
    assert!(starts.claim(phone, "123", now + Duration::from_secs(2)));
}

#[test]
fn contacts_that_cant_be_read_leave_the_list_as_it_was() {
    assert!(keeps_contacts(800, 0, true), "the first page failed");
    assert!(keeps_contacts(800, 200, true), "a later one did");
    assert!(!keeps_contacts(0, 200, true), "some are better than none");
    assert!(!keeps_contacts(100, 200, true));
    assert!(!keeps_contacts(800, 0, false), "there are none now");
}

fn logged(id: &str, number: &str, date: i64) -> CallLogEntry {
    CallLogEntry {
        id: id.into(),
        number: number.into(),
        name: None,
        photo: None,
        direction: "incoming".into(),
        date,
        duration: 0,
    }
}

#[test]
fn calls_cleared_on_the_phone_go_here_too() {
    let shown = || vec![logged("3", "1", 30), logged("2", "1", 20), logged("1", "1", 10)];
    let page = [logged("3", "1", 30), logged("2", "1", 20)];
    let older = older_than_page(&mut shown(), &page);
    assert_eq!(older.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["1"], "read before");
    assert!(older_than_page(&mut shown(), &[]).is_empty(), "the phone has none left");
}

#[tokio::test(start_paused = true)]
async fn a_phone_is_asked_again_before_a_list_is_emptied() {
    use std::cell::RefCell;
    // What the phone answers, one after the other, with what the page shows meanwhile.
    let ask = |answers: Vec<Result<Vec<u8>, &'static str>>, shown: bool| async move {
        let left = RefCell::new(answers.into_iter());
        let start = tokio::time::Instant::now();
        let got = asked_twice(|| std::future::ready(left.borrow_mut().next().unwrap()), || shown).await;
        assert_eq!(left.borrow_mut().by_ref().count(), 0, "asked as often as expected");
        (got, start.elapsed().as_secs())
    };
    assert_eq!(ask(vec![Ok(vec![]), Ok(vec![1])], true).await, (Ok(vec![1]), 1), "it was only busy");
    assert_eq!(ask(vec![Ok(vec![]), Ok(vec![])], true).await, (Ok(vec![]), 1), "there really are none");
    assert_eq!(ask(vec![Ok(vec![]), Err("gone")], true).await, (Err("gone"), 1));
    assert_eq!(ask(vec![Ok(vec![])], false).await, (Ok(vec![]), 0), "nothing would go");
    assert_eq!(ask(vec![Ok(vec![2])], true).await, (Ok(vec![2]), 0));
    assert_eq!(ask(vec![Err("offline")], true).await, (Err("offline"), 0));

    let mut s = PageState { generation: 4, log: vec![logged("1", "1", 10)], ..PageState::default() };
    assert!(shows_calls(&s, 4) && !shows_calls(&s, 3), "another phone's since");
    s.log.clear();
    assert!(!shows_calls(&s, 4));
}

#[test]
fn the_command_palette_leaves_the_calls_page_on_its_phone() {
    let (shown, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let mut s = PageState {
        device: Some(shown),
        generation: 4,
        log_status: Status::Ready,
        contacts_status: Status::Ready,
        log: vec![logged("1", "555 0101", 10)],
        ..PageState::default()
    };
    assert_eq!(palette_page(&mut s, other, true), (Vec::new(), false, false));
    assert_eq!((s.device, s.generation, s.log.len()), (Some(shown), 4, 1));
    let (people, _, need_log) = palette_page(&mut s, shown, true);
    assert_eq!(people, [("555 0101".to_owned(), "555 0101".to_owned())]);
    assert!(!need_log);

    // Nothing shown yet: the first device that has calls or contacts, not a PC before it.
    let mut s = PageState::default();
    assert_eq!(palette_page(&mut s, other, false), (Vec::new(), false, false));
    assert_eq!(s.device, None);
    assert_eq!(palette_page(&mut s, shown, true), (Vec::new(), true, true));
    assert_eq!(s.device, Some(shown));
}

#[test]
fn a_calls_clock_starts_on_this_pcs_time() {
    let now = 1_000_000;
    // Just answered, by a phone whose clock runs 4 s ahead: it starts now.
    assert_eq!(local_since(None, Some(now + 4_000), now), Some(now));
    // Already going when this PC heard of it: the phone's time.
    assert_eq!(local_since(None, Some(now - 600_000), now), Some(now - 600_000));
    // The same call again keeps what was chosen, even when the phone says otherwise.
    assert_eq!(local_since(Some(Some(now - 5_000)), Some(now + 4_000), now), Some(now - 5_000));
    assert_eq!(local_since(None, None, now), None);
}

fn call(name: Option<&str>, number: Option<&str>) -> CallState {
    CallState {
        id: "1".into(),
        state: "ringing".into(),
        incoming: true,
        number: number.map(Into::into),
        name: name.map(Into::into),
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    }
}

#[test]
fn a_ring_silenced_on_the_phone_or_here_stays_silenced_until_another_call() {
    let rang = call(Some("Sam"), Some("+1555"));
    assert!(!ring_silenced(None, &rang));
    assert!(!ring_silenced(Some(&rang), &rang));
    // The phone says its ringer stopped (its volume key, or a PC's Silence).
    let silenced = CallState { silenced: true, ..rang.clone() };
    assert!(ring_silenced(Some(&rang), &silenced));
    // Silenced here, then the phone reports the call again (now with a name).
    let named = CallState { name: Some("Sam Doe".into()), ..rang.clone() };
    assert!(ring_silenced(Some(&silenced), &named));
    // Another call rings out loud.
    let next = CallState { id: "2".into(), ..rang };
    assert!(!ring_silenced(Some(&silenced), &next));
}

#[test]
fn an_answered_or_missed_call_keeps_the_photo_it_rang_with() {
    let dir = tempfile::tempdir().unwrap();
    let device = DeviceId([7; 32]);
    let mut ringing = call(Some("Sam"), Some("+1555"));
    assert_eq!(caller_photo_in(dir.path(), device, &ringing), None, "no photo, none kept");

    // A JPEG of 8 by 8, as far as its size.
    let photo = b"\xff\xd8\xff\xc0\0\x11\x08\0\x08\0\x08".to_vec();
    ringing.photo = Some(photo.clone());
    let kept = caller_photo_in(dir.path(), device, &ringing).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), photo);

    // The phone stops sending the photo once the call is answered or over.
    let answered = CallState { state: "active".into(), photo: None, ..ringing.clone() };
    assert_eq!(caller_photo_in(dir.path(), device, &answered), Some(kept.clone()));
    let switched = CallState { number: Some("+1666".into()), ..answered };
    assert_eq!(caller_photo_in(dir.path(), device, &switched), None);
    let missed = CallState { state: "ended".into(), missed: true, photo: None, ..ringing.clone() };
    assert_eq!(caller_photo_in(dir.path(), device, &missed), Some(kept));

    // What isn't a picture isn't kept.
    let odd = CallState { id: "3".into(), photo: Some(b"<svg/>".to_vec()), ..ringing.clone() };
    assert_eq!(caller_photo_in(dir.path(), device, &odd), None);

    // Nor is one too narrow to scale, 8 by 16,000.
    let narrow = [&photo[..7], b"\x3e\x80\0\x08"].concat();
    let narrow = CallState { id: "4".into(), photo: Some(narrow), ..ringing.clone() };
    assert_eq!(caller_photo_in(dir.path(), device, &narrow), None);

    let another = CallState { id: "2".into(), photo: None, ..ringing };
    assert_eq!(caller_photo_in(dir.path(), device, &another), None, "another call's photo isn't reused");
}

#[test]
fn calls_follow_the_phones_do_not_disturb_only_when_asked() {
    for phone_dnd in [false, true] {
        for quiet in [None, Some(false), Some(true)] {
            assert!(!quiet_for_dnd(false, phone_dnd, quiet), "setting off: always pops up");
        }
    }
    // The phone says what its Do Not Disturb does with this call.
    assert!(quiet_for_dnd(true, true, Some(true)));
    assert!(!quiet_for_dnd(true, true, Some(false)), "a caller DND lets through still rings");
    assert!(quiet_for_dnd(true, false, Some(true)), "the phone's word wins over a late toggle");
    assert!(!quiet_for_dnd(true, false, Some(false)));
    // A phone that doesn't say (0.1.6): quiet whenever it's on DND.
    assert!(quiet_for_dnd(true, true, None));
    assert!(!quiet_for_dnd(true, false, None));
}

#[test]
fn a_call_rings_quietly_when_dnd_or_the_ringer_keeps_it_quiet() {
    // Do Not Disturb, as the phone says for this call or, from 0.1.6, its toggle.
    assert!(rings_quietly(Some(true), false, Some("ring")));
    assert!(!rings_quietly(Some(false), true, Some("ring")), "a caller DND lets through");
    assert!(rings_quietly(None, true, None));
    assert!(!rings_quietly(None, false, None), "nothing known: it rings");
    // The ringer on vibrate or silent: no ringtone, whatever DND does.
    assert!(rings_quietly(Some(false), false, Some("vibrate")));
    assert!(rings_quietly(None, false, Some("silent")));
    assert!(!rings_quietly(Some(false), false, Some("ring")));
    assert!(!rings_quietly(None, false, Some("bogus")));
}

#[test]
fn media_is_seen_to_once_per_call() {
    use CallMedia::{Lower, Nothing, Pause};
    // A call that rings out loud pauses or lowers at once, as chosen.
    assert_eq!(media_for_call(false, Pause, true, false), (Some(Pause), true));
    assert_eq!(media_for_call(false, Lower, true, false), (Some(Lower), true));
    // Then later updates (answered, muted) leave it: music played again stays on.
    assert_eq!(media_for_call(true, Pause, true, false), (None, true));
    assert_eq!(media_for_call(true, Lower, false, true), (None, true));
    // Nothing does nothing, and the call is seen to.
    assert_eq!(media_for_call(false, Nothing, true, false), (None, true));
    assert_eq!(media_for_call(false, Nothing, false, true), (None, true));
}

#[test]
fn a_call_the_phone_keeps_quiet_leaves_media_until_its_answered() {
    use CallMedia::{Lower, Pause};
    // Ringing quietly: nothing yet, and not seen to.
    let (now, handled) = media_for_call(false, Pause, true, true);
    assert_eq!(now, None);
    assert!(!handled);
    // Answered: it isn't ringing anymore, so the media pauses now.
    assert_eq!(media_for_call(handled, Pause, true, false), (Some(Pause), true));
    assert_eq!(media_for_call(false, Lower, true, true), (None, false));
    // Asked to act on quiet calls too: at once.
    assert_eq!(media_for_call(false, Pause, false, true), (Some(Pause), true));
    assert_eq!(media_for_call(false, Lower, false, true), (Some(Lower), true));
}

#[test]
fn the_call_media_setting_reads_back() {
    for media in CallMedia::ALL {
        set_call_media(media.key(), false);
        assert_eq!(call_media(), *media);
        assert!(!CALL_MEDIA_SKIP_QUIET.load(Ordering::Relaxed));
    }
    set_call_media("bogus", true);
    assert_eq!(call_media(), CallMedia::Pause);
    assert!(CALL_MEDIA_SKIP_QUIET.load(Ordering::Relaxed));
}

#[test]
fn callers_are_named_as_well_as_known() {
    assert_eq!(caller(&call(Some("Sam"), Some("+1555"))), "Sam");
    assert_eq!(caller(&call(Some(" "), Some("+1555"))), "+1555");
    assert_eq!(caller(&call(None, None)), "Unknown caller");
}

#[test]
fn call_log_and_contacts_view_matches_numbers_and_formats_json() {
    use nectarlink_core::ContactNumber;

    page_state(|s| {
        *s = PageState {
            log_status: Status::Ready,
            contacts_status: Status::Ready,
            log: vec![
                CallLogEntry {
                    id: "10".into(),
                    number: "+1 (555) 010-1001".into(),
                    name: None,
                    photo: None,
                    direction: "missed".into(),
                    date: 1700000000000,
                    duration: 0,
                },
                CallLogEntry {
                    id: "9".into(),
                    number: "+15550109999".into(),
                    name: Some("Explicit Name".into()),
                    photo: None,
                    direction: "outgoing".into(),
                    date: 1699990000000,
                    duration: 95,
                },
            ],
            contacts: vec![Contact {
                id: "c1".into(),
                name: "Alice Rivera".into(),
                numbers: vec![ContactNumber { number: "555-010-1001".into(), label: Some("Mobile".into()) }],
                starred: true,
                photo: None,
            }],
            ..PageState::default()
        };
    });

    let v = view();
    assert_eq!(v.log_status, Status::Ready);
    assert_eq!(v.contacts_status, Status::Ready);
    let log = v.call_log.as_array().unwrap();
    assert_eq!(log.len(), 2);
    // Matched to Alice Rivera by trailing digits!
    assert_eq!(log[0]["name"], "Alice Rivera");
    assert_eq!(log[0]["direction"], "missed");
    assert_eq!(log[1]["name"], "Explicit Name");
    assert_eq!(log[1]["duration"], 95);

    let contacts = v.contacts.as_array().unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0]["name"], "Alice Rivera");
    assert_eq!(contacts[0]["starred"], true);
    assert_eq!(contacts[0]["numbers"][0]["label"], "Mobile");

    assert_eq!(dial_problem(&Error::Denied), "Calls are turned off for this phone.");
    assert_eq!(dial_problem(&Error::Offline), "The phone isn't connected.");
}

#[test]
fn the_sim_is_the_picked_one_then_the_phones_default_then_the_first() {
    use nectarlink_core::CallSim;
    let sim = |id: &str| CallSim { id: id.into(), label: format!("SIM {id}") };
    let two = CallSims { sims: vec![sim("1"), sim("2")], default: None };
    assert_eq!(sim_from(&two, None).as_deref(), Some("1"));
    assert_eq!(sim_from(&two, Some("2")).as_deref(), Some("2"));
    // A SIM taken out since: the next best.
    assert_eq!(sim_from(&two, Some("9")).as_deref(), Some("1"));
    let with_default = CallSims { default: Some("2".into()), ..two.clone() };
    assert_eq!(sim_from(&with_default, None).as_deref(), Some("2"));
    assert_eq!(sim_from(&with_default, Some("1")).as_deref(), Some("1"));
    // One SIM, or none listed: nothing to pick, the phone decides.
    assert_eq!(sim_from(&CallSims { sims: vec![sim("1")], default: None }, Some("1")), None);
    assert_eq!(sim_from(&CallSims::default(), None), None);
}

#[test]
fn a_call_goes_out_on_the_picked_sim_also_before_the_phones_sims_are_read() {
    use nectarlink_core::CallSim;
    let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let picked = |sim: &str| Some(sim.to_owned());
    // Messages read this phone's contacts, and nobody opened Calls yet.
    let mut s = PageState { device: Some(phone), ..PageState::default() };
    assert_eq!(sim_to_dial(&s, phone, picked("2")).as_deref(), Some("2"));
    assert_eq!(sim_to_dial(&s, phone, None), None, "nothing picked: the phone decides");
    assert_eq!(sim_to_dial(&s, phone, picked("app:chat")), None);

    let sim = |id: &str| CallSim { id: id.into(), label: format!("SIM {id}") };
    s.sims = CallSims { sims: vec![sim("1"), sim("2")], default: None };
    assert_eq!(sim_to_dial(&s, phone, picked("2")).as_deref(), Some("2"));
    assert_eq!(sim_to_dial(&s, phone, picked("9")).as_deref(), Some("1"), "that SIM is gone");
    assert_eq!(sim_to_dial(&s, other, picked("2")).as_deref(), Some("2"), "a phone that isn't shown");
    // One SIM left: nothing to pick.
    s.sims.sims.pop();
    assert_eq!(sim_to_dial(&s, phone, picked("2")), None);
}

#[test]
fn sim_choices_round_trip_through_their_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("call-sims.json");
    let phone = DeviceId([3; 32]);
    save_chosen(&path, &HashMap::from([(phone, "2".to_owned())])).unwrap();
    assert_eq!(load_chosen(&path).get(&phone).map(String::as_str), Some("2"));
    assert!(load_chosen(&dir.path().join("missing.json")).is_empty());
}

#[test]
fn dialers_and_in_call_screens_are_call_notifications_but_message_apps_are_not() {
    for app in [
        "com.google.android.dialer",
        "com.android.dialer",
        "com.samsung.android.dialer",
        "com.android.server.telecom",
        "com.android.phone",
        "com.samsung.android.incallui",
    ] {
        assert!(is_dialer_app(app), "{app}");
    }
    for app in ["com.google.android.apps.messaging", "com.whatsapp", "com.android.systemui", ""] {
        assert!(!is_dialer_app(app), "{app}");
    }
}

#[test]
fn only_the_phone_apps_call_gives_way_to_nectarlinks() {
    use nectarlink_core::{Notification, NotificationLive};
    let note = |app: &str, live: Option<NotificationLive>| Notification {
        key: "k".into(),
        app: app.into(),
        app_name: "Phone".into(),
        title: Some("Carrier".into()),
        text: Some("10000".into()),
        sub: None,
        when: 1_760_000_000_000,
        actions: Vec::new(),
        silent: false,
        ongoing: live.is_some(),
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live,
        conversation: None,
    };
    let clock = NotificationLive { chronometer: true, ..Default::default() };
    assert!(is_phone_call_notification(&note("com.android.incallui", Some(clock.clone()))));
    // Android 16's live update of a ringing call has no clock yet.
    assert!(is_phone_call_notification(&note("com.google.android.dialer", Some(Default::default()))));
    // A missed call, a voicemail on its way, and another app's clock.
    assert!(!is_phone_call_notification(&note("com.google.android.dialer", None)));
    let download = NotificationLive { progress: Some(1), max: Some(5), ..Default::default() };
    assert!(!is_phone_call_notification(&note("com.google.android.dialer", Some(download))));
    assert!(!is_phone_call_notification(&note("com.example.recorder", Some(clock))));
}

#[test]
fn the_phone_apps_call_stays_while_nectarlink_shows_none() {
    let phone = call(None, Some("10000"));
    let whatsapp = CallState { id: "app:1".into(), app: Some("WhatsApp".into()), ..phone.clone() };
    assert!(!shown_here(None, None, None), "calls aren't allowed for this PC");
    assert!(shown_here(Some(&phone), None, None));
    assert!(shown_here(None, Some(&phone), Some("1")));
    assert!(!shown_here(None, Some(&phone), None), "this PC can't end it");
    assert!(!shown_here(None, Some(&phone), Some("0")), "the one before");
    assert!(!shown_here(Some(&whatsapp), Some(&whatsapp), Some("app:1")));
}

#[test]
fn only_a_clear_no_to_an_answer_counts() {
    for refused in [Error::Denied, Error::Unsupported, Error::Declined, Error::NotFound] {
        assert!(super::state::answer_refused(&refused), "{refused}");
    }
    // The phone may have answered the call.
    for unknown in [Error::Timeout, Error::Offline, Error::Network("reset".into())] {
        assert!(!super::state::answer_refused(&unknown), "{unknown}");
    }
}

/// An app's call, and a phone call that came and went during it: music isn't for in between.
#[test]
fn pc_media_waits_for_the_last_call_of_a_phone() {
    let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let mut calls = OngoingCalls::default();
    let rings = |calls: &mut OngoingCalls, device: DeviceId, id: &str| {
        calls.ongoing(device, id, CallMedia::Pause, true, false)
    };
    assert_eq!(rings(&mut calls, phone, "app:1"), Some(CallMedia::Pause));
    assert_eq!(rings(&mut calls, phone, "7"), None, "seen to already");
    assert!(!calls.ended(phone, Some("7")), "the app's goes on");
    assert!(!calls.ended(phone, Some("7")), "said twice");
    assert_eq!(rings(&mut calls, other, "7"), Some(CallMedia::Pause));
    assert!(!calls.ended(phone, Some("app:1")), "the other phone's goes on");
    assert!(calls.ended(other, Some("7")));
    // The phone went, with all of them.
    rings(&mut calls, phone, "app:1");
    rings(&mut calls, phone, "7");
    assert!(calls.ended(phone, None));
    assert!(!calls.ended(phone, None) && !calls.ended(phone, Some("7")));
}
