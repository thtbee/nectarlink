// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the mouse and keyboard do goes to the device they're on, in order.

use std::collections::HashMap;
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use nectarlink_core::{DeviceId, MirrorInput, PointerEdge, PointerMove, PointerScreen};

use super::{Event, flow::is_pc, lock, queue};
use crate::pointer_flow::{self, Answer, DragEvent, LagLog, Late, Pace};

/// What goes to the phone (or the other PC), in order.
#[derive(Debug)]
pub(crate) enum Out {
    Move(PointerMove),
    Input(MirrorInput),
    /// A key or text for the phone, pressed then.
    Typed(MirrorInput, Instant),
    /// A key or text for another PC (D432), pressed then.
    Remote(nectarlink_core::RemoteInput, Instant),
    /// Asks where the pointer is now: [`Event::Where`] has the answer.
    Where,
    Leave,
}

/// The mouse wants to go over to `device`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Enter {
    pub device: DeviceId,
    /// Where it comes in, `along` (0 to 1) of the way along that edge.
    pub edge: PointerEdge,
    pub along: f32,
    pub handoff: u32,
    /// A shortcut asked: then why it can't is said too.
    pub by_shortcut: bool,
}

/// Minimum gap between pre-warm pings to the same device.
const WARM_COOLDOWN: Duration = Duration::from_secs(5);

/// Sends a throttled, non-blocking ping to wake an idle link before the cursor
/// finishes pushing against the edge.
pub(super) fn warm(device: DeviceId) {
    static LAST_WARM: LazyLock<Mutex<HashMap<DeviceId, Instant>>> = LazyLock::new(Mutex::default);
    let Some(node) = crate::core_host::node() else { return };
    let now = Instant::now();
    {
        let mut map = lock(&LAST_WARM);
        if map.get(&device).is_some_and(|last| now.saturating_duration_since(*last) < WARM_COOLDOWN) {
            return;
        }
        map.insert(device, now);
    }
    crate::core_host::spawn(async move {
        node.warm_link(device).await;
    });
}

/// How often each device was asked to take the mouse. A flow that's gone can't tell
/// whether a new one has asked since.
#[derive(Debug, Default)]
struct Asks(Vec<(DeviceId, u32)>);

impl Asks {
    /// `device` is asked now: the number of that ask.
    fn next(&mut self, device: DeviceId) -> u32 {
        let at = self.0.iter().position(|(asked, _)| *asked == device).unwrap_or_else(|| {
            self.0.push((device, 0));
            self.0.len() - 1
        });
        self.0[at].1 = self.0[at].1.wrapping_add(1);
        self.0[at].1
    }

    /// Whether `device` wasn't asked again since `ask`. If it was, the mouse may be there
    /// for that one.
    fn is_last(&self, device: DeviceId, ask: u32) -> bool {
        self.0.contains(&(device, ask))
    }
}

static ASKS: Mutex<Asks> = Mutex::new(Asks(Vec::new()));

/// Asks the device to show its pointer: [`Event::Entered`] has the answer.
pub(super) fn enter(ask: Enter, events: mpsc::Sender<Event>) {
    let Enter { device, edge, along, handoff, by_shortcut } = ask;
    let number = lock(&ASKS).next(device);
    crate::core_host::spawn(async move {
        let Some(node) = crate::core_host::node() else {
            let _ = events.send(Event::Entered(handoff, device, Err("not started".into())));
            return;
        };
        let result = node.pointer_enter(device, edge, along).await;
        match &result {
            // At the edge too: the user's own setting keeps the mouse here, so say which.
            // Once a visit: after a refusal the mouse has to leave the edge to try again.
            Err(nectarlink_core::Error::AsksFirst) => crate::beside_shortcuts::tell_asks_first(device),
            Err(nectarlink_core::Error::PointerBusy) => crate::beside_shortcuts::tell_busy(device),
            Err(e) if by_shortcut => {
                let too_old = edge.is_level()
                    && node.peer_offers(device, nectarlink_core::MIRROR_POINTER)
                    && !node.peer_offers(device, nectarlink_core::MIRROR_POINTER_EDGES);
                crate::beside_shortcuts::say_cant_go_over(e, too_old, is_pc(device))
            }
            _ => {}
        }
        let news = news_of(handoff, device, result);
        let may_be_in = !matches!(news, Event::Entered(.., Err(_)));
        if events.send(news).is_err() && may_be_in && lock(&ASKS).is_last(device, number) {
            // Turned off meanwhile: the phone would keep its pointer up.
            let _ = node.pointer_leave(device).await;
        }
    });
}

/// What the flow hears of a device's answer. One that comes too late may have
/// let the mouse in.
fn news_of(handoff: u32, device: DeviceId, answer: nectarlink_core::Result<PointerScreen>) -> Event {
    match answer {
        Err(nectarlink_core::Error::Timeout) => Event::NoAnswer(handoff, device),
        answer => Event::Entered(handoff, device, answer.map_err(|e| e.to_string())),
    }
}

/// Moves of the mouse got here late: Windows, or this app, was held up.
pub(super) fn moves_waited(late: Late) {
    tracing::info!(worst_ms = late.worst_ms, times = late.times, "the PC's mouse moves waited on this PC");
}

/// Times the way to the other PC and back while the mouse moves there
/// (#1450): the question goes behind the moves and is answered in turn, so it
/// waits for whatever holds them up, on the network or over there.
#[derive(Default)]
struct WayThere {
    asked: Option<Instant>,
    waiting: Arc<AtomicBool>,
    log: Arc<Mutex<LagLog>>,
}

impl WayThere {
    /// How often it asks, while the mouse moves.
    const EVERY: std::time::Duration = std::time::Duration::from_millis(500);

    /// A move went out to `device`.
    fn moved(&mut self, node: &nectarlink_core::Node, device: DeviceId) {
        let now = Instant::now();
        if self.asked.is_some_and(|at| now.saturating_duration_since(at) < Self::EVERY)
            || self.waiting.swap(true, Ordering::AcqRel)
        {
            return;
        }
        self.asked = Some(now);
        let (node, waiting, log) = (node.clone(), self.waiting.clone(), self.log.clone());
        crate::core_host::spawn(async move {
            let answer = node.remote_check(device).await;
            waiting.store(false, Ordering::Release);
            // A connection that's gone has a line of its own.
            if matches!(answer, Ok(()) | Err(nectarlink_core::Error::Timeout)) {
                let late = lock(&log).note(pointer_flow::ms_since(now), Instant::now());
                if let Some(late) = late {
                    Self::say(late);
                }
            }
        });
    }

    fn finish(&self) {
        let late = lock(&self.log).finish();
        if let Some(late) = late {
            Self::say(late);
        }
    }

    fn say(late: Late) {
        tracing::info!(
            worst_ms = late.worst_ms,
            times = late.times,
            "the PC with the mouse on it answered late"
        );
    }
}

impl Out {
    /// Whether it's something typed that waited here too long to be typed now: it would land
    /// wherever the user is by then. Never what lets go of something held.
    fn is_too_late(&self, now: Instant) -> bool {
        use nectarlink_core::RemoteInput;
        let typed = match self {
            Out::Typed(MirrorInput::Text { .. } | MirrorInput::Key { .. }, typed) => typed,
            Out::Remote(
                RemoteInput::Text { .. } | RemoteInput::Key { .. } | RemoteInput::Press { .. },
                typed,
            ) => typed,
            _ => return false,
        };
        now.saturating_duration_since(*typed) > nectarlink_core::TYPED_TOO_LATE
    }
}

/// Sends to the phone in the order things happened, the moves merged to at most
/// 250 a second ([`Pace`]). A failed send gives the mouse back, if it's still
/// the `handoff` this sender is for.
pub(super) fn sender(device: DeviceId, handoff: u32) -> tokio::sync::mpsc::UnboundedSender<Out> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Out>();
    crate::core_host::spawn(async move {
        let Some(node) = crate::core_host::node() else { return queue(Event::Lost(handoff)) };
        let mut dropped = false;
        let mut held: Option<Out> = None;
        let mut pace = Pace::default();
        let mut wait: Option<tokio::task::JoinHandle<()>> = None;
        let mut way_there = is_pc(device).then(WayThere::default);
        loop {
            if wait.is_none()
                && let Some(until) = pace.waits_until()
            {
                // Tokio's timers end up to 16 ms late on Windows, a thread's sleep doesn't.
                wait = Some(tokio::task::spawn_blocking(move || {
                    std::thread::sleep(until.saturating_duration_since(Instant::now()));
                }));
            }
            let next = if let Some(out) = held.take() {
                Some(out)
            } else {
                let waited = async {
                    match wait.as_mut() {
                        Some(wait) => drop(wait.await),
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    biased;
                    out = rx.recv() => match out {
                        Some(out) => Some(out),
                        None => return,
                    },
                    () = waited => {
                        wait = None;
                        None
                    }
                }
            };
            let now = Instant::now();
            if next.as_ref().is_some_and(|out| out.is_too_late(now)) {
                if !std::mem::replace(&mut dropped, true) {
                    tracing::info!("keys waited too long for the device the mouse is on: not typed");
                }
                continue;
            }
            let (moves, then) = match next {
                Some(Out::Move(moved)) => (pace.push(moved, now), None),
                Some(other) => (Vec::from_iter(pace.flush(now)), Some(other)),
                None => (Vec::from_iter(pace.take_due(now)), None),
            };
            let mut result = Ok(());
            for moved in moves {
                result = node.pointer_move(device, moved).await;
                if result.is_err() {
                    break;
                }
                if let Some(way_there) = way_there.as_mut() {
                    way_there.moved(&node, device);
                }
            }
            if result.is_ok()
                && let Some(then) = then
            {
                result = match then {
                    // Taken by the pace above.
                    Out::Move(_) => Ok(()),
                    Out::Input(mut input) => {
                        if matches!(
                            input,
                            MirrorInput::Touch { action: nectarlink_core::TouchAction::Move, pointer: 0, .. }
                        ) {
                            loop {
                                match rx.try_recv() {
                                    Ok(Out::Input(
                                        next_touch @ MirrorInput::Touch {
                                            action: nectarlink_core::TouchAction::Move,
                                            pointer: 0,
                                            ..
                                        },
                                    )) => {
                                        input = next_touch;
                                    }
                                    Ok(other) => {
                                        held = Some(other);
                                        break;
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                        node.mirror_input(device, nectarlink_core::MIRROR_SCREEN, input).await
                    }
                    Out::Typed(input, typed) => node.mirror_typed(device, input, typed).await,
                    Out::Remote(input, typed) => node.remote_typed(device, input, typed).await,
                    Out::Where => {
                        // Asked here, behind the moves it's about, and awaited
                        // elsewhere: the moves go on meanwhile.
                        let node = node.clone();
                        crate::core_host::spawn(async move {
                            let answer = match node.pointer_where(device).await {
                                Ok(at) => Answer::At(at),
                                // A computer always can: another one's mouse took
                                // over there, on a version that lets it (0.1.7).
                                Err(nectarlink_core::Error::NotFound) if is_pc(device) => {
                                    tracing::info!("another mouse is on the other PC now");
                                    Answer::Failed
                                }
                                // "The phone's pointer isn't showing": Android
                                // 13 and older can't say where it is.
                                Err(nectarlink_core::Error::NotFound) => Answer::CantSay,
                                Err(e) => {
                                    tracing::info!(error = %e, "the phone didn't say where its pointer is");
                                    Answer::Failed
                                }
                            };
                            queue(Event::Where(handoff, answer));
                        });
                        Ok(())
                    }
                    Out::Leave => {
                        let _ = node.pointer_leave(device).await;
                        if let Some(way_there) = &way_there {
                            way_there.finish();
                        }
                        return;
                    }
                };
            }
            if let Err(e) = result {
                tracing::info!(error = %e, "the phone stopped taking the PC's mouse");
                queue(Event::Lost(handoff));
                // The connection may be fine, and the device would keep the mouse. After
                // the mouse is back here, which mustn't wait for this.
                let _ = node.pointer_leave(device).await;
                return;
            }
        }
    });
    tx
}

pub(super) fn send_drag_events(
    out: &tokio::sync::mpsc::UnboundedSender<Out>,
    buttons: u8,
    events: Vec<DragEvent>,
) {
    for ev in events {
        match ev {
            DragEvent::Touch(input) => {
                let _ = out.send(Out::Input(input));
            }
            DragEvent::SyncMove(dx, dy) => {
                let _ = out.send(Out::Move(PointerMove { dx, dy, buttons, wheel: 0 }));
            }
            DragEvent::Click => {
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: buttons | 1, wheel: 0 }));
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons, wheel: 0 }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All devices were turned off and on again while one was still being asked, and the
    /// mouse is there now: the first ask, given up, doesn't take it away.
    #[test]
    fn an_ask_that_was_given_up_leaves_a_later_visit_alone() {
        let (one, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut asks = Asks::default();
        let given_up = asks.next(one);
        assert!(asks.is_last(one, given_up));
        asks.next(other);
        assert!(asks.is_last(one, given_up), "another device's visit says nothing of this one");
        let later = asks.next(one);
        assert!(!asks.is_last(one, given_up) && asks.is_last(one, later));
    }

    /// After a pause of the network nothing old is typed, and nothing stays held.
    #[test]
    fn only_what_was_typed_goes_out_of_date() {
        use nectarlink_core::{RemoteInput, TouchGesture};
        let pressed = Instant::now();
        let (soon, late) = (pressed + Duration::from_millis(1_900), pressed + Duration::from_millis(2_100));
        let typed = [
            Out::Remote(RemoteInput::Text { text: "a".into() }, pressed),
            Out::Remote(RemoteInput::Key { key: "enter".into(), mods: Vec::new() }, pressed),
            Out::Remote(
                RemoteInput::Press { at: 0x1E, mods: Vec::new(), altgr: false, caps: false },
                pressed,
            ),
            Out::Typed(MirrorInput::Text { text: "a".into() }, pressed),
            Out::Typed(MirrorInput::Key { key: "enter".into() }, pressed),
        ];
        assert!(typed.iter().all(|out| !out.is_too_late(soon) && out.is_too_late(late)));
        let kept = [
            // It lets go of Alt over there.
            Out::Remote(RemoteInput::Gesture { gesture: TouchGesture::SwitcherDone }, pressed),
            Out::Move(PointerMove { dx: 0, dy: 0, buttons: 0, wheel: 0 }),
            Out::Leave,
        ];
        assert!(!kept.iter().any(|out| out.is_too_late(late)));
    }

    #[test]
    fn an_answer_that_didnt_come_in_time_is_no_refusal() {
        let device = DeviceId([1; 32]);
        let late = news_of(3, device, Err(nectarlink_core::Error::Timeout));
        assert!(matches!(late, Event::NoAnswer(3, to) if to == device));
        let refused = news_of(3, device, Err(nectarlink_core::Error::PointerBusy));
        assert!(matches!(refused, Event::Entered(3, _, Err(_))));
        let screen = PointerScreen { width: 1920, height: 1080, scale: 1.0 };
        assert!(matches!(news_of(3, device, Ok(screen)), Event::Entered(3, _, Ok(_))));
    }
}
