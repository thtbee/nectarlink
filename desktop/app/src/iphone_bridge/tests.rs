// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The pretend iPhone all the way into what the app shows: over the session
//! and the conversions, as the core's events, folded into the app's state.

use std::{cell::RefCell, collections::HashMap, time::Duration};

use nectarlink_core::{CallCommand, LinkState, MediaAction, iphone_bridge::PLAYER};
use nectarlink_iphone_bt::{
    ancs::Action,
    fake::{ADDRESS, Bench, Iphone, Note, Song},
};
use nectarlink_protocol::messages::BridgePart;

use super::*;
use crate::state::{AppRule, AppState};

const PHONE: DeviceId = DeviceId([5; 32]);
const SMS: &str = "com.apple.MobileSMS";

/// The app, as far as an iPhone's Bluetooth reaches into it.
#[derive(Default)]
struct App {
    state: RefCell<AppState>,
    /// Those that would pop up: new, and not cleared here before.
    popped: RefCell<Vec<String>>,
    calls: RefCell<Vec<CallState>>,
    battery: RefCell<Option<u8>>,
    bridge: RefCell<BridgeState>,
}

impl App {
    fn apply(&self, event: &NodeEvent) {
        if let NodeEvent::NotificationPosted { device, notification } = event
            && !self.state.borrow().is_cleared(*device, notification)
        {
            self.popped.borrow_mut().push(notification.title.clone().unwrap_or_default());
        }
        self.state.borrow_mut().apply(event);
    }

    fn shown(&self) -> Vec<String> {
        let state = self.state.borrow();
        let mut titles: Vec<String> =
            state.notifications.iter().filter_map(|n| n.notification.title.clone()).collect();
        titles.sort();
        titles
    }

    fn key_of(&self, title: &str) -> String {
        let state = self.state.borrow();
        let found = state.notifications.iter().find(|n| n.notification.title.as_deref() == Some(title));
        found.unwrap_or_else(|| panic!("{title} isn't shown")).notification.key.clone()
    }
}

impl Sink for App {
    fn list(&self, phone: DeviceId, items: Vec<Notification>) {
        self.apply(&NodeEvent::NotificationsReset { device: phone, items });
    }
    fn posted(&self, phone: DeviceId, item: Notification) {
        self.apply(&NodeEvent::NotificationPosted { device: phone, notification: item });
    }
    fn removed(&self, phone: DeviceId, key: String) {
        self.apply(&NodeEvent::NotificationRemoved { device: phone, key });
    }
    fn call(&self, _phone: DeviceId, call: CallState) {
        self.calls.borrow_mut().push(call);
    }
    fn media(&self, phone: DeviceId, player: Option<MediaPlayer>) {
        let views = player.into_iter().map(|p| crate::media::view(phone, p, None)).collect();
        self.state.borrow_mut().set_media(phone, views);
    }
    fn battery(&self, _phone: DeviceId, level: u8) {
        *self.battery.borrow_mut() = Some(level);
    }
    fn state(&self, _phone: DeviceId, state: BridgeState) {
        *self.bridge.borrow_mut() = state;
    }
}

struct World {
    bench: Bench,
    bridge: Bridge,
    app: App,
}

impl World {
    fn new(phone: Iphone) -> World {
        let saved = Saved {
            device: PHONE.to_string(),
            address: ADDRESS.into(),
            name: "Anna's iPhone".into(),
            worked: Worked::default(),
        };
        World { bench: Bench::with(phone), bridge: Bridge::new(saved), app: App::default() }
    }

    fn secs(&mut self, secs: u64) {
        self.bench.run(Duration::from_secs(secs));
        self.pass();
    }

    fn pass(&mut self) {
        for out in self.bench.out() {
            self.bridge.take(PHONE, out, &self.app);
        }
    }

    fn act(&mut self, command: BridgeCommand) -> Result<(), Error> {
        let clearing = matches!(command, BridgeCommand::Dismiss(_));
        let act = convert::act(command, self.bridge.playing.as_ref())?;
        let went = self.bench.act(act).expect("an answer");
        self.pass();
        convert::went(clearing, went)
    }

    /// What the user does with the close button: gone here at once, then there.
    fn clear(&mut self, title: &str) -> Result<(), Error> {
        let key = self.app.key_of(title);
        self.app.state.borrow_mut().mark_cleared(PHONE, &key);
        self.app.apply(&NodeEvent::NotificationRemoved { device: PHONE, key: key.clone() });
        self.act(BridgeCommand::Dismiss(key))
    }

    fn post(&self, title: &str) -> u32 {
        self.bench.phone.post(Note { date: self.bench.date(0), ..Note::new(SMS, title, "Hi") })
    }
}

#[test]
fn a_day_with_an_iphone_shows_each_notification_once() {
    let mut world = World::new(Iphone::default());
    world.post("From before");
    world.secs(20);
    assert_eq!(world.app.shown(), ["From before"]);
    assert!(world.app.popped.borrow().is_empty(), "what was there doesn't pop up");

    world.post("New");
    world.secs(1);
    assert_eq!(*world.app.popped.borrow(), ["New"]);
    for _ in 0..10 {
        world.bench.phone.in_reach(false);
        world.secs(400);
        assert_eq!(world.app.shown(), ["From before", "New"], "they stay while it's away");
        world.bench.phone.in_reach(true);
        world.secs(130);
    }
    assert_eq!(*world.app.popped.borrow(), ["New"]);
    assert_eq!(world.app.shown(), ["From before", "New"]);
}

/// An iPhone's app is known by the ID its notifications bring, so "Not when open
/// on PC" is offered for it and does what it says.
#[test]
fn an_iphones_app_thats_open_here_doesnt_pop_up() {
    const TELEGRAM: &str = "ph.telegra.Telegraph";
    let mut world = World::new(Iphone::default());
    world.bench.phone.name_app(TELEGRAM, "Telegram");
    world.secs(20);
    world.bench.phone.post(Note { date: world.bench.date(0), ..Note::new(TELEGRAM, "Ben", "Dinner?") });
    world.post("Anna");
    world.secs(1);
    let mut state = world.app.state.borrow_mut();
    let of = |state: &AppState, title: &str| {
        let found = state.notifications.iter().find(|n| n.notification.title.as_deref() == Some(title));
        found.expect("it's shown").notification.clone()
    };
    let (ben, anna) = (of(&state, "Ben"), of(&state, "Anna"));
    // The list in the settings goes by the same IDs.
    assert_eq!(state.app_names.get(&ben.app).map(String::as_str), Some("Telegram"));
    assert!(crate::desktop_apps::known(&ben.app) && !crate::desktop_apps::known(&anna.app));

    state.set_app_rule(&ben.app, AppRule::NotWhenOpen);
    assert!(state.pops_up(&ben), "it isn't open");
    state.set_open_here(&ben.app, true);
    assert!(!state.pops_up(&ben) && state.pops_up(&anna));
}

#[test]
fn clearing_goes_both_ways_and_stays_cleared() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    let there = world.post("Cleared there");
    world.post("Cleared here");
    world.secs(1);
    world.bench.phone.remove(there);
    world.secs(1);
    assert_eq!(world.app.shown(), ["Cleared here"]);
    assert!(world.clear("Cleared here").is_ok());
    assert!(world.bench.phone.titles().is_empty());

    // One that can't be cleared there is still gone here, and stays so.
    let note =
        Note { negative: String::new(), date: world.bench.date(0), ..Note::new(SMS, "Stubborn", "Hi") };
    world.bench.phone.post(note);
    world.secs(1);
    assert!(world.clear("Stubborn").is_ok());
    world.bench.phone.in_reach(false);
    world.secs(60);
    world.bench.phone.in_reach(true);
    world.secs(130);
    assert_eq!(world.bench.phone.titles(), ["Stubborn"]);
    assert!(world.app.shown().is_empty(), "{:?}", world.app.shown());
}

#[test]
fn buttons_do_on_the_iphone_what_they_say() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    world.bench.phone.post(Note {
        positive: "Accept".into(),
        negative: "Decline".into(),
        ..Note::new("com.apple.mobilecal", "Lunch", "12:30")
    });
    world.secs(1);
    let key = world.app.key_of("Lunch");
    let titles: Vec<String> = world.app.state.borrow().notifications[0]
        .notification
        .actions
        .iter()
        .map(|a| a.title.clone())
        .collect();
    assert_eq!(titles, ["Accept", "Decline"]);
    // Clear all here declines nothing there.
    assert!(world.clear("Lunch").is_ok());
    assert!(world.bench.phone.pressed().is_empty());
    let press = |action: &str| BridgeCommand::Action { key: key.clone(), action: action.into() };
    assert!(matches!(world.act(press("dance")), Err(Error::Unsupported)));
    assert!(world.act(press("positive")).is_ok());
    assert_eq!(world.bench.phone.pressed(), [("Lunch".to_owned(), Action::Positive)]);
}

#[test]
fn a_call_is_answered_and_hung_up_and_never_a_notification() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    world.bench.phone.post(Note::call("com.apple.mobilephone", "+1 (555) 010-0199"));
    world.secs(1);
    assert!(world.app.shown().is_empty());
    let ringing = world.app.calls.borrow().last().cloned().unwrap();
    assert_eq!((ringing.state.as_str(), ringing.incoming), ("ringing", true));
    assert_eq!(ringing.number.as_deref(), Some("+1 (555) 010-0199"), "a number, for this PC's contacts");
    assert_eq!(
        (ringing.name, ringing.app.as_deref()),
        (None, Some("Phone")),
        "with the buttons of an app's call"
    );
    assert!(ringing.controls.is_none() && crate::calls::is_app_call(&ringing.id));

    let id = ringing.id.clone();
    let command = |command| BridgeCommand::Call { id: id.clone(), command };
    assert!(matches!(world.act(command(CallCommand::Silence)), Err(Error::Unsupported)));
    world.act(command(CallCommand::Answer)).unwrap();
    let active = world.app.calls.borrow().last().cloned().unwrap();
    assert_eq!((active.id.as_str(), active.state.as_str()), (id.as_str(), "active"));
    world.act(command(CallCommand::Decline)).unwrap();
    assert_eq!(world.app.calls.borrow().last().unwrap().state, "ended");
    assert!(matches!(world.act(command(CallCommand::Decline)), Err(Error::NotFound)));
}

/// What a call through this PC goes by: one this bridge never gave out stays
/// out to its end, and one it did is ended.
#[test]
fn a_bridge_knows_the_calls_it_gave_out() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    world.bench.phone.post(Note::call("com.apple.mobilephone", "Mum"));
    world.bench.run(Duration::from_secs(1));
    let rings: Vec<Out> = world.bench.out();
    let call = rings.iter().find_map(|o| match o {
        Out::Event(Event::Call(call)) => Some(call.clone()),
        _ => None,
    });
    let call = call.expect("a call");
    assert!(!world.bridge.has_told(&call));
    for out in rings {
        world.bridge.take(PHONE, out, &world.app);
    }
    assert!(world.bridge.has_told(&call));
}

#[test]
fn a_caller_with_a_name_keeps_it() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    for name in ["Anna", "Agent 007", "Unknown"] {
        let uid = world.bench.phone.post(Note::call("com.apple.mobilephone", name));
        world.secs(1);
        let call = world.app.calls.borrow().last().cloned().unwrap();
        assert_eq!((call.name.as_deref(), call.number), (Some(name), None));
        world.bench.phone.remove(uid);
        world.secs(5);
    }
}

#[test]
fn music_plays_on_with_the_app_closed() {
    let mut world = World::new(Iphone::default());
    world.bench.phone.takes(&[2, 3, 5, 6]);
    world.bench.phone.play(Some(Song {
        app: "Music".into(),
        title: "A song".into(),
        playing: true,
        duration: 200.0,
        ..Song::default()
    }));
    world.secs(20);
    let player = world.app.state.borrow().media[0].player.clone();
    assert_eq!((player.id.as_str(), player.playing), (PLAYER, true));
    assert_eq!(
        player.actions,
        ["play", "pause", "next", "volume_steps"],
        "one button for play and pause counts"
    );

    // NectarLink closes on the iPhone: that changes nothing here.
    let gone = NodeEvent::LinkChanged { device: PHONE, link: LinkState::Offline { last_seen: None } };
    world.app.apply(&gone);
    assert_eq!(world.app.state.borrow().media.len(), 1);

    world.act(BridgeCommand::Media(MediaAction::Pause)).unwrap();
    world.secs(1);
    assert!(!world.app.state.borrow().media[0].player.playing);
    // Paused already: the one button would start it again.
    assert!(matches!(world.act(BridgeCommand::Media(MediaAction::Pause)), Err(Error::Unsupported)));
    world.act(BridgeCommand::Volume { up: true }).unwrap();
    assert!(matches!(world.act(BridgeCommand::Media(MediaAction::Previous)), Err(Error::Unsupported)));
    // Out of reach, it goes.
    world.bench.phone.in_reach(false);
    world.secs(1);
    assert!(world.app.state.borrow().media.is_empty());
}

#[test]
fn turned_off_nothing_of_it_stays() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    world.post("Hello");
    world.bench.phone.play(Some(Song { app: "Music".into(), title: "A song".into(), ..Song::default() }));
    world.bench.phone.post(Note::call("com.apple.mobilephone", "Anna"));
    world.secs(1);
    assert_eq!(world.app.calls.borrow().last().unwrap().state, "ringing");
    world.bridge.clear(PHONE, &world.app);
    assert!(world.app.shown().is_empty() && world.app.state.borrow().media.is_empty());
    assert_eq!(world.app.calls.borrow().last().unwrap().state, "ended");
    assert_eq!(*world.app.bridge.borrow(), BridgeState::default());
}

/// What the features are told: nothing works before it did, and then it stays
/// while the iPhone is away, but not once something is in the way.
#[test]
fn the_state_says_what_works() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    assert_eq!(world.app.bridge.borrow().ancs, BridgePart::Setup, "listening proves nothing yet");
    assert_eq!(world.app.bridge.borrow().battery, BridgePart::On);
    assert_eq!(*world.app.battery.borrow(), Some(80));
    world.post("Test");
    world.secs(1);
    assert_eq!(world.app.bridge.borrow().ancs, BridgePart::On);
    world.bench.phone.in_reach(false);
    world.secs(3600);
    assert_eq!(world.app.bridge.borrow().ancs, BridgePart::On, "away isn't broken");
    // Its user turned the notifications off for this PC.
    world.bench.phone.allow(false);
    world.bench.phone.in_reach(true);
    world.secs(130);
    assert_eq!(world.app.bridge.borrow().ancs, BridgePart::Blocked);
    world.bench.phone.how(|h| h.bonded = false);
    world.bench.sleep(Duration::from_secs(60));
    world.secs(5);
    let state = *world.app.bridge.borrow();
    assert_eq!(
        (state.ancs, state.ams, state.battery),
        (BridgePart::Blocked, BridgePart::Blocked, BridgePart::Blocked)
    );
}

/// A code in a text can be copied like from any phone.
#[test]
fn a_code_is_found_in_what_comes_over_bluetooth() {
    let mut world = World::new(Iphone::default());
    world.secs(20);
    world.bench.phone.post(Note::new(SMS, "Bank", "Your verification code is 482913."));
    world.secs(1);
    let state = world.app.state.borrow();
    let code = crate::notifications::notification_otp(&state.notifications[0].notification);
    assert_eq!(code.as_deref(), Some("482913"));
}

#[test]
fn iphones_set_up_are_kept_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read(dir.path()).is_empty());
    let worked = Worked { notifications: true, ..Worked::default() };
    let phone =
        Saved { device: PHONE.to_string(), address: ADDRESS.into(), name: "Anna's iPhone".into(), worked };
    let odd = Saved { device: "not a device".into(), ..phone.clone() };
    state_file::write_json(&file(dir.path()), &File { phones: vec![phone.clone(), odd] }).unwrap();
    let kept: HashMap<DeviceId, Saved> = read(dir.path()).into_iter().map(|(d, b)| (d, b.saved)).collect();
    assert_eq!(kept, HashMap::from([(PHONE, phone)]));
}
