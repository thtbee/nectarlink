// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The flow on a system made up here: no hooks, no cursor.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use nectarlink_core::{DeviceId, MirrorInput, PointerEdge, PointerMove, PointerScreen};

use super::{
    Event, Os, Stays,
    flow::{Flow, Mods, State},
    lock,
    send::{Enter, Out},
};
use crate::pointer_flow::{
    self, Answer, AtEdge, Bounds, DragScroll, Edge, Edges, Held, Monitor, MouseOwner, OnPhone, Paging, Place,
    Side, Stroke, Typed, vk,
};

const SCREEN: Bounds = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
/// To its left, starting lower.
const SMALL: Bounds = Bounds { left: -1280, top: 80, right: 0, bottom: 1080 };
const ONE: DeviceId = DeviceId([1; 32]);
const TWO: DeviceId = DeviceId([2; 32]);

/// The edges of [`Fake`]'s monitors: ONE on the right of the big one, TWO on
/// the left of the small one.
fn edges() -> Arc<Edges> {
    let at = |device, side, monitor: &str| Place { device, side, monitor: Some(monitor.into()), on: true };
    let places = [at(ONE, Side::Right, "big"), at(TWO, Side::Left, "small")];
    Arc::new(Edges::of(&places, &Fake::default().monitors(), |_| true))
}

/// A PC with two screens, whose keys type what's on them.
#[derive(Default)]
struct Fake {
    held: Cell<bool>,
    cursor: Cell<(i32, i32)>,
    owner: MouseOwner,
    is_a_mac: bool,
    not_allowed: bool,
    keys_kept: Cell<bool>,
    /// The user keeps the mouse here.
    stays_here: Cell<bool>,
    /// What it asked other devices.
    asked: RefCell<Vec<Enter>>,
    /// What went to which.
    sent: RefCell<Vec<(DeviceId, UnboundedReceiver<Out>)>>,
    /// Why it said the mouse stays.
    said: RefCell<Vec<(DeviceId, Stays)>>,
    /// The device that shows this PC's screen.
    shows_this_pc: Cell<Option<DeviceId>>,
}

impl Os for Fake {
    fn now_ms(&self) -> u32 {
        0
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        Some(self.cursor.get())
    }
    fn screens(&self) -> Vec<Bounds> {
        vec![SCREEN, SMALL]
    }
    fn monitors(&self) -> Vec<Monitor> {
        [("big", SCREEN), ("small", SMALL)]
            .map(|(id, bounds)| Monitor {
                id: id.into(),
                name: String::new(),
                number: 1,
                bounds,
                dpi: 96,
                main: id == "big",
                left_out: false,
            })
            .into()
    }
    fn look_again(&self) {}
    fn at_the_edge(&self, _: &Edge, _: i32) -> AtEdge {
        AtEdge::Nothing
    }
    fn buttons_held(&self) -> bool {
        false
    }
    fn has_the_mouse(&self) -> Option<&'static str> {
        self.keys_kept.get().then_some("a password field has the keyboard")
    }
    fn keeps_the_keys(&self) -> bool {
        self.keys_kept.get()
    }
    fn watch_keys(&self, _: bool) {}
    fn mods(&self) -> u32 {
        0
    }
    fn right_alt_held(&self) -> bool {
        false
    }
    fn caps_on(&self) -> bool {
        false
    }
    fn layout(&self) -> isize {
        1
    }
    fn typed_on(&self, _: isize, strokes: &[Stroke]) -> Typed {
        // Nothing with Ctrl or Alt, as on a US keyboard.
        let plain = strokes.last().filter(|stroke| !stroke.ctrl && !stroke.alt);
        match plain.map(|stroke| stroke.code) {
            Some(code @ 0x41..=0x5A) => Typed::Text(char::from(code as u8).to_lowercase().collect()),
            _ => Typed::Nothing,
        }
    }
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn owner(&self) -> &MouseOwner {
        &self.owner
    }
    fn looks_at_this_pc(&self, device: DeviceId) -> Option<&'static str> {
        (self.shows_this_pc.get() == Some(device)).then_some("it shows this screen")
    }
    fn say_it_stays(&self, device: DeviceId, why: Stays) {
        self.said.borrow_mut().push((device, why));
    }
    fn ask(&self, ask: Enter, _: mpsc::Sender<Event>) {
        self.asked.borrow_mut().push(ask);
    }
    fn way_to(&self, device: DeviceId, _: u32) -> UnboundedSender<Out> {
        let (tx, rx) = unbounded_channel();
        self.sent.borrow_mut().push((device, rx));
        tx
    }
    fn has_mac_keys(&self) -> bool {
        self.is_a_mac
    }
    fn stays_here(&self) -> bool {
        self.stays_here.get()
    }
    fn guest_leaves(&self, device: DeviceId) {
        self.owner.let_out(device);
    }
    fn win_is_home(&self) -> bool {
        !self.is_a_mac
    }
    fn hold(&self, screen: Bounds) -> Option<(i32, i32)> {
        if self.not_allowed {
            return None;
        }
        self.held.set(true);
        self.cursor.set(((screen.left + screen.right) / 2, (screen.top + screen.bottom) / 2));
        Some(self.cursor.get())
    }
    fn hold_again(&self) -> Option<(i32, i32)> {
        None
    }
    fn give_back(&self, at: (i32, i32)) {
        self.cursor.set(at);
        self.held.set(false);
    }
    fn let_go(&self) -> bool {
        self.held.replace(false)
    }
}

#[test]
fn cant_say_where_persists_for_handoffs_and_clears_on_disconnect() {
    let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
    let (mut flow, _sent) = on_phone();
    let State::OnPhone { track, asked_where, .. } = &mut flow.state else { panic!("on the phone") };
    // Well away from the exit edge so Answer::CantSay yields Elsewhere (no come_back).
    track.moved(1000, 0, 0);
    *asked_where = true;

    // Stale answer from an earlier handoff is ignored.
    flow.handle(Event::Where(0, Answer::CantSay));
    assert!(flow.cant_say_where.is_empty());

    // Current handoff latches count_only and remembers it for future handoffs.
    flow.handle(Event::Where(1, Answer::CantSay));
    assert!(flow.cant_say_where.contains(&ONE));
    assert!(flow.track_for_handoff(screen, PointerEdge::Left, 0.5).count_only());

    // A single-handoff loss keeps the flag; a disconnect clears it.
    flow.state = State::Watching;
    flow.handle(Event::Lost(1));
    flow.handle(Event::Gone(TWO));
    assert!(flow.cant_say_where.contains(&ONE), "another device's going says nothing of this one");
    flow.handle(Event::Gone(ONE));
    assert!(flow.cant_say_where.is_empty());
    assert!(!flow.track_for_handoff(screen, PointerEdge::Left, 0.5).count_only());
}

/// A flow whose mouse is on the phone, and what goes to the phone.
fn on_phone() -> (Flow<Fake>, tokio::sync::mpsc::UnboundedReceiver<Out>) {
    let (events, _) = mpsc::channel();
    let (out, sent) = tokio::sync::mpsc::unbounded_channel();
    let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
    let mut flow = Flow::new(Fake::default(), events);
    flow.handle(Event::Edges(edges()));
    flow.edge = flow.edges.list[0];
    flow.os.held.set(true);
    flow.handoff = 1;
    flow.state = State::OnPhone {
        track: OnPhone::new(screen, PointerEdge::Left, 0.5),
        out,
        buttons: 0,
        drag: DragScroll::default(),
        asked_where: false,
        held_again: 0,
        entry_edge: None,
        paging: Paging::default(),
    };
    (flow, sent)
}

/// The hooks let go by themselves when they end, before or after the
/// flow hears about it: the app must not go on believing the phone has control.
#[test]
fn the_mouse_comes_back_whoever_ends_first() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    flow.os.held.set(false);
    crate::input_share::enter_remote_with_setting(flow.edge.device, false);
    flow.handle(Event::Locked);
    assert!(matches!(flow.state, State::Watching));
    assert!(matches!(sent.try_recv(), Ok(Out::Leave)), "the phone hides its pointer");
    assert!(!crate::input_share::leave_remote_for(flow.edge.device), "let go already");
}

/// The pages sent to the phone: down or up, and whether as a swipe.
fn pages(sent: &mut tokio::sync::mpsc::UnboundedReceiver<Out>) -> Vec<(bool, bool)> {
    std::iter::from_fn(|| sent.try_recv().ok())
        .filter_map(|out| match out {
            Out::Input(MirrorInput::Scroll { dy, page, .. }) => Some((dy > 0.0, page)),
            _ => None,
        })
        .collect()
}

/// Reels stopped between two and the keys then did nothing (#1633).
#[test]
fn page_keys_send_a_page_each_whatever_comes_between() {
    let key = |code, down| Event::Key { code, scan: 0, extended: false, down };
    let (mut flow, mut sent) = on_phone();
    let mut now = Instant::now();
    flow.handle(key(vk::NEXT, true));
    flow.handle(key(vk::NEXT, false));
    assert_eq!(pages(&mut sent), [(true, true)], "at once");
    flow.handle(key(vk::NEXT, true));
    flow.handle(key(vk::NEXT, false));
    assert!(pages(&mut sent).is_empty(), "in turn");
    now += pointer_flow::PAGE_EVERY * 2;
    flow.next_page(now);
    assert_eq!(pages(&mut sent), [(true, true)]);

    // A click, the wheel and Back each end what waits, and the next press goes.
    for between in [Event::Button(2, true), Event::Wheel(1), key(vk::ESCAPE, true)] {
        flow.handle(key(vk::PRIOR, true));
        flow.handle(key(vk::PRIOR, false));
        flow.handle(between);
        flow.handle(Event::Button(2, false));
        now += pointer_flow::PAGE_EVERY * 2;
        flow.next_page(now);
        assert!(pages(&mut sent).is_empty());
        let State::OnPhone { paging, .. } = &flow.state else { panic!("still on the phone") };
        assert_eq!(paging.due(), None);
        flow.handle(key(vk::PRIOR, true));
        flow.handle(key(vk::PRIOR, false));
        assert_eq!(pages(&mut sent), [(false, true)]);
    }

    // With a button held the wheel turns: a finger would end the drag.
    let (mut flow, mut sent) = on_phone();
    flow.handle(Event::Button(2, true));
    flow.handle(key(vk::NEXT, true));
    assert_eq!(pages(&mut sent), [(true, false)]);
}

/// A page that waits goes when it's due, with no other event to wake the flow.
#[test]
fn a_page_that_waits_goes_by_itself() {
    let (mut flow, mut sent) = on_phone();
    let (events, rx) = mpsc::channel();
    for down in [true, false, true, false] {
        flow.handle(Event::Key { code: vk::NEXT, scan: 0, extended: false, down });
    }
    assert_eq!(pages(&mut sent), [(true, true)]);
    let ends = std::thread::spawn(move || {
        std::thread::sleep(pointer_flow::PAGE_EVERY * 3);
        let _ = events.send(Event::Stop);
    });
    assert!(matches!(flow.next_event(&rx), Some(Event::Stop)));
    assert_eq!(pages(&mut sent), [(true, true)]);
    ends.join().unwrap();
    assert!(flow.next_event(&rx).is_none(), "nobody sends any more");
}

/// A push of a second and a half against the edge there, straight from the
/// middle of its screen.
fn push(flow: &mut Flow<Fake>, x: i32, y: i32) {
    for i in 0..30 {
        flow.handle(Event::Moved(x, y, 1000 + i * 50, true));
    }
}

#[test]
fn each_device_has_its_own_edge() {
    let (mut flow, _sent) = on_phone();
    for (x, y, device) in [(1925, 500, ONE), (-1290, 500, TWO), (1930, 700, ONE)] {
        flow.handle(Event::Locked);
        // Back from the edge first, as after every return.
        flow.handle(Event::Moved(900, 500, 900, true));
        assert!(matches!(flow.state, State::Watching));
        push(&mut flow, x, y);
        let State::Entering { at, .. } = flow.state else { panic!("it goes over at {x}") };
        assert_eq!((flow.edge.device, at), (device, (x.clamp(-1280, 1919), y)));
        assert_eq!(flow.os.asked.borrow().last().map(|ask| ask.device), Some(device));
    }
    // Where the two monitors touch, and where no device is, it stays.
    flow.handle(Event::Locked);
    for (x, y) in [(0, 500), (-1, 500), (700, -20), (-600, 60)] {
        flow.handle(Event::Moved(900, 500, 900, true));
        push(&mut flow, x, y);
        assert!(matches!(flow.state, State::Watching), "{x}, {y}");
    }
}

/// One that answers once the mouse has gone to another device puts its pointer away.
#[test]
fn a_late_answer_of_another_device_leaves_no_pointer_there() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
    flow.handle(Event::Entered(0, TWO, Ok(screen)));
    let to_two = flow.os.sent.borrow_mut().pop();
    let Some((TWO, mut rx)) = to_two else { panic!("told nothing") };
    assert!(matches!(rx.try_recv(), Ok(Out::Leave)));
    assert!(matches!(flow.state, State::OnPhone { .. }), "and the mouse stays where it is");
}

/// One that didn't answer in time may have let the mouse in, and would keep
/// every other one out until it heard of it again.
#[test]
fn a_device_that_didnt_answer_in_time_is_told_the_mouse_left() {
    let told = |flow: &Flow<Fake>| {
        flow.os
            .sent
            .borrow_mut()
            .drain(..)
            .map(|(to, mut rx)| (to, sent_to(&mut rx).len()))
            .collect::<Vec<_>>()
    };
    let (mut flow, _sent) = on_phone();
    flow.state = entering(Some(300));
    flow.os.owner.go_away();
    flow.handle(Event::NoAnswer(1, ONE));
    assert!(matches!(flow.state, State::Watching));
    assert!(flow.os.owner.let_in(TWO), "this one's mouse is at home");
    assert_eq!(told(&flow), [(ONE, 1)]);

    // It had moved on by then, to nobody or to another device.
    flow.handle(Event::NoAnswer(1, ONE));
    assert_eq!(told(&flow), [(ONE, 1)]);
    (flow.handoff, flow.state) = (2, entering(Some(300)));
    flow.handle(Event::NoAnswer(1, TWO));
    assert!(matches!(flow.state, State::Entering { .. }));
    assert_eq!(told(&flow), [(TWO, 1)]);
    // Asked again meanwhile, the mouse may be there by now: nothing takes it away.
    flow.handle(Event::NoAnswer(1, ONE));
    assert!(matches!(flow.state, State::Entering { .. }));
    assert_eq!(told(&flow), []);
}

/// What's typed after the shortcut is for the device the mouse was on last.
#[test]
fn the_shortcut_goes_to_no_other_device_than_the_last() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    flow.state = State::Watching;
    let with = |flow: &mut Flow<Fake>, there: &[DeviceId], away: &[DeviceId]| {
        let mut now = Edges::clone(&edges());
        now.list.retain(|edge| there.contains(&edge.device));
        now.away = away.to_vec();
        flow.handle(Event::Edges(Arc::new(now)));
        flow.handle(Event::Switch);
        let went = matches!(flow.state, State::Entering { .. }).then_some(flow.edge.device);
        flow.state = State::Watching;
        flow.os.owner.come_back();
        (went, flow.os.said.take())
    };
    crate::settings::set_phone_beside_last(&ONE.to_string());
    assert_eq!(with(&mut flow, &[ONE, TWO], &[]), (Some(ONE), vec![]));
    assert_eq!(with(&mut flow, &[TWO], &[ONE]), (None, vec![(ONE, Stays::NotThere)]));
    // Taken away, or turned off: the other one is meant.
    assert_eq!(with(&mut flow, &[TWO], &[]), (Some(TWO), vec![]));
    assert_eq!(with(&mut flow, &[], &[TWO]), (None, vec![(TWO, Stays::NotThere)]));
    crate::settings::set_phone_beside_last("");
}

/// Someone at this PC while another one's mouse is on it.
#[test]
fn a_push_while_another_mouse_is_here_says_so_once() {
    let (mut flow, _sent) = on_phone();
    flow.state = State::Watching;
    assert!(flow.os.owner.let_in(TWO));
    for _ in 0..3 {
        flow.handle(Event::Moved(900, 500, 900, true));
        push(&mut flow, 1925, 500);
    }
    assert!(matches!(flow.state, State::Watching));
    assert_eq!(flow.os.said.take(), [(ONE, Stays::Guest)]);
    // The next visit counts anew.
    flow.os.owner.let_out(TWO);
    assert!(flow.os.owner.let_in(TWO));
    flow.handle(Event::Moved(900, 500, 900, true));
    push(&mut flow, 1925, 500);
    assert_eq!(flow.os.said.take(), [(ONE, Stays::Guest)]);
}

/// What the other computer says to one that asks it, as `pointer_in` does.
fn answer(to: &mut Flow<Fake>, me: DeviceId, by: &Fake) -> bool {
    let lets = by.owner.let_in(me);
    tell(to, lets);
    lets
}

/// The answer to the last one asked.
fn tell(to: &mut Flow<Fake>, lets: bool) {
    let ask = to.os.asked.borrow().last().copied().expect("it asked");
    let screen = PointerScreen { width: 1920, height: 1080, scale: 1.0 };
    let answer = if lets { Ok(screen) } else { Err(nectarlink_core::POINTER_BUSY.into()) };
    to.handle(Event::Entered(ask.handoff, ask.device, answer));
}

/// Two computers beside each other, both of which send their mouse: one's is
/// on the other or the other way round, never both.
#[test]
fn two_computers_that_both_send_their_mouse_never_send_them_past_each_other() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let ((mut left, _a), (mut right, _b)) = (on_phone(), on_phone());
    for flow in [&mut left, &mut right] {
        flow.handle(Event::Locked);
        flow.handle(Event::Moved(900, 500, 900, true));
    }
    let on_the_other = |flow: &Flow<Fake>| matches!(flow.state, State::OnPhone { .. });
    // Both pushed at the same moment: neither gets in, and both mice stay.
    push(&mut left, 1925, 500);
    push(&mut right, -1290, 500);
    assert!(!right.os.owner.let_in(ONE) && !left.os.owner.let_in(TWO));
    tell(&mut left, false);
    tell(&mut right, false);
    assert!(!on_the_other(&left) && !on_the_other(&right));

    // One after the other: a third one's edge and shortcut stay quiet there. To the one whose
    // mouse it is the shortcut goes over, as the edge does.
    left.handle(Event::Moved(900, 500, 3000, true));
    push(&mut left, 1925, 500);
    assert!(answer(&mut left, ONE, &right.os) && on_the_other(&left));
    let asked = right.os.asked.borrow().len();
    right.handle(Event::Moved(900, 500, 3000, true));
    push(&mut right, -1290, 500);
    crate::settings::set_phone_beside_last(&TWO.to_string());
    right.handle(Event::Switch);
    crate::settings::set_phone_beside_last("");
    assert!(matches!(right.state, State::Watching));
    assert_eq!(right.os.asked.borrow().len(), asked, "not even asked");

    // Back home, the other one's can go.
    left.handle(Event::Locked);
    right.os.owner.let_out(ONE);
    right.handle(Event::Moved(900, 500, 3000, true));
    push(&mut right, -1290, 500);
    assert!(answer(&mut right, TWO, &left.os) && on_the_other(&right));
}

/// The Mac's mouse is on the PC, and the PC's own mouse is picked up and pushed towards the
/// Mac: the one pointer goes over, whoever's mouse moves it (Discussion #432).
#[test]
fn either_mouse_takes_the_one_pointer_across() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    // The Mac knows the PC as ONE, and the PC the Mac as TWO.
    let ((mut mac, _a), (mut pc, _b)) = (on_phone(), on_phone());
    for flow in [&mut mac, &mut pc] {
        flow.handle(Event::Locked);
        flow.handle(Event::Moved(900, 500, 900, true));
    }
    let away = |flow: &Flow<Fake>| matches!(flow.state, State::OnPhone { .. });
    push(&mut mac, 1925, 500);
    assert!(answer(&mut mac, TWO, &pc.os) && away(&mac));
    assert_eq!(pc.os.owner.guest(), Some(TWO));

    // One from before this keeps its mouse there: nothing changes, and it can try again.
    push(&mut pc, -1290, 500);
    assert!(matches!(pc.state, State::Entering { .. }));
    assert!(!answer(&mut pc, ONE, &mac.os), "its mouse is away");
    assert!(!away(&pc) && away(&mac) && !pc.os.held.get());
    assert_eq!(pc.os.owner.guest(), Some(TWO), "still here");

    // This one's comes home first, as `pointer_in::let_in` asks.
    pc.handle(Event::Moved(900, 500, 3000, true));
    push(&mut pc, -1290, 540);
    mac.handle(Event::Wanted);
    assert!(!away(&mac) && !mac.os.held.get(), "it has its own mouse back");
    assert!(answer(&mut pc, ONE, &mac.os) && away(&pc));
    // As far along the Mac's edge as it left the PC's: 460 of 1000 pixels.
    let along = pc.os.asked.borrow().last().unwrap().along;
    assert!((along - 0.46).abs() < 0.01, "{along}");
    assert_eq!((mac.os.owner.guest(), pc.os.owner.guest()), (Some(ONE), None));

    // And back the same way, with the Mac's.
    mac.handle(Event::Moved(900, 500, 5000, true));
    push(&mut mac, 1925, 500);
    pc.handle(Event::Wanted);
    assert!(!away(&pc) && !pc.os.held.get());
    assert!(answer(&mut mac, TWO, &pc.os) && away(&mac));
}

/// The other computer's answer never comes, or comes late: this one's mouse was never held.
#[test]
fn a_guest_stays_when_its_computer_doesnt_answer() {
    let (mut pc, _sent) = on_phone();
    pc.os.held.set(false);
    pc.state = State::Watching;
    assert!(pc.os.owner.let_in(TWO));
    pc.handle(Event::Moved(900, 500, 900, true));
    push(&mut pc, -1290, 500);
    let asked = pc.os.asked.borrow().last().copied().unwrap();
    pc.handle(Event::NoAnswer(asked.handoff, TWO));
    assert!(matches!(pc.state, State::Watching) && !pc.os.held.get());
    assert_eq!(pc.os.owner.guest(), Some(TWO));
    pc.os.owner.let_out(TWO);
    assert!(pc.os.owner.let_in(ONE), "and then others can come in");
}

/// What the other computer's question does here, with the app's own mouse and owner.
#[test]
fn this_ones_mouse_comes_home_only_for_the_computer_its_on() {
    use crate::pointer_in::{OWNER, let_in};
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (tx, rx) = mpsc::channel();
    *lock(&super::EVENTS) = Some(tx);
    assert!(OWNER.go_away());
    super::gone_to(ONE);
    assert!(!let_in(TWO), "another one's mouse can't take this one's away");
    assert!(rx.try_recv().is_err());
    let flow = std::thread::spawn(move || {
        assert!(matches!(rx.recv(), Ok(Event::Wanted)));
        // In the order the flow does it.
        *lock(&super::ON) = None;
        std::thread::sleep(std::time::Duration::from_millis(30));
        OWNER.come_back();
        rx
    });
    assert!(let_in(ONE));
    let _rx = flow.join().unwrap();
    assert_eq!(OWNER.guest(), Some(ONE));
    OWNER.let_out(ONE);
    // A flow that hangs: it's refused, after a moment.
    assert!(OWNER.go_away());
    super::gone_to(ONE);
    assert!(!let_in(ONE));
    OWNER.come_back();
    *lock(&super::ON) = None;
    *lock(&super::EVENTS) = None;
}

/// "Keep the mouse on this PC": it comes back, and neither edge nor shortcut takes it away.
#[test]
fn a_mouse_that_stays_comes_back_and_goes_nowhere() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    assert!(flow.os.owner.go_away());
    flow.handle(Event::Button(1, true));
    flow.os.stays_here.set(true);
    flow.handle(Event::StayHere);
    assert!(matches!(flow.state, State::Watching) && !flow.os.held.get());
    assert!(matches!(sent_to(&mut sent)[..], [.., Out::Move(PointerMove { buttons: 0, .. }), Out::Leave]));
    // The hooks may still be there for a moment.
    flow.handle(Event::Moved(900, 500, 900, true));
    push(&mut flow, 1925, 500);
    flow.handle(Event::Switch);
    assert!(matches!(flow.state, State::Watching) && flow.os.asked.borrow().is_empty());
    assert!(flow.os.owner.let_in(TWO), "others' mice may come in");
    flow.os.owner.let_out(TWO);

    // Asked as the mouse was on its way: the answer finds it at home.
    flow.os.stays_here.set(false);
    flow.handle(Event::Moved(900, 500, 3000, true));
    push(&mut flow, 1925, 500);
    flow.os.stays_here.set(true);
    flow.handle(Event::StayHere);
    tell(&mut flow, true);
    assert!(matches!(flow.state, State::Watching) && !flow.os.held.get());
    let (device, mut rx) = flow.os.sent.borrow_mut().pop().expect("it's told");
    assert!(device == ONE && matches!(rx.try_recv(), Ok(Out::Leave)));
}

/// A Mac's modifiers in the places a PC has them (#1807), from the hooks' keys to what's sent.
#[test]
fn a_macs_modifiers_sit_as_on_a_pc_when_picked() {
    use crate::pointer_flow::PcKeys;
    use nectarlink_core::{KeyMod, RemoteInput, TouchGesture};
    let (mut flow, mut sent) = on_phone();
    flow.os.is_a_mac = true;
    (flow.to_pc, flow.has_switcher, flow.pc_keys) = (true, true, PcKeys::AsOnAPc);
    let mut press = |keys: &[(u16, u16, bool, bool)]| {
        for &(code, scan, extended, down) in keys {
            flow.handle(Event::Key { code, scan, extended, down });
        }
        let remote = |out| if let Out::Remote(input, _) = out { Some(input) } else { None };
        sent_to(&mut sent).into_iter().filter_map(remote).collect::<Vec<_>>()
    };
    let c = |mods: &[KeyMod]| vec![RemoteInput::Key { key: "c".into(), mods: mods.to_vec() }];
    // As the Mac's hooks name them: Control, Option and Command.
    let (control, option, command) =
        ((vk::LWIN, 0x5B, true), (vk::LMENU, 0x38, false), (vk::LCONTROL, 0x1D, false));
    let with = |(code, scan, extended): (u16, u16, bool)| {
        [
            (code, scan, extended, true),
            (0x43, 0x2E, false, true),
            (0x43, 0x2E, false, false),
            (code, scan, extended, false),
        ]
    };
    assert_eq!(press(&with(control)), c(&[KeyMod::Ctrl]));
    assert_eq!(press(&with(option)), c(&[KeyMod::Win]));
    assert_eq!(press(&with(command)), c(&[KeyMod::Alt]));
    // Option on its own is the Windows key on its own, once. The other two do nothing.
    let alone = |(code, scan, extended): (u16, u16, bool)| {
        [(code, scan, extended, true), (code, scan, extended, false)]
    };
    assert_eq!(press(&alone(option)), [RemoteInput::Key { key: "win".into(), mods: Vec::new() }]);
    assert!(press(&alone(control)).is_empty() && press(&alone(command)).is_empty());

    // Command+Tab is Alt+Tab there: it goes through the windows, and Control+Tab is Ctrl+Tab.
    let tab = [(vk::TAB, 0x0F, false, true), (vk::TAB, 0x0F, false, false)];
    let down = |(code, scan, extended): (u16, u16, bool)| [(code, scan, extended, true)];
    let up = |(code, scan, extended): (u16, u16, bool)| [(code, scan, extended, false)];
    let gesture = |gesture| RemoteInput::Gesture { gesture };
    assert_eq!(
        press(&[&down(command)[..], &tab, &up(command)].concat()),
        [gesture(TouchGesture::SwitcherNext), gesture(TouchGesture::SwitcherDone)]
    );
    assert_eq!(
        press(&[&down(control)[..], &tab, &up(control)].concat()),
        [RemoteInput::Key { key: "tab".into(), mods: vec![KeyMod::Ctrl] }]
    );
}

/// Someone takes Control PC on the sofa, with the mouse left on the tablet.
#[test]
fn a_phone_that_uses_this_pc_brings_its_mouse_back() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    flow.came_from = Some((400, 300));
    flow.handle(Event::Wanted);
    assert!(matches!(flow.state, State::Watching));
    assert_eq!(flow.os.cursor.get(), (400, 300));
    assert!(matches!(sent.try_recv(), Ok(Out::Leave)));
    // At home it changes nothing.
    flow.handle(Event::Wanted);
    assert!(matches!(flow.state, State::Watching));
    assert!(sent.try_recv().is_err());
}

/// A laptop at the edge that's a monitor of this PC now.
#[test]
fn the_shortcut_says_why_the_mouse_doesnt_go_to_a_device_that_shows_this_pc() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (events, _rx) = mpsc::channel();
    let mut flow = Flow::new(Fake::default(), events);
    flow.handle(Event::Edges(edges()));
    for device in [ONE, TWO] {
        flow.os.shows_this_pc.set(Some(device));
        flow.handle(Event::Switch);
        let asked = flow.os.asked.take();
        let said = flow.os.said.take();
        // Which of the two it goes to depends on the one it was on last.
        assert!(asked.iter().all(|ask| ask.device != device));
        assert_eq!(said, if asked.is_empty() { vec![(device, Stays::ShowsThisPc)] } else { vec![] });
        flow.handle(Event::Locked);
    }
}

/// NectarLink started again over there: no "offline" comes in between, and the mouse left with
/// the old connection.
#[test]
fn a_new_connection_to_the_device_brings_the_mouse_back() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    flow.session = Some(7);
    flow.handle(Event::Session(ONE, 7, false));
    flow.handle(Event::Session(TWO, 9, false));
    assert!(matches!(flow.state, State::OnPhone { .. }), "the same one again, or another device's");
    // The cable was plugged in while it worked there.
    flow.handle(Event::Session(ONE, 8, true));
    flow.handle(Event::Session(ONE, 8, true));
    assert!(matches!(flow.state, State::OnPhone { .. }));
    assert!(sent.try_recv().is_err());
    flow.handle(Event::Session(ONE, 9, false));
    assert!(matches!(flow.state, State::Watching));
    assert!(matches!(sent.try_recv(), Ok(Out::Leave)));
}

/// The Wi-Fi went, and it's back through the cable: over there that looks like the same link
/// going on, with the mouse on it.
#[test]
fn a_device_lost_with_the_mouse_on_it_hears_that_it_left() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    flow.handle(Event::Gone(ONE));
    assert!(matches!(flow.state, State::Watching));
    flow.handle(Event::Session(TWO, 4, true));
    assert!(flow.os.sent.borrow().is_empty());
    for _ in 0..2 {
        flow.handle(Event::Session(ONE, 5, true));
    }
    let mut sent = flow.os.sent.take();
    assert_eq!(sent.len(), 1, "once");
    assert_eq!(sent[0].0, ONE);
    assert!(matches!(sent[0].1.try_recv(), Ok(Out::Leave)));
}

/// What a phone sends without end asks for the mouse once.
#[test]
fn the_mouse_is_asked_back_once_a_visit_and_nothing_waits_for_it_again() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (tx, rx) = mpsc::channel();
    *lock(&super::EVENTS) = Some(tx);
    *lock(&super::ON) = None;
    assert!(!super::asked_back(), "it's at home");
    for _ in 0..2 {
        super::gone_to(ONE);
        // A flow that's busy: it never comes back here.
        for _ in 0..20 {
            assert!(super::asked_back());
        }
        super::bring_back();
        let from = Instant::now();
        for _ in 0..20 {
            super::bring_back();
        }
        assert!(from.elapsed() < super::BACK_WITHIN, "only the first waits");
        assert_eq!(rx.try_iter().filter(|event| matches!(event, Event::Wanted)).count(), 1);
    }
    *lock(&super::ON) = None;
    *lock(&super::EVENTS) = None;
}

/// The hooks let go by themselves: the other device's pointer goes away, and
/// nothing stays held there.
#[test]
fn hooks_that_let_go_bring_the_mouse_back() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    assert!(flow.os.owner.go_away());
    flow.handle(Event::Button(1, true));
    flow.os.held.set(false);
    flow.handle(Event::LetGo("the tap hangs"));
    assert!(matches!(flow.state, State::Watching));
    assert!(flow.os.owner.let_in(TWO), "others' mice may come in again");
    assert!(matches!(sent_to(&mut sent)[..], [.., Out::Move(PointerMove { buttons: 0, .. }), Out::Leave]));
    // Late, once it's back anyway.
    flow.handle(Event::LetGo("the tap hangs"));
    assert!(matches!(flow.state, State::Watching));
}

#[test]
fn a_system_that_doesnt_let_go_of_its_mouse_keeps_it() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    flow.handle(Event::Locked);
    flow.handle(Event::Moved(900, 500, 900, true));
    flow.os.not_allowed = true;
    push(&mut flow, 1925, 500);
    let other = Fake::default();
    assert!(answer(&mut flow, ONE, &other));
    assert!(matches!(flow.state, State::Watching));
    let (device, mut rx) = flow.os.sent.borrow_mut().pop().expect("it's told");
    assert_eq!(device, ONE);
    assert!(matches!(rx.try_recv(), Ok(Out::Leave)));
}

/// Control+Option+Esc wouldn't bring it back then.
#[test]
fn the_mouse_stays_while_a_password_field_has_the_keys_and_says_so_once() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    flow.handle(Event::Locked);
    let pushed = |flow: &mut Flow<Fake>| {
        flow.handle(Event::Moved(900, 500, 900, true));
        push(flow, 1925, 500);
        (flow.os.asked.take().len(), flow.os.said.take())
    };
    flow.os.keys_kept.set(true);
    assert_eq!(pushed(&mut flow), (0, vec![(ONE, Stays::KeysKept)]));
    assert_eq!(pushed(&mut flow), (0, vec![]), "once");
    flow.os.keys_kept.set(false);
    assert_eq!(pushed(&mut flow), (1, vec![]));
    // It became active while the device answered.
    flow.os.keys_kept.set(true);
    let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
    flow.handle(Event::Entered(flow.handoff, ONE, Ok(screen)));
    assert!(matches!(flow.state, State::Watching));
}

/// What a Mac's keys do: Option types, and Control isn't Home.
#[test]
fn a_macs_option_types_on_the_phone_and_control_isnt_home() {
    let there = |is_a_mac| {
        let (mut flow, mut sent) = on_phone();
        flow.os.is_a_mac = is_a_mac;
        let key = |code, down| Event::Key { code, scan: 0x26, extended: false, down };
        flow.handle(key(vk::LMENU, true));
        flow.handle(Event::Typed("@".into()));
        flow.handle(key(0x4C, true));
        flow.handle(key(0x4C, false));
        flow.handle(key(vk::LMENU, false));
        flow.handle(key(vk::LWIN, true));
        flow.handle(key(vk::LWIN, false));
        assert_eq!(flow.typed, None, "nothing's left for the next key");
        sent_to(&mut sent)
    };
    assert!(matches!(&there(true)[..], [Out::Typed(MirrorInput::Text { text }, _)] if text == "@"));
    assert!(
        matches!(&there(false)[..], [Out::Typed(MirrorInput::Key { .. }, _)]),
        "Home, and Alt is Windows'"
    );
}

/// Moving one device, or another one going, leaves the mouse where it is.
#[test]
fn a_change_elsewhere_doesnt_bring_the_mouse_back() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    let without = |device| {
        let mut edges = Edges::clone(&edges());
        edges.list.retain(|edge| edge.device != device);
        Event::Edges(Arc::new(edges))
    };
    flow.handle(Event::Gone(TWO));
    flow.handle(without(TWO));
    assert!(matches!(flow.state, State::OnPhone { .. }));
    assert_eq!(flow.watches.len(), 1);
    assert!(sent.try_recv().is_err());
    flow.handle(without(ONE));
    assert!(matches!(flow.state, State::Watching), "its own place went");
    assert!(matches!(sent.try_recv(), Ok(Out::Leave)));
}

/// A push under way goes on when another device comes or goes.
#[test]
fn a_push_outlives_a_change_elsewhere() {
    let (mut flow, _sent) = on_phone();
    flow.handle(Event::Locked);
    flow.handle(Event::Moved(900, 500, 900, true));
    for i in 0..3 {
        flow.handle(Event::Moved(1925, 500, 1000 + i * 60, true));
    }
    let mut fewer = Edges::clone(&edges());
    fewer.list.pop();
    flow.handle(Event::Edges(Arc::new(fewer)));
    flow.handle(Event::Moved(1925, 500, 1210, true));
    assert!(matches!(flow.state, State::Entering { .. }));
}

#[test]
fn the_mouse_comes_back_to_the_edge_it_went_over() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    let edge: Edge = flow.edges.list[1];
    (flow.edge, flow.left_at) = (edge, (-1280, 200));
    flow.handle(Event::Key { code: vk::CONTROL, scan: 0x1D, extended: false, down: true });
    flow.handle(Event::Key { code: vk::MENU, scan: 0x38, extended: false, down: true });
    flow.handle(Event::Key { code: vk::ESCAPE, scan: 1, extended: false, down: true });
    assert!(matches!(flow.state, State::Watching));
    let (x, y) = flow.os.cursor.get();
    assert_eq!(x, -1280);
    assert!((570..=590).contains(&y), "half-way down the small one, as on the phone: {y}");
}

#[test]
fn an_answer_to_an_earlier_push_is_not_this_ones() {
    let (mut flow, _sent) = on_phone();
    flow.handoff = 2;
    flow.state = entering(None);
    flow.handle(Event::Entered(1, ONE, Err("no".into())));
    assert!(matches!(flow.state, State::Entering { .. }));
    flow.handle(Event::Entered(2, ONE, Err("no".into())));
    assert!(matches!(flow.state, State::Watching));
}

/// Waiting for the phone, after a push of `pushed_ms` or a shortcut.
fn entering(pushed_ms: Option<u32>) -> State {
    State::Entering { at: (0, 0), along: 0.5, since: Instant::now(), pushed_ms }
}

/// The phone shows its pointer a while after it's asked: a mouse that has
/// moved on, or clicked, isn't taken there later (#1411).
#[test]
fn a_push_is_called_off_when_the_mouse_moves_on_before_the_phone_answers() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (edge, y) = (SCREEN.right - 1, 540);
    let after = |pushed_ms, event| {
        let (mut flow, _sent) = on_phone();
        flow.state = entering(pushed_ms);
        flow.handle(event);
        matches!(flow.state, State::Entering { .. })
    };
    assert!(after(Some(10), Event::Moved(edge + 5, y, 0, true)), "still pushing");
    assert!(!after(Some(10), Event::Moved(edge - 200, y, 0, true)), "went back");
    assert!(!after(Some(10), Event::Moved(edge - 200, y, 0, false)), "whoever moved it");
    assert!(!after(Some(10), Event::Pressed), "clicked here");
    // A shortcut or a dropped file doesn't need the mouse at the edge.
    assert!(after(None, Event::Moved(edge - 200, y, 0, true)));
    assert!(after(None, Event::Pressed));
}

/// Everything queued for the phone.
fn sent_to(phone: &mut tokio::sync::mpsc::UnboundedReceiver<Out>) -> Vec<Out> {
    std::iter::from_fn(|| phone.try_recv().ok()).collect()
}

#[test]
fn no_way_back_leaves_a_button_held_on_the_phone() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    for back in [Event::Switch, Event::LockPhone, Event::Locked, Event::Gone(ONE), Event::Lost(1)] {
        let (mut flow, mut sent) = on_phone();
        flow.handle(Event::Button(2, true));
        flow.handle(back);
        assert!(matches!(flow.state, State::Watching));
        let sent = sent_to(&mut sent);
        let [.., last_move, Out::Leave] = &sent[..] else { panic!("the phone's pointer goes last") };
        assert!(matches!(last_move, Out::Move(PointerMove { buttons: 0, .. })), "let go before that");
    }
}

#[test]
fn locking_the_phone_comes_before_leaving_it() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    flow.handle(Event::LockPhone);
    // A phone from before `mirror.lock` takes it only while the pointer is there.
    let sent = sent_to(&mut sent);
    let [Out::Input(MirrorInput::Key { key }), Out::Leave] = &sent[..] else { panic!("lock, then leave") };
    assert_eq!(key, nectarlink_core::mirror_keys::LOCK);
}

#[test]
fn the_shortcut_again_before_the_phone_answers_keeps_the_mouse_here() {
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, _sent) = on_phone();
    flow.state = entering(None);
    flow.handle(Event::Switch);
    assert!(matches!(flow.state, State::Watching));
}

#[test]
fn a_modifier_held_as_the_mouse_went_over_counts_until_it_comes_up() {
    let mut mods = Mods::already_held(pointer_flow::MOD_CONTROL | pointer_flow::MOD_WIN, true, false);
    assert_eq!(mods.held(), Held { ctrl: true, win: true, ..Held::default() });
    assert!(mods.caps && !mods.win_alone, "letting Win go doesn't open Start");
    mods.key(vk::LCONTROL, false);
    mods.key(vk::LWIN, false);
    assert_eq!(mods.held(), Held::default());
}

#[test]
fn win_let_go_after_a_shortcut_opens_nothing_on_the_other_pc() {
    let (mut flow, mut sent) = on_phone();
    flow.to_pc = true;
    let win = |down| Event::Key { code: vk::LWIN, scan: 0, extended: false, down };
    flow.handle(win(true));
    flow.handle(Event::Fired);
    flow.handle(win(false));
    assert!(sent_to(&mut sent).is_empty());
    flow.handle(win(true));
    flow.handle(win(false));
    assert!(matches!(&sent_to(&mut sent)[..], [Out::Remote(..)]), "on its own it opens Start there");
}

/// Command+Tab on a Mac's keyboard is Alt+Tab on the PC, held as long as Command is.
#[test]
fn command_tab_switches_the_windows_of_the_pc_there() {
    use nectarlink_core::{KeyMod, RemoteInput, TouchGesture as G};
    const COMMAND: (u16, u16) = (vk::LCONTROL, 0x1D);
    const SHIFT: (u16, u16) = (vk::LSHIFT, 0x2A);
    const TAB: (u16, u16) = (vk::TAB, 0x0F);
    const C: (u16, u16) = (0x43, 0x2E);
    let on_a_mac = |is_a_mac: bool| {
        let (mut flow, sent) = on_phone();
        flow.os.is_a_mac = is_a_mac;
        (flow.to_pc, flow.by_position, flow.has_switcher) = (true, true, true);
        (flow, sent)
    };
    let press = |flow: &mut Flow<Fake>, (code, scan): (u16, u16), down| {
        flow.handle(Event::Key { code, scan, extended: false, down });
    };
    let tap = |flow: &mut Flow<Fake>, key| {
        press(flow, key, true);
        press(flow, key, false);
    };
    let there = |sent: &mut tokio::sync::mpsc::UnboundedReceiver<Out>| -> Vec<RemoteInput> {
        let remote = |out| if let Out::Remote(input, _) = out { Some(input) } else { None };
        sent_to(sent).into_iter().filter_map(remote).collect()
    };
    let gesture = |gesture| RemoteInput::Gesture { gesture };
    let key = |key: &str, mods: &[KeyMod]| RemoteInput::Key { key: key.into(), mods: mods.to_vec() };

    let (mut flow, mut sent) = on_a_mac(true);
    press(&mut flow, COMMAND, true);
    tap(&mut flow, TAB);
    tap(&mut flow, TAB);
    assert_eq!(there(&mut sent), [gesture(G::SwitcherNext), gesture(G::SwitcherNext)], "it stays open");
    press(&mut flow, SHIFT, true);
    tap(&mut flow, TAB);
    press(&mut flow, SHIFT, false);
    tap(&mut flow, (vk::RIGHT, 0x4D));
    tap(&mut flow, C);
    assert_eq!(there(&mut sent), [gesture(G::SwitcherPrevious), key("right", &[])]);
    // Letting go picks, and is no Ctrl on its own, nor Ctrl+Shift for the language.
    press(&mut flow, COMMAND, false);
    assert_eq!(there(&mut sent), [gesture(G::SwitcherDone)]);

    // Every other shortcut is as it was.
    press(&mut flow, COMMAND, true);
    tap(&mut flow, C);
    assert_eq!(there(&mut sent), [key("c", &[KeyMod::Ctrl])]);
    // Esc closes it, and Command is Ctrl again.
    tap(&mut flow, TAB);
    tap(&mut flow, (vk::ESCAPE, 0x01));
    tap(&mut flow, C);
    let closed =
        [gesture(G::SwitcherNext), key("escape", &[]), gesture(G::SwitcherDone), key("c", &[KeyMod::Ctrl])];
    assert_eq!(there(&mut sent), closed);
    press(&mut flow, COMMAND, false);
    assert!(there(&mut sent).is_empty());

    // Control, the Windows key there: Task View with Tab, Start on its own.
    let control = |down| Event::Key { code: vk::LWIN, scan: 0x5B, extended: true, down };
    flow.handle(control(true));
    tap(&mut flow, TAB);
    flow.handle(control(false));
    flow.handle(control(true));
    flow.handle(control(false));
    assert_eq!(there(&mut sent), [key("tab", &[KeyMod::Win]), key("win", &[])]);

    // A PC without it, and Ctrl+Tab from Windows.
    for (is_a_mac, has_switcher) in [(true, false), (false, true)] {
        let (mut flow, mut sent) = on_a_mac(is_a_mac);
        flow.has_switcher = has_switcher;
        press(&mut flow, COMMAND, true);
        tap(&mut flow, TAB);
        assert_eq!(there(&mut sent), [key("tab", &[KeyMod::Ctrl])], "{is_a_mac}");
    }
}

/// The PC there would hold Alt on.
#[test]
fn the_switcher_there_closes_before_the_mouse_leaves() {
    use nectarlink_core::{RemoteInput, TouchGesture};
    let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
    let (mut flow, mut sent) = on_phone();
    flow.os.is_a_mac = true;
    (flow.to_pc, flow.has_switcher) = (true, true);
    for (code, scan) in [(vk::LCONTROL, 0x1D), (vk::TAB, 0x0F)] {
        flow.handle(Event::Key { code, scan, extended: false, down: true });
    }
    flow.handle(Event::LetGo("the screen is locked"));
    let sent = sent_to(&mut sent);
    let done = RemoteInput::Gesture { gesture: TouchGesture::SwitcherDone };
    assert!(matches!(&sent[..], [_, Out::Remote(last, _), Out::Leave] if *last == done), "{sent:?}");
}

/// What reached a PC that takes keys by their position, or doesn't, of
/// `keys`: code, scan code, extended, down.
fn typed_there(by_position: bool, keys: &[(u16, u16, bool, bool)]) -> Vec<nectarlink_core::RemoteInput> {
    let (mut flow, mut sent) = on_phone();
    (flow.to_pc, flow.by_position) = (true, by_position);
    for &(code, scan, extended, down) in keys {
        flow.handle(Event::Key { code, scan, extended, down });
    }
    let sent = sent_to(&mut sent).into_iter().filter_map(|out| match out {
        Out::Remote(input, _) => Some(input),
        _ => None,
    });
    sent.collect()
}

/// Which key is which on a Mac beside this PC (Discussion #432).
#[test]
fn a_macs_keys_are_as_picked_from_the_next_press_on() {
    use nectarlink_core::{KeyMod, RemoteInput};
    let (mut flow, mut sent) = on_phone();
    // A device of its own: the settings are the test process's.
    flow.edge.device = DeviceId([43; 32]);
    (flow.to_pc, flow.to_mac) = (true, true);
    let id = flow.edge.device.to_string();
    let pick = |mac_keys: &str| {
        crate::settings::set_beside_options_for(
            &id,
            crate::settings::BesideDeviceOptions {
                mac_keys: mac_keys.into(),
                mac_alt: "control".into(),
                ..Default::default()
            },
        );
    };
    let mut press = |flow: &mut Flow<Fake>, keys: &[(u16, u16, bool)]| {
        for &(code, scan, down) in keys {
            flow.handle(Event::Key { code, scan, extended: false, down });
        }
        let sent = sent_to(&mut sent).into_iter().filter_map(|out| match out {
            Out::Remote(input, _) => Some(input),
            _ => None,
        });
        sent.collect::<Vec<_>>()
    };
    let c = |mods: &[KeyMod]| vec![RemoteInput::Key { key: "c".into(), mods: mods.to_vec() }];
    const C: [(u16, u16, bool); 2] = [(0x43, 0x2E, true), (0x43, 0x2E, false)];
    let with = |code, scan| [&[(code, scan, true)][..], &C, &[(code, scan, false)]].concat();

    // To the Mac, `Ctrl` is Command, `Win` Control and `Alt` Option.
    for (choice, ctrl, win, alt) in [
        ("windows", KeyMod::Ctrl, KeyMod::Win, KeyMod::Alt),
        ("mac", KeyMod::Win, KeyMod::Alt, KeyMod::Ctrl),
        ("own", KeyMod::Ctrl, KeyMod::Win, KeyMod::Win),
    ] {
        pick(choice);
        for (code, scan, there) in [
            (vk::LCONTROL, 0x1D, ctrl),
            (vk::RCONTROL, 0x1D, ctrl),
            (vk::LWIN, 0x5B, win),
            (vk::RWIN, 0x5C, win),
            (vk::LMENU, 0x38, alt),
            (vk::RMENU, 0x38, alt),
        ] {
            assert_eq!(press(&mut flow, &with(code, scan)), c(&[there]), "{choice}: {code:#x}");
        }
    }

    // Control+Command, and AltGr where it types nothing: only the Alt counts.
    pick("mac");
    let both =
        [&[(vk::LCONTROL, 0x1D, true)][..], &with(vk::LMENU, 0x38), &[(vk::LCONTROL, 0x1D, false)]].concat();
    assert_eq!(press(&mut flow, &both), c(&[KeyMod::Ctrl, KeyMod::Win]));
    let altgr = [&[(vk::LCONTROL, 0x21D, true)][..], &with(vk::RMENU, 0x38), &[(vk::LCONTROL, 0x21D, false)]]
        .concat();
    assert_eq!(press(&mut flow, &altgr), c(&[KeyMod::Ctrl]));

    // Win on its own opens Spotlight while it's Control, and nothing as Option.
    let win = [(vk::LWIN, 0x5B, true), (vk::LWIN, 0x5B, false)];
    assert!(press(&mut flow, &win).is_empty());
    pick("windows");
    assert_eq!(press(&mut flow, &win).len(), 1);

    // Picked with Ctrl held: the next key has the new one, and letting go sends nothing.
    assert_eq!(press(&mut flow, &[&[(vk::LCONTROL, 0x1D, true)][..], &C].concat()), c(&[KeyMod::Ctrl]));
    pick("mac");
    assert_eq!(press(&mut flow, &C), c(&[KeyMod::Win]));
    assert!(press(&mut flow, &[(vk::LCONTROL, 0x1D, false)]).is_empty());

    // The mouse's back button is a shortcut of ours: it never changes.
    flow.handle(Event::BackButton);
    assert_eq!(press(&mut flow, &[]), [RemoteInput::Key { key: "left".into(), mods: vec![KeyMod::Alt] }]);
    // Another PC's keys never do either.
    flow.to_mac = false;
    assert_eq!(press(&mut flow, &with(vk::LCONTROL, 0x1D)), c(&[KeyMod::Ctrl]));
    crate::settings::set_beside_options_for(&id, Default::default());
}

/// The keys a language gives their meaning go by where they are, and the
/// rest by name, as to any PC (#1450).
#[test]
fn typing_on_another_pc_goes_by_the_keys_place() {
    use nectarlink_core::{KeyMod, RemoteInput};
    let press =
        |at, mods: &[KeyMod], altgr, caps| RemoteInput::Press { at, mods: mods.to_vec(), altgr, caps };
    let key = |key: &str, mods: &[KeyMod]| RemoteInput::Key { key: key.into(), mods: mods.to_vec() };
    const Q: (u16, u16) = (0x51, 0x10);
    let tap = |(code, scan): (u16, u16)| [(code, scan, false, true), (code, scan, false, false)];
    let within = |(code, scan, extended): (u16, u16, bool), inner: &[(u16, u16, bool, bool)]| {
        [&[(code, scan, extended, true)][..], inner, &[(code, scan, extended, false)]].concat()
    };
    const SHIFT: (u16, u16, bool) = (vk::LSHIFT, 0x2A, false);
    const CTRL: (u16, u16, bool) = (vk::LCONTROL, 0x1D, false);
    const ALTGR: (u16, u16, bool) = (vk::RMENU, 0x38, true);

    assert_eq!(typed_there(true, &tap(Q)), [press(0x10, &[], false, false)]);
    assert_eq!(typed_there(true, &within(SHIFT, &tap(Q))), [press(0x10, &[KeyMod::Shift], false, false)]);
    // Held, it's pressed again each time it repeats.
    let held = [(0x51, 0x10, false, true); 3];
    assert_eq!(typed_there(true, &held), vec![press(0x10, &[], false, false); 3]);
    // A dead key is that PC's to compose.
    assert_eq!(
        typed_there(true, &[tap((0xBA, 0x27)), tap((0x49, 0x17))].concat()),
        [press(0x27, &[], false, false), press(0x17, &[], false, false)]
    );
    // AltGr with the Ctrl Windows makes up, and the right Alt without.
    let made_up = [(vk::LCONTROL, 0x21D, false, true)];
    let altgr_q = [&made_up[..], &within(ALTGR, &tap(Q))].concat();
    assert_eq!(typed_there(true, &altgr_q), [press(0x10, &[], true, false)]);
    assert_eq!(typed_there(true, &within(ALTGR, &tap(Q))), [press(0x10, &[], true, false)]);
    // Shortcuts by their letter, and what has no language by name.
    assert_eq!(typed_there(true, &within(CTRL, &tap((0x43, 0x2E)))), [key("c", &[KeyMod::Ctrl])]);
    assert_eq!(
        typed_there(true, &[tap((vk::RETURN, 0x1C)), tap((vk::BACK, 0x0E))].concat()),
        [key("enter", &[]), key("backspace", &[])]
    );
    // The number pad with Num Lock on here, and off.
    assert_eq!(typed_there(true, &tap((0x67, 0x47))), [press(0x47, &[], false, false)]);
    assert_eq!(typed_there(true, &tap((vk::HOME, 0x47))), [key("home", &[])]);
    // Win on its own still opens Start there.
    assert_eq!(typed_there(true, &within((vk::LWIN, 0x5B, true), &[])), [key("win", &[])]);
    // To a PC from before this, never.
    let old = typed_there(false, &[tap(Q), tap((vk::RETURN, 0x1C))].concat());
    assert!(!old.iter().any(|input| matches!(input, RemoteInput::Press { .. })), "{old:?}");
    assert_eq!(old.last(), Some(&key("enter", &[])));
}

#[test]
fn the_language_and_caps_lock_switch_there() {
    use nectarlink_core::{KeyMod, RemoteInput, key_positions};
    let alt_shift = [
        (vk::LMENU, 0x38, false, true),
        (vk::LSHIFT, 0x2A, false, true),
        (vk::LSHIFT, 0x2A, false, false),
        (vk::LMENU, 0x38, false, false),
    ];
    let switch = RemoteInput::Press {
        at: key_positions::LEFT_SHIFT,
        mods: vec![KeyMod::Alt],
        altgr: false,
        caps: false,
    };
    assert_eq!(typed_there(true, &alt_shift), [switch]);
    assert!(typed_there(false, &alt_shift).is_empty(), "as before");

    // Held down it repeats, and turns over once.
    let caps = [
        (vk::CAPITAL, 0x3A, false, true),
        (vk::CAPITAL, 0x3A, false, true),
        (vk::CAPITAL, 0x3A, false, false),
        (0x51, 0x10, false, true),
    ];
    let press = |at| RemoteInput::Press { at, mods: vec![], altgr: false, caps: true };
    assert_eq!(typed_there(true, &caps), [press(key_positions::CAPS_LOCK), press(0x10)]);

    // Shift for a click isn't one on its own.
    let (mut flow, mut sent) = on_phone();
    (flow.to_pc, flow.by_position) = (true, true);
    let shift = |down| Event::Key { code: vk::LSHIFT, scan: 0x2A, extended: false, down };
    flow.handle(shift(true));
    flow.handle(Event::Button(1, true));
    flow.handle(Event::Button(1, false));
    flow.handle(shift(false));
    assert!(!sent_to(&mut sent).iter().any(|out| matches!(out, Out::Remote(..))));
    flow.handle(shift(true));
    flow.handle(shift(false));
    assert!(matches!(&sent_to(&mut sent)[..], [Out::Remote(RemoteInput::Press { .. }, _)]));
}

#[test]
fn an_arrow_or_a_shortcut_drops_the_accent() {
    for to_pc in [false, true] {
        for between in [vk::LEFT, vk::BACK, vk::ESCAPE] {
            let (mut flow, _sent) = on_phone();
            flow.to_pc = to_pc;
            flow.mods.accents.key(1, Stroke::default(), |_| Typed::Waits);
            // Shift on its own is for the next letter.
            flow.handle(Event::Key { code: vk::LSHIFT, scan: 0x2A, extended: false, down: true });
            assert!(flow.mods.accents.any_waiting());
            flow.handle(Event::Key { code: between, scan: 0, extended: false, down: true });
            assert!(!flow.mods.accents.any_waiting());
        }
        let (mut flow, _sent) = on_phone();
        flow.to_pc = to_pc;
        flow.mods.accents.key(1, Stroke::default(), |_| Typed::Waits);
        flow.handle(Event::Fired);
        assert!(!flow.mods.accents.any_waiting());
    }
}
