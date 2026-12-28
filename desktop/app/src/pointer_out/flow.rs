// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where the mouse is, and what everything it and the keyboard do means there:
//! the decisions, the same on every system. What only the system can do is
//! [`Os`]'s.

use std::sync::mpsc;
use std::time::Instant;

use nectarlink_core::{DeviceId, MirrorInput, PointerEdge, PointerMove, PointerScreen};

use super::{
    Event, Os, device_is_there,
    send::{Out, moves_waited, send_drag_events, sender},
};
use crate::pointer_flow::{
    self, Accents, Answer, AtTop, Bounds, DragScroll, EdgeWatch, FacingEdge, Held, KeyAction, LagLog, Lone,
    MacKeys, OnPhone, Paging, PcKey, Report, Side, Stroke, Typed, vk,
};

/// Modifier keys held, as the hooks saw them (they're swallowed, so Windows'
/// own key state doesn't change while the mouse is on the phone).
#[derive(Default)]
pub(crate) struct Mods {
    pub(crate) shift: bool,
    ctrl: bool,
    alt: bool,
    pub(crate) caps: bool,
    win: bool,
    /// Win went down and nothing else since: on its own, it opens Start.
    pub(crate) win_alone: bool,
    /// The right Alt, AltGr where the language here has one. `alt` is set too,
    /// and there `ctrl`, which Windows then makes up.
    altgr: bool,
    /// Ctrl is down on the keyboard, and the one Windows makes up for AltGr is.
    own_ctrl: bool,
    altgr_ctrl: bool,
    /// Caps Lock is down: it repeats, and turns over only once.
    caps_down: bool,
    /// Accents that wait for their letter. Dropped with these as the mouse goes over anew.
    pub(super) accents: Accents,
}

impl Mods {
    pub(super) fn key(&mut self, code: u16, down: bool) {
        match code {
            vk::SHIFT | vk::LSHIFT | vk::RSHIFT => self.shift = down,
            vk::CONTROL | vk::LCONTROL | vk::RCONTROL => self.ctrl = down,
            vk::MENU | vk::LMENU | vk::RMENU => {
                self.alt = down;
                if code == vk::RMENU {
                    self.altgr = down;
                    self.altgr_ctrl &= down;
                }
            }
            vk::CAPITAL => {
                if down && !self.caps_down {
                    self.caps = !self.caps;
                }
                self.caps_down = down;
            }
            vk::LWIN | vk::RWIN => {
                self.win = down;
                if down {
                    self.win_alone = true;
                }
            }
            _ if down => self.win_alone = false,
            _ => {}
        }
    }

    /// Which Ctrl it was, by its scan code.
    fn which_ctrl(&mut self, code: u16, scan: u16, down: bool) {
        if pointer_flow::is_altgr_ctrl(code, scan) {
            self.altgr_ctrl = down;
        } else if matches!(code, vk::CONTROL | vk::LCONTROL | vk::RCONTROL) {
            self.own_ctrl = down;
        }
    }

    /// With the modifiers `mods` (`MOD_*` bits) held since before the mouse
    /// went over. Their releases come too (`KeyTo::Both`).
    pub(super) fn already_held(mods: u32, caps: bool, right_alt: bool) -> Self {
        let ctrl = mods & pointer_flow::MOD_CONTROL != 0;
        let altgr = mods & pointer_flow::MOD_ALT != 0 && right_alt;
        Mods {
            shift: mods & pointer_flow::MOD_SHIFT != 0,
            ctrl,
            alt: mods & pointer_flow::MOD_ALT != 0,
            win: mods & pointer_flow::MOD_WIN != 0,
            caps,
            win_alone: false,
            altgr,
            own_ctrl: ctrl && !altgr,
            altgr_ctrl: ctrl && altgr,
            caps_down: false,
            accents: Accents::default(),
        }
    }

    pub(super) fn held(&self) -> Held {
        Held { ctrl: self.ctrl, alt: self.alt, shift: self.shift, win: self.win }
    }

    /// What's held on the keyboard itself, without the Ctrl that Windows makes
    /// up for AltGr.
    fn held_by_hand(&self) -> Held {
        Held { ctrl: self.own_ctrl, ..self.held() }
    }

    /// What's held besides the right Alt, for a key that goes by its position:
    /// with that one held, Ctrl and Alt come from it.
    fn held_with_altgr(&self) -> Held {
        let own = !self.altgr;
        Held { ctrl: self.ctrl && own, alt: self.alt && own, shift: self.shift, win: self.win }
    }

    /// What the key types on the PC's keyboard layout, with these held: with
    /// the accent typed before it, or nothing yet when it's one (#1450).
    /// `layout` is the one the window being typed into has, and `type_on` what
    /// it makes of some keys, one after the other.
    pub(crate) fn text(
        &mut self,
        layout: isize,
        code: u16,
        scan: u16,
        type_on: impl FnOnce(&[Stroke]) -> Typed,
    ) -> Option<String> {
        let stroke =
            Stroke { code, scan, shift: self.shift, ctrl: self.ctrl, alt: self.alt, caps: self.caps };
        self.accents.key(layout, stroke, type_on)
    }
}

pub(super) enum State {
    Watching(EdgeWatch),
    /// Asked the phone to show its pointer; the reply's on its way.
    Entering {
        /// Where it left the PC: on the edge, on `screen`, `along` (0 to 1) of
        /// the way along that.
        at: (i32, i32),
        screen: Bounds,
        along: f32,
        /// When it was asked.
        since: Instant,
        /// How long the mouse had pushed against the edge, when that's what
        /// asked: leaving the edge calls it off. `None` for a shortcut or a
        /// file dropped there.
        pushed_ms: Option<u32>,
    },
    OnPhone {
        track: OnPhone,
        out: tokio::sync::mpsc::UnboundedSender<Out>,
        buttons: u8,
        drag: DragScroll,
        asked_where: bool,
        /// How often the held cursor was found moved during this handoff: each
        /// time a move is lost (logged the first time, and as the mouse goes back).
        held_again: u32,
        entry_edge: Option<(i32, i32)>,
        /// When each page of Page Up and Page Down goes.
        paging: Paging,
    },
}

pub(super) struct Flow<O: Os> {
    pub(super) os: O,
    pub(super) device: DeviceId,
    pub(super) side: Side,
    pub(super) state: State,
    pub(super) mods: Mods,
    pub(super) events: mpsc::Sender<Event>,
    /// Another PC, not a phone (D432). Asked each time the mouse goes over:
    /// at startup the paired devices aren't loaded yet (#1450).
    pub(super) to_pc: bool,
    /// That PC is a Mac, whose keys are the user's choice (Discussion #432).
    pub(super) to_mac: bool,
    /// That PC takes keys by where they are on the keyboard (#1450). Asked
    /// each time too: it may have been updated.
    pub(super) by_position: bool,
    /// Modifiers pressed on their own there.
    pub(super) lone: Lone,
    /// Counts the times the mouse went over, so an answer or a failed send
    /// from an earlier time doesn't act on this one.
    pub(super) handoff: u32,
    /// The phone said it can't report where its pointer is during this
    /// connection: skip `pointer.where` on later handoffs until the phone
    /// disconnects (or the configured target changes) (#1455).
    pub(super) cant_say_where: bool,
    /// Where the cursor was when the shortcut took the mouse over (#1411):
    /// the shortcuts bring it back there. `None` when it went over the edge.
    pub(super) came_from: Option<(i32, i32)>,
    /// Where it left the PC's screen, to come back there.
    pub(super) left_at: (i32, i32),
    /// How long the mouse's moves wait here before they go on (#1450).
    pub(super) waited: LagLog,
}

/// Where a move to (`x`, `y`), which may be past an edge, leaves the cursor,
/// and the screen it's on then.
fn on_screen(os: &impl Os, side: Side, screens: &[Bounds], x: i32, y: i32) -> ((i32, i32), Bounds) {
    let within = |b: Bounds| (x.clamp(b.left, b.right - 1), y.clamp(b.top, b.bottom - 1));
    match pointer_flow::screen_of(screens, x, y).filter(|_| side.is_level()) {
        Some(screen) => (within(screen), screen),
        None => {
            let at = within(os.desktop());
            (at, os.screen_at(at.0, at.1))
        }
    }
}

/// The edge facing `device` on `side`, for the mouse at (`x`, `y`), which may
/// be past it.
fn facing_edge(os: &impl Os, device: &DeviceId, side: Side, x: i32, y: i32) -> FacingEdge {
    let screens = if side.is_level() { os.screens() } else { Vec::new() };
    let ((cx, cy), screen) = on_screen(os, side, &screens, x, y);
    let at_top = match side {
        Side::Left | Side::Right => AtTop::Nothing,
        Side::Top if !pointer_flow::faces_up(&screens, screen) => AtTop::Screen,
        // Only asked at the edge itself.
        Side::Top if y > screen.top => AtTop::Nothing,
        Side::Top => os.at_the_top(screen, cx, screen.top),
    };
    FacingEdge {
        desk: os.desktop(),
        screen,
        dpi: os.dpi_at(cx, cy),
        zone: crate::settings::beside_edge_zone(device),
        dwell_ms: crate::settings::beside_dwell_ms(device),
        at_top,
    }
}

/// Whether `device` types a key by where it is on the keyboard.
fn takes_positions(device: DeviceId) -> bool {
    crate::core_host::node().is_some_and(|node| node.peer_offers(device, nectarlink_core::INPUT_POSITIONS))
}

/// Whether `device` is a PC (a desktop or laptop) rather than a phone.
pub(super) fn is_pc(device: DeviceId) -> bool {
    use nectarlink_core::DeviceKind;
    crate::core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| {
            s.devices
                .iter()
                .find(|d| d.id == device)
                .is_some_and(|d| matches!(d.info.kind, DeviceKind::Desktop | DeviceKind::Laptop))
        })
    })
}

/// Whether `device` is a Mac.
fn is_mac(device: DeviceId) -> bool {
    crate::core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| s.devices.iter().find(|d| d.id == device).is_some_and(|d| d.info.os == "macos"))
    })
}

/// A PC that sees this one's screen in a window doesn't take its mouse over
/// the edge meanwhile: the two would steer each other in a circle.
fn looks_at_this_pc(device: DeviceId) -> Option<&'static str> {
    (crate::pc_mirror::active_peer() == Some(device) && is_pc(device)).then_some("that PC sees this screen")
}

/// Gives the PC its mouse and keyboard back if the flow's thread panics:
/// the hooks would swallow them until NectarLink quit.
impl<O: Os> Drop for Flow<O> {
    fn drop(&mut self) {
        if std::thread::panicking() && self.os.let_go() {
            crate::input_share::leave_remote();
        }
    }
}

impl<O: Os> Flow<O> {
    pub(super) fn new(device: DeviceId, side: Side, os: O, events: mpsc::Sender<Event>) -> Self {
        Flow {
            os,
            device,
            side,
            state: State::Watching(EdgeWatch::new(side)),
            mods: Mods::default(),
            events,
            to_pc: false,
            to_mac: false,
            by_position: false,
            lone: Lone::default(),
            handoff: 0,
            cant_say_where: false,
            came_from: None,
            left_at: (0, 0),
            waited: LagLog::default(),
        }
    }

    pub(super) fn track_for_handoff(
        &self,
        screen: PointerScreen,
        edge: PointerEdge,
        fraction: f32,
    ) -> OnPhone {
        let track = OnPhone::new(screen, edge, fraction);
        if self.cant_say_where { track.with_count_only() } else { track }
    }

    pub(super) fn run(mut self, rx: mpsc::Receiver<Event>) {
        self.os.start_thread();
        while let Some(event) = self.next_event(&rx) {
            if matches!(event, Event::Stop) {
                break;
            }
            self.handle(event);
        }
        self.come_back(None, "stopped");
        // An answer that's in already; one that comes later finds nobody
        // listening, and `go_over` takes care of it.
        for event in rx.try_iter() {
            if matches!(event, Event::Entered(..)) {
                self.handle(event);
            }
        }
    }

    /// The next event; `None` when nobody can send one any more. Pages that
    /// wait go to the phone in the meantime.
    pub(super) fn next_event(&mut self, rx: &mpsc::Receiver<Event>) -> Option<Event> {
        loop {
            let due = match &self.state {
                State::OnPhone { paging, .. } => paging.due(),
                _ => None,
            };
            let Some(due) = due else { return rx.recv().ok() };
            // Before the events: a mouse that moves on and on doesn't hold a page up.
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.next_page(Instant::now());
                continue;
            }
            match rx.recv_timeout(wait) {
                Ok(event) => return Some(event),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    pub(super) fn handle(&mut self, event: Event) {
        match (&mut self.state, event) {
            (State::Watching(watch), Event::Moved(x, y, ms, can_push)) => {
                if !can_push {
                    watch.clear_push();
                    // Clears a release the hooks missed, for the next move.
                    if self.os.buttons_held() {
                        watch.pressed();
                    }
                    return;
                }
                if watch.moved(x, y, ms, &facing_edge(&self.os, &self.device, self.side, x, y)) {
                    if let Some(why) = self.os.has_the_mouse().or_else(|| looks_at_this_pc(self.device)) {
                        tracing::debug!(why, "the mouse stays: an app here has it");
                        watch.disarm();
                        return;
                    }
                    tracing::debug!(x, y, "the mouse pushed against the edge facing the phone");
                    let pushed_ms = watch.pushed_ms();
                    if !self.os.buttons_held() {
                        self.go_over(x, y, None, Some(pushed_ms));
                    }
                }
            }
            (State::Watching(watch), Event::Pressed) => watch.pressed(),
            // The phone takes a moment to show its pointer. The mouse that has
            // moved on by then stays here (#1411), whoever moved it.
            (State::Entering { pushed_ms: Some(_), .. }, Event::Moved(x, y, ..)) => {
                if facing_edge(&self.os, &self.device, self.side, x, y).left_by(self.side, x, y) {
                    self.call_off("it left the edge");
                }
            }
            (State::Entering { pushed_ms: Some(_), .. }, Event::Pressed) => {
                self.call_off("a button went down")
            }
            (state, Event::FilesDropped { x, y, paths }) => {
                let watching = matches!(state, State::Watching(_));
                if watching {
                    self.go_over(x, y, None, None);
                }
                self.os.share(self.device, paths);
            }
            (
                State::Entering { at, screen: monitor, along, since, pushed_ms },
                Event::Entered(handoff, Ok(screen)),
            ) if handoff == self.handoff => {
                // A new local gesture can begin while the phone answers.
                // An app here keeps the mouse from the edge, not from the shortcut.
                if self.os.buttons_held() || (self.came_from.is_none() && self.os.has_the_mouse().is_some()) {
                    let _ = sender(self.device, self.handoff).send(Out::Leave);
                    self.come_back(None, "a local drag began");
                    return;
                }
                let ((x, py), fraction, monitor) = (*at, *along, *monitor);
                let (pushed_ms, answered_ms) = (*pushed_ms, pointer_flow::ms_since(*since));
                self.left_at = (x, py);
                let (cx, cy) = self.os.hold(monitor);
                let caps = self.os.caps_on();
                let edge: PointerEdge = self.side.phone_edge();
                let out = sender(self.device, self.handoff);
                let track = self.track_for_handoff(screen, edge, fraction);
                self.state = State::OnPhone {
                    track,
                    out,
                    buttons: 0,
                    drag: DragScroll::default(),
                    asked_where: false,
                    held_again: 0,
                    // Moves on their way were measured from where the cursor was.
                    entry_edge: Some(self.came_from.map_or((x - cx, py - cy), |(x, y)| (x - cx, y - cy))),
                    paging: Paging::default(),
                };
                // Asked once the hook sends releases here too, so none is missed.
                self.mods = Mods::already_held(self.os.mods(), caps, self.os.right_alt_held());
                self.lone = Lone::default();
                self.by_position = self.to_pc && takes_positions(self.device);
                crate::input_share::enter_remote(self.device);
                tracing::info!(
                    handoff = self.handoff,
                    width = screen.width,
                    height = screen.height,
                    scale = screen.scale,
                    pushed_ms,
                    answered_ms,
                    "the PC's mouse is on the phone"
                );
            }
            (State::Entering { .. }, Event::Entered(handoff, Err(reason))) if handoff == self.handoff => {
                tracing::info!(reason, "the phone can't take the PC's mouse");
                self.os.watch_keys(false);
                let mut watch = EdgeWatch::new(self.side);
                // Not again on every push: once back from the edge.
                watch.disarm();
                self.state = State::Watching(watch);
            }
            (
                State::OnPhone { track, out, buttons, drag, asked_where, held_again, entry_edge, .. },
                Event::Delta(dx, dy, ms),
            ) => {
                let waited = self.os.now_ms().wrapping_sub(ms);
                // A time ahead of now (another program's own) wraps around.
                let waited = if waited > u32::MAX / 2 { 0 } else { waited };
                if let Some(late) = self.waited.note(waited, Instant::now()) {
                    moves_waited(late);
                }
                // Moves are measured from where the cursor is held: one that
                // isn't there any more would add its distance to every move.
                if let Some((off_x, off_y)) = self.os.hold_again() {
                    *held_again = held_again.saturating_add(1);
                    if *held_again == 1 {
                        tracing::info!(off_x, off_y, "the held cursor had moved; held again");
                    }
                    return;
                }
                if pointer_flow::queued_edge_move(entry_edge, (dx, dy)) || (dx == 0 && dy == 0) {
                    return;
                }
                let step = track.moved(dx, dy, ms);
                if drag.is_active() {
                    if step.dx != 0 || step.dy != 0 {
                        let events = drag.moved(step.dx, step.dy, track.position(), track);
                        send_drag_events(out, *buttons, events);
                    }
                } else if step.dx != 0 || step.dy != 0 {
                    let _ = out.send(Out::Move(PointerMove {
                        dx: step.dx,
                        dy: step.dy,
                        buttons: *buttons,
                        wheel: 0,
                    }));
                }
                // At the edge facing the PC and pushing on: if the phone
                // already said it can't report its pointer position, come back
                // straight away; otherwise ask once at a time (#1455).
                if step.pushing_out && *buttons == 0 && !drag.is_active() {
                    if track.count_only() {
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "at the edge");
                    } else if !*asked_where {
                        *asked_where = true;
                        let _ = out.send(Out::Where);
                    }
                }
            }
            (State::OnPhone { track, asked_where, .. }, Event::Where(handoff, answer))
                if handoff == self.handoff =>
            {
                *asked_where = false;
                if answer == Answer::CantSay {
                    self.cant_say_where = true;
                    if !track.count_only() {
                        tracing::info!(
                            "the phone can't say where its pointer is; the PC follows its own count, allowing for Android speeding it up"
                        );
                    }
                }
                match track.answered(answer) {
                    Report::AtExit => {
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "at the edge");
                    }
                    Report::Stuck => {
                        tracing::info!("the phone's pointer isn't moving; the mouse comes back");
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "pointer stuck");
                    }
                    Report::NoAnswer => {
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "no answer");
                    }
                    Report::Elsewhere => {}
                }
            }
            (State::OnPhone { track, out, buttons, drag, paging, .. }, Event::Button(bit, down)) => {
                if down {
                    paging.stop();
                    self.lone.spoil();
                }
                if bit == 1 && !self.to_pc {
                    if down && *buttons == 0 && crate::settings::beside_drag_to_scroll(&self.device) {
                        drag.left_down(track.position());
                        return;
                    }
                    if !down && drag.is_active() {
                        let events = drag.left_up(track);
                        send_drag_events(out, *buttons, events);
                        return;
                    }
                }
                *buttons = if down { *buttons | bit } else { *buttons & !bit };
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: *buttons, wheel: 0 }));
            }
            (State::OnPhone { out, buttons, paging, .. }, Event::Wheel(notches)) => {
                paging.stop();
                self.lone.spoil();
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: *buttons, wheel: notches }));
            }
            (State::OnPhone { out, .. }, Event::BackButton) => {
                let back = if self.to_pc {
                    // Back in a browser or Explorer.
                    Out::Remote(nectarlink_core::RemoteInput::Key {
                        key: nectarlink_core::remote_keys::LEFT.into(),
                        mods: vec![nectarlink_core::KeyMod::Alt],
                    })
                } else {
                    Out::Input(MirrorInput::Key { key: nectarlink_core::mirror_keys::BACK.into() })
                };
                let _ = out.send(back);
            }
            (State::OnPhone { .. }, Event::Key { code, scan, extended, down }) => {
                self.key(code, scan, extended, down)
            }
            (_, Event::Fired) => {
                self.mods.win_alone = false;
                self.lone.spoil();
                self.mods.accents.forget();
            }
            (State::Watching(_), Event::Switch) => self.go_over_from_here(),
            (State::OnPhone { .. }, Event::Switch) => self.come_back_from_shortcut("shortcut"),
            // Pressed again before the phone answered: it stays.
            (State::Entering { .. }, Event::Switch) => self.come_back(None, "shortcut"),
            (State::OnPhone { out, .. }, Event::LockPhone) if !self.to_pc => {
                let key = nectarlink_core::mirror_keys::LOCK.into();
                let _ = out.send(Out::Input(MirrorInput::Key { key }));
                self.come_back_from_shortcut("the phone was locked");
            }
            // The mouse came back in the meantime.
            (_, Event::LockPhone) => crate::beside_shortcuts::lock(self.device),
            // Nobody waits for this one any more: the phone's pointer goes away again.
            (State::Watching(_), Event::Entered(_, Ok(_))) => {
                let _ = sender(self.device, self.handoff).send(Out::Leave);
            }
            (State::OnPhone { .. } | State::Entering { .. }, Event::Locked) => {
                self.come_back(None, "locked");
            }
            (_, Event::Lost(None)) => {
                self.cant_say_where = false;
                if matches!(self.state, State::OnPhone { .. }) {
                    self.come_back(None, "phone lost");
                }
            }
            (State::OnPhone { .. }, Event::Lost(Some(handoff))) if handoff == self.handoff => {
                self.come_back(None, "phone lost")
            }
            _ => {}
        }
    }

    fn key(&mut self, code: u16, scan: u16, extended: bool, down: bool) {
        let win_alone = self.mods.win_alone;
        let caps_repeats = code == vk::CAPITAL && down && self.mods.caps_down;
        self.mods.key(code, down);
        self.mods.which_ctrl(code, scan, down);
        if self.to_pc {
            if let Some(keys) = self.mac_keys() {
                return self.mac_key(code, scan, down, win_alone, keys);
            }
            // News of it can come after the mouse: only then was this PC allowed there.
            self.by_position |= down && takes_positions(self.device);
            if self.by_position && !caps_repeats && self.press(code, scan, extended, down) {
                return;
            }
            return self.pc_key(code, scan, down, win_alone);
        }
        let State::OnPhone { paging, .. } = &mut self.state else { return };
        if !down {
            if matches!(code, vk::PRIOR | vk::NEXT) {
                paging.released(code == vk::NEXT);
            }
            return;
        }
        let (ctrl, alt, shift) = (self.mods.ctrl, self.mods.alt, self.mods.shift);
        let action = pointer_flow::phone_key_action(code, ctrl, alt, shift, crate::settings::enter_sends());
        if action != KeyAction::Text && !vk::is_modifier(code) {
            self.mods.accents.forget();
        }
        // Back, Home or typing: pages that still wait were for what showed before.
        if !matches!(action, KeyAction::Page { .. } | KeyAction::Ignore) {
            paging.stop();
        }
        let input = match action {
            KeyAction::Key(key) => Some(MirrorInput::Key { key: key.into() }),
            KeyAction::Text => self.text(code, scan).map(|text| MirrorInput::Text { text }),
            KeyAction::NewLine => Some(MirrorInput::Text { text: "\n".into() }),
            KeyAction::Paste => self
                .os
                .clipboard()
                .filter(|text| !text.is_empty() && text.len() <= nectarlink_core::MIRROR_MAX_TEXT_BYTES)
                .map(|text| MirrorInput::Text { text }),
            KeyAction::Page { down } => return self.page(down),
            KeyAction::Leave => {
                let fraction = match &self.state {
                    State::OnPhone { track, .. } => track.along_fraction(),
                    _ => 0.5,
                };
                return self.come_back(Some(fraction), "ctrl+alt+esc");
            }
            KeyAction::Ignore => None,
        };
        if let (Some(input), State::OnPhone { out, .. }) = (input, &self.state) {
            let _ = out.send(Out::Input(input));
        }
    }

    /// What the key types on this PC's keyboard, as the window being typed into has it.
    fn text(&mut self, code: u16, scan: u16) -> Option<String> {
        let layout = self.os.layout();
        self.mods.text(layout, code, scan, |strokes| self.os.typed_on(layout, strokes))
    }

    /// A key for a PC that takes them by where they are on the keyboard
    /// (#1450): whether it went there so. Those without a language (Enter, the
    /// arrows, a shortcut's letter) go by name instead, as ever.
    fn press(&mut self, code: u16, scan: u16, extended: bool, down: bool) -> bool {
        use nectarlink_core::key_positions;
        let position = pointer_flow::key_position(code, scan, extended);
        let modifier = position.filter(|&at| key_positions::is_modifier(at));
        if modifier.is_none() && !pointer_flow::is_altgr_ctrl(code, scan) && down {
            self.lone.spoil();
        }
        // The Hangul key is where the right Alt is, and types as any other.
        if let Some(at) = modifier.filter(|_| vk::is_modifier(code)) {
            let Some((at, mods)) = self.lone.key(at, down, self.mods.held()) else { return true };
            return self.send_press(at, mods, false);
        }
        let Some(at) = position.filter(|_| down) else { return false };
        let held = self.mods.held_with_altgr();
        let by_name = match pointer_flow::pc_key(code, self.mods.held()) {
            PcKey::Text => false,
            // Caps Lock, the one modifier here that isn't held.
            PcKey::Ignore if at == key_positions::CAPS_LOCK => false,
            PcKey::Key(_) | PcKey::Ignore => !self.mods.altgr || held.win,
            PcKey::Leave => true,
        };
        if by_name {
            return false;
        }
        self.mods.accents.forget();
        self.send_press(at, held.mods(), self.mods.altgr)
    }

    /// Sends a press; whether there's a PC to send it to.
    fn send_press(&self, at: u16, mods: Vec<nectarlink_core::KeyMod>, altgr: bool) -> bool {
        let State::OnPhone { out, .. } = &self.state else { return false };
        let press = nectarlink_core::RemoteInput::Press { at, mods, altgr, caps: self.mods.caps };
        if press.is_valid() {
            let _ = out.send(Out::Remote(press));
        }
        true
    }

    /// Which key is which on the Mac the mouse is on, unless they're as on
    /// Windows. Read at each key, and each goes there whole, down and up: a
    /// new choice counts from the next one and leaves none held.
    fn mac_keys(&self) -> Option<MacKeys> {
        self.to_mac
            .then(|| crate::settings::beside_mac_keys(&self.device))
            .filter(|&keys| keys != MacKeys::AS_ON_WINDOWS)
    }

    /// A key while the mouse is on a Mac whose keys are `keys`.
    fn mac_key(&mut self, code: u16, scan: u16, down: bool, win_alone: bool, keys: MacKeys) {
        use nectarlink_core::RemoteInput;
        let usual = pointer_flow::pc_key(code, self.mods.held());
        // As ever: the way back, and letting go. Win on its own opens Spotlight only while it's the key it always was.
        if usual == PcKey::Leave || !down {
            return self.pc_key(code, scan, down, win_alone && keys.win == MacKeys::AS_ON_WINDOWS.win);
        }
        // What AltGr types here it types there; with any other key the right
        // Alt is the same as the left one.
        if usual == PcKey::Text && self.mods.altgr_ctrl {
            let text = self.text(code, scan);
            if text.is_some() || self.mods.accents.any_waiting() {
                if let Some(text) = text {
                    self.send_remote(RemoteInput::Text { text });
                }
                return;
            }
        }
        let held = self.mods.held_by_hand();
        match pointer_flow::mac_key(code, held) {
            PcKey::Key(key) => {
                self.mods.accents.forget();
                self.send_remote(RemoteInput::Key { key: key.into(), mods: keys.there(held).mods() });
            }
            PcKey::Text => {
                if let Some(text) = self.text(code, scan) {
                    self.send_remote(RemoteInput::Text { text });
                }
            }
            PcKey::Ignore | PcKey::Leave => {
                if !vk::is_modifier(code) {
                    self.mods.accents.forget();
                }
            }
        }
    }

    fn send_remote(&self, input: nectarlink_core::RemoteInput) {
        let State::OnPhone { out, .. } = &self.state else { return };
        if input.is_valid() {
            let _ = out.send(Out::Remote(input));
        }
    }

    /// A key while the mouse is on another PC (D432).
    fn pc_key(&mut self, code: u16, scan: u16, down: bool, win_alone: bool) {
        use nectarlink_core::RemoteInput;
        if !down {
            // Win pressed and let go on its own: Start over there.
            if (code == vk::LWIN || code == vk::RWIN) && win_alone {
                self.send_remote(RemoteInput::Key {
                    key: nectarlink_core::remote_keys::WIN.into(),
                    mods: Vec::new(),
                });
            }
            return;
        }
        let held = self.mods.held();
        let key = pointer_flow::pc_key(code, held);
        if key != PcKey::Text && !vk::is_modifier(code) {
            self.mods.accents.forget();
        }
        let input = match key {
            PcKey::Key(key) => Some(RemoteInput::Key { key: key.into(), mods: held.mods() }),
            PcKey::Text => self.text(code, scan).map(|text| RemoteInput::Text { text }),
            PcKey::Leave => {
                let fraction = match &self.state {
                    State::OnPhone { track, .. } => track.along_fraction(),
                    _ => 0.5,
                };
                return self.come_back(Some(fraction), "ctrl+alt+esc");
            }
            PcKey::Ignore => None,
        };
        if let Some(input) = input {
            self.send_remote(input);
        }
    }

    /// Page Up or Page Down was pressed, or repeats. Not while the left button
    /// scrolls: that finger is down already.
    fn page(&mut self, down: bool) {
        let State::OnPhone { drag, paging, .. } = &mut self.state else { return };
        if !drag.is_active() && paging.pressed(down, Instant::now()) {
            self.send_page(down);
        }
    }

    /// The page that waited, or the held key's next, if it's due at `now`.
    pub(super) fn next_page(&mut self, now: Instant) {
        let State::OnPhone { paging, .. } = &mut self.state else { return };
        if let Some(down) = paging.go_on(now) {
            self.send_page(down);
        }
    }

    /// One message a page: the phone does the rest, so nothing that happens
    /// here or on the way leaves it half done.
    fn send_page(&self, down: bool) {
        let State::OnPhone { track, out, buttons, .. } = &self.state else { return };
        let _ = out.send(Out::Input(track.page(down, *buttons == 0)));
    }

    /// The shortcut takes the mouse over, wherever the cursor is: at the edge
    /// facing the phone, as far along it as the cursor.
    fn go_over_from_here(&mut self) {
        if !device_is_there(self.device) {
            let offline = crate::bridge::app::describe(&nectarlink_core::Error::Offline);
            return crate::bridge::app::show_message(offline);
        }
        if let Some(why) = looks_at_this_pc(self.device) {
            tracing::debug!(why, "the mouse stays");
            return;
        }
        let Some((x, y)) = self.os.cursor().filter(|_| !self.os.buttons_held()) else { return };
        let desk = self.os.desktop();
        // The screens needn't all be as tall, or start at the same height.
        let beside = |edge: i32| {
            let screen = self.os.screen_at(edge, y);
            (edge, y.clamp(screen.top, screen.bottom - 1))
        };
        let edge = match self.side {
            Side::Left => beside(desk.left),
            Side::Right => beside(desk.right - 1),
            Side::Top => match pointer_flow::top_screen(&self.os.screens(), x) {
                Some(screen) => (x.clamp(screen.left, screen.right - 1), screen.top),
                None => (x, desk.top),
            },
        };
        self.go_over(edge.0, edge.1, Some((x, y)), None);
    }

    /// Back where the shortcut took the mouse from, or else at the edge it
    /// went over, as far along it as the phone's pointer.
    fn come_back_from_shortcut(&mut self, why: &'static str) {
        let fraction = match (self.came_from, &self.state) {
            (Some((x, y)), _) => {
                self.left_at = (x, y);
                None
            }
            (None, State::OnPhone { track, .. }) => Some(track.along_fraction()),
            (None, _) => None,
        };
        self.come_back(fraction, why);
    }

    /// Asks the phone to show its pointer, from the PC's mouse at (`x`, `y`).
    /// `came_from`: where the cursor was, when a shortcut asked. Then why it
    /// couldn't is said too. `pushed_ms`: how long it pushed against the edge,
    /// when that's what asked.
    fn go_over(&mut self, x: i32, y: i32, came_from: Option<(i32, i32)>, pushed_ms: Option<u32>) {
        self.came_from = came_from;
        self.to_pc = is_pc(self.device);
        self.to_mac = self.to_pc && is_mac(self.device);
        // The hook sees where a push would have gone, past the edge.
        let (at, screen) = on_screen(&self.os, self.side, &self.os.screens(), x, y);
        let (from, to) = self.side.span(screen);
        let fraction = pointer_flow::fraction(self.side.along(at.0, at.1), from, to);
        self.handoff = self.handoff.wrapping_add(1);
        self.state = State::Entering { at, screen, along: fraction, since: Instant::now(), pushed_ms };
        // In before the first key goes over.
        self.os.watch_keys(true);
        let (device, edge) = (self.device, self.side.phone_edge());
        let (events, handoff) = (self.events.clone(), self.handoff);
        crate::core_host::spawn(async move {
            let Some(node) = crate::core_host::node() else {
                let _ = events.send(Event::Entered(handoff, Err("not started".into())));
                return;
            };
            let result = node.pointer_enter(device, edge, fraction).await;
            match (&result, came_from) {
                // At the edge too: the user's own setting keeps the mouse here, so say which.
                // Once a visit: after a refusal the mouse has to leave the edge to try again.
                (Err(nectarlink_core::Error::AsksFirst), _) => {
                    crate::beside_shortcuts::tell_asks_first(device)
                }
                (Err(e), Some(_)) => {
                    let too_old = edge.is_level()
                        && node.peer_offers(device, nectarlink_core::MIRROR_POINTER)
                        && !node.peer_offers(device, nectarlink_core::MIRROR_POINTER_EDGES);
                    crate::beside_shortcuts::say_cant_go_over(e, too_old)
                }
                _ => {}
            }
            let result = result.map_err(|e| e.to_string());
            let entered = result.is_ok();
            if events.send(Event::Entered(handoff, result)).is_err() && entered {
                // Turned off meanwhile: the phone would keep its pointer up.
                let _ = node.pointer_leave(device).await;
            }
        });
    }

    /// The mouse moved on before the phone answered its push: it stays here,
    /// and can push again. The phone puts its pointer away once it has answered
    /// (`Event::Entered` with nobody waiting).
    fn call_off(&mut self, why: &'static str) {
        if let State::Entering { since, .. } = &self.state {
            let after_ms = pointer_flow::ms_since(*since);
            tracing::info!(why, handoff = self.handoff, after_ms, "the PC's mouse stays: called off");
        }
        self.come_back(None, why);
        self.state = State::Watching(EdgeWatch::new(self.side));
    }

    /// The mouse comes back to the PC, at the edge facing the phone,
    /// `fraction` of the way along it (or where it was held), for the reason `why`
    /// (logged).
    fn come_back(&mut self, fraction: Option<f32>, why: &'static str) {
        // By this flow's own word: the hook thread clears `ON_PHONE` too when it ends.
        let was_on_phone = matches!(self.state, State::OnPhone { .. });
        let mut held_again = 0;
        let mut at_exit_ms = None;
        if let State::OnPhone { track, out, buttons, drag, held_again: times, .. } = &mut self.state {
            held_again = *times;
            at_exit_ms = track.at_exit_ms(self.os.now_ms());
            if let Some(up) = drag.cancel(track) {
                let _ = out.send(Out::Input(up));
            }
            // Nothing stays held on the phone.
            if *buttons != 0 {
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: 0, wheel: 0 }));
            }
            let _ = out.send(Out::Leave);
        }
        if was_on_phone {
            let screen = self.os.screen_at(self.left_at.0, self.left_at.1);
            self.os.give_back(pointer_flow::return_point(self.side, self.left_at, fraction, screen));
            crate::input_share::leave_remote();
            if let Some(late) = self.waited.finish() {
                moves_waited(late);
            }
            tracing::info!(why, handoff = self.handoff, held_again, at_exit_ms, "the PC's mouse is back");
        }
        if !matches!(self.state, State::Watching(_)) {
            self.os.watch_keys(false);
        }
        let mut watch = EdgeWatch::new(self.side);
        watch.disarm();
        self.state = State::Watching(watch);
    }
}
