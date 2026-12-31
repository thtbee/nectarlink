// SPDX-License-Identifier: MPL-2.0
//! A PC's mouse on the device beside it, over datagrams
//! (`docs/protocol/mirror.md` §4.1.1): counting the moves on the PC, and
//! playing them on the device. Between two devices where one doesn't offer it,
//! every move is a `pointer.move` on the control stream, as before.

use std::{
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use nectarlink_protocol::{
    Envelope,
    messages::{PointerMove, types},
    pointer::{MotionPlayer, MotionSender, PLAY_EVERY, PointerAct, PointerMotion, STILL_AFTER},
};
use tokio_util::sync::CancellationToken;

use crate::{Result, node::Shared, remote::TokenBucket, session::Session};

/// Most datagrams taken each second, and at once: a PC sends 250 a second, and
/// after a pause of the network the ones from two seconds can come together.
const DATAGRAM_RATE_PER_SEC: f64 = 1000.0;
const DATAGRAM_BURST: f64 = 500.0;

/// Why a device doesn't take a PC's mouse now: another one is on it, or its own
/// is on yet another device. What [`Platform::pointer_enter`](crate::Platform::pointer_enter) fails with then.
pub const POINTER_BUSY: &str = "another mouse is here";
/// Its error code on the wire. An older PC reads one it doesn't know as any
/// failure, and keeps its mouse.
pub const ERR_POINTER_BUSY: &str = "POINTER_BUSY";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Milliseconds of this device's steady clock.
pub(crate) fn clock_ms() -> u32 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u32
}

// ---- The PC whose mouse it is ----

/// This PC's mouse on the other side of a session.
#[derive(Debug, Default)]
pub(crate) struct Outgoing {
    /// Held while a message is made and queued, so they go in the order they
    /// count in.
    mouse: tokio::sync::Mutex<Option<Counted>>,
}

#[derive(Debug)]
struct Counted {
    sender: MotionSender,
    moved_at: Instant,
    /// [`make_sure_when_still`] is on it.
    watched: bool,
}

/// A number for the next visit, for `pointer.enter`.
pub(crate) fn next_visit() -> u32 {
    static VISIT: AtomicU32 = AtomicU32::new(1);
    VISIT.fetch_add(1, Ordering::Relaxed)
}

/// The other side let the mouse in. `visit`: it was told of one, so the moves
/// go as datagrams.
pub(crate) async fn entered(session: &Session, visit: Option<u32>) {
    *session.pointer_out.mouse.lock().await = visit.map(|visit| Counted {
        sender: MotionSender::new(visit),
        moved_at: Instant::now(),
        watched: false,
    });
}

/// The mouse goes back.
pub(crate) async fn left(session: &Session) {
    *session.pointer_out.mouse.lock().await = None;
}

/// Sends a valid `moved`. A move alone goes as a datagram, a button or the
/// wheel on the stream.
pub(crate) async fn send(session: &Arc<Session>, moved: PointerMove) -> Result<()> {
    let mut mouse = session.pointer_out.mouse.lock().await;
    let Some(counted) = mouse.as_mut() else {
        return session.send(Envelope::new(types::POINTER_MOVE, &moved)?).await;
    };
    let PointerMove { dx, dy, buttons, wheel } = moved;
    if wheel != 0 || buttons != counted.sender.buttons() {
        let act = counted.sender.act(dx, dy, buttons, wheel);
        return session.send(Envelope::new(types::POINTER_ACT, &act)?).await;
    }
    let motion = counted.sender.moved(dx, dy, clock_ms());
    if session.send_datagram(motion.to_datagram().into()).is_err() {
        // This connection takes none.
        return session.send(Envelope::new(types::POINTER_MOTION, &motion)?).await;
    }
    counted.moved_at = Instant::now();
    if !std::mem::replace(&mut counted.watched, true) {
        tokio::spawn(make_sure_when_still(Arc::downgrade(session)));
    }
    Ok(())
}

/// Before a key, or anything else on the stream, that comes after moves: makes
/// sure they're done first.
pub(crate) async fn before_other_input(session: &Session) -> Result<()> {
    let mut mouse = session.pointer_out.mouse.lock().await;
    match mouse.as_mut().and_then(|counted| counted.sender.before_other_input()) {
        Some(act) => session.send(Envelope::new(types::POINTER_ACT, &act)?).await,
        None => Ok(()),
    }
}

/// Before asking where the pointer is: the last move goes on the stream too,
/// ahead of the question.
pub(crate) async fn before_where(session: &Session) -> Result<()> {
    let mut mouse = session.pointer_out.mouse.lock().await;
    match mouse.as_mut().and_then(|counted| counted.sender.make_sure(clock_ms())) {
        Some(motion) => session.send(Envelope::new(types::POINTER_MOTION, &motion)?).await,
        None => Ok(()),
    }
}

/// Once the mouse stands still: sends where it is on the stream, as no later
/// move makes up for a lost one.
async fn make_sure_when_still(session: std::sync::Weak<Session>) {
    let mut wait = STILL_AFTER;
    loop {
        tokio::time::sleep(wait).await;
        let Some(session) = session.upgrade() else { return };
        let mut mouse = session.pointer_out.mouse.lock().await;
        let Some(counted) = mouse.as_mut() else { return };
        let still = counted.moved_at.elapsed();
        if still < STILL_AFTER {
            wait = STILL_AFTER - still;
            continue;
        }
        counted.watched = false;
        if let Some(motion) = counted.sender.make_sure(clock_ms())
            && let Ok(env) = Envelope::new(types::POINTER_MOTION, &motion)
        {
            let _ = session.send(env).await;
        }
        return;
    }
}

// ---- The device the mouse is on ----

/// Another PC's mouse on this device.
#[derive(Debug)]
pub(crate) struct Incoming {
    player: Mutex<MotionPlayer>,
    limit: Mutex<TokenBucket>,
    /// A move came in.
    news: tokio::sync::Notify,
    /// Held while moves are taken from the player and done, so they're done in
    /// order.
    doing: tokio::sync::Mutex<()>,
    buttons: Mutex<Buttons>,
    over: CancellationToken,
}

/// What a mouse may hold here around an administrator prompt or its code box, while nothing
/// from elsewhere drives this device ([`crate::secure_desktop`]).
#[derive(Debug, Default)]
struct Buttons {
    /// Down on this device.
    down: bool,
    /// Pressed or held during a prompt: it's no press here, not even after it, until they're let go.
    ignored: bool,
}

impl Buttons {
    /// `moved` as it's done here: during a prompt (`held_back`) only what lets go.
    fn pass(&mut self, moved: PointerMove, held_back: bool) -> Option<PointerMove> {
        self.ignored = moved.buttons != 0 && (self.ignored || held_back);
        let was_down = self.down;
        let buttons = if self.ignored { 0 } else { moved.buttons };
        self.down = buttons != 0;
        if held_back {
            return was_down.then_some(PointerMove { dx: 0, dy: 0, buttons: 0, wheel: 0 });
        }
        Some(PointerMove { buttons, ..moved })
    }
}

fn incoming(session: &Session) -> Option<Arc<Incoming>> {
    lock(&session.pointer_in).clone()
}

/// Whose mouse is on this device: that session's, for as long as it lives.
pub(crate) type Guest = Mutex<Option<std::sync::Weak<Session>>>;

/// Lets the mouse of `session` in, unless another device's is here: the first
/// one keeps it, rather than lose it without a word.
pub(crate) fn let_in(shared: &Shared, session: &Arc<Session>) -> bool {
    let mut guest = lock(&shared.pointer_guest);
    let here = guest.as_ref().and_then(std::sync::Weak::upgrade).filter(|s| !s.cancel.is_cancelled());
    if here.is_some_and(|s| s.peer != session.peer) {
        return false;
    }
    *guest = Some(Arc::downgrade(session));
    true
}

/// The mouse of `session` went back, or didn't come in after all.
pub(crate) fn let_out(shared: &Shared, session: &Arc<Session>) {
    let mut guest = lock(&shared.pointer_guest);
    if guest.as_ref().is_some_and(|s| std::ptr::eq(s.as_ptr(), Arc::as_ptr(session))) {
        *guest = None;
    }
}

/// `next` took over from `before`, which still worked: a mouse that was here through that one
/// still is, and its moves come over the stream.
pub(crate) fn goes_on(shared: &Shared, before: &Arc<Session>, next: &Arc<Session>) {
    let mut guest = lock(&shared.pointer_guest);
    if guest.as_ref().is_some_and(|s| std::ptr::eq(s.as_ptr(), Arc::as_ptr(before))) {
        *guest = Some(Arc::downgrade(next));
    }
}

/// The mouse came in, with `visit` when its moves come as datagrams.
pub(crate) fn begin(shared: &Arc<Shared>, session: &Arc<Session>, visit: Option<u32>) {
    let mouse = visit.map(|visit| {
        Arc::new(Incoming {
            player: Mutex::new(MotionPlayer::new(visit)),
            limit: Mutex::new(TokenBucket::new(DATAGRAM_BURST, DATAGRAM_RATE_PER_SEC, Instant::now())),
            news: tokio::sync::Notify::new(),
            doing: Default::default(),
            buttons: Default::default(),
            over: session.cancel.child_token(),
        })
    });
    if let Some(mouse) = &mouse {
        tokio::spawn(play(Arc::downgrade(shared), session.clone(), mouse.clone()));
    }
    if let Some(before) = std::mem::replace(&mut *lock(&session.pointer_in), mouse) {
        before.over.cancel();
    }
}

/// The mouse goes, or comes in anew: no move of it is done after this.
pub(crate) async fn end(session: &Session) {
    let Some(mouse) = lock(&session.pointer_in).take() else { return };
    mouse.over.cancel();
    drop(mouse.doing.lock().await);
}

/// A datagram came over `session`.
pub(crate) fn handle_datagram(session: &Session, bytes: &[u8]) {
    let Some(mouse) = incoming(session) else { return };
    if !lock(&mouse.limit).take(Instant::now()) {
        return;
    }
    if let Ok(motion) = PointerMotion::from_datagram(bytes) {
        mouse.take(motion);
    }
}

/// `pointer.motion` came on the stream.
pub(crate) fn handle_motion(session: &Session, motion: PointerMotion) {
    if let Some(mouse) = incoming(session) {
        mouse.take(motion);
    }
}

/// `pointer.act` came: done before this returns, behind the moves before it.
pub(crate) async fn handle_act(shared: &Arc<Shared>, session: &Session, act: PointerAct) {
    let Some(mouse) = incoming(session).filter(|_| act.is_valid()) else { return };
    let doing = mouse.doing.lock().await;
    let moves = lock(&mouse.player).act(act, Instant::now());
    mouse.carry_out(shared, session, moves).await;
    drop(doing);
    // The moves after it that came first.
    mouse.news.notify_one();
}

/// Waits until the moves that came are done, before saying where the pointer is.
pub(crate) async fn settled(shared: &Arc<Shared>, session: &Session) {
    if let Some(mouse) = incoming(session) {
        while mouse.do_due(shared, session).await && !mouse.over.is_cancelled() {
            tokio::time::sleep(PLAY_EVERY).await;
        }
    }
}

/// Does the moves as they come in, until the mouse goes.
async fn play(shared: std::sync::Weak<Shared>, session: Arc<Session>, mouse: Arc<Incoming>) {
    let mut more = false;
    loop {
        tokio::select! {
            _ = mouse.over.cancelled() => return,
            _ = mouse.news.notified() => {}
            _ = tokio::time::sleep(PLAY_EVERY), if more => {}
        }
        let Some(shared) = shared.upgrade() else { return };
        more = mouse.do_due(&shared, &session).await;
    }
}

impl Incoming {
    fn take(&self, motion: PointerMotion) {
        lock(&self.player).motion(motion, Instant::now());
        self.news.notify_one();
    }

    /// Does what's due: whether more waits for its time.
    async fn do_due(&self, shared: &Arc<Shared>, session: &Session) -> bool {
        let _doing = self.doing.lock().await;
        let (moves, more) = {
            let mut player = lock(&self.player);
            (player.due(Instant::now()), player.waits())
        };
        self.carry_out(shared, session, moves).await;
        more
    }

    /// Moves this device's pointer, while that PC may. Moves it may not make
    /// are gone, as they are without datagrams: they don't come later.
    async fn carry_out(&self, shared: &Arc<Shared>, session: &Session, moves: Vec<PointerMove>) {
        let peer = session.peer;
        if moves.is_empty()
            || self.over.is_cancelled()
            || crate::mirror::pointer_taken(shared, &peer, false).is_err()
        {
            return;
        }
        let held_back = shared.secure_desktop.holds_input();
        if held_back {
            crate::input_drops::dropped(&peer, "screen", "secure_desktop");
        }
        let moves: Vec<PointerMove> = {
            let mut buttons = lock(&self.buttons);
            moves.into_iter().filter_map(|moved| buttons.pass(moved, held_back)).collect()
        };
        if moves.is_empty() {
            return;
        }
        let platform = shared.platform.clone();
        let _ = tokio::task::spawn_blocking(move || {
            for moved in moves {
                platform.pointer_move(&peer, moved);
            }
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn during_a_prompt_a_mouse_only_lets_go() {
        let go = |dx, buttons, wheel| PointerMove { dx, dy: 0, buttons, wheel };
        let let_go = Some(go(0, 0, 0));
        let mut buttons = Buttons::default();
        assert_eq!(buttons.pass(go(3, 1, 0), false), Some(go(3, 1, 0)));
        // What was down goes up, once, and nothing moves.
        assert_eq!(buttons.pass(go(3, 1, 0), true), let_go);
        assert_eq!(buttons.pass(go(3, 1, 0), true), None);
        assert_eq!(buttons.pass(go(3, 0, 1), true), None);
        assert_eq!(buttons.pass(go(0, 2, 0), true), None);
        // Pressed meanwhile and still held: it presses nothing afterwards either.
        assert_eq!(buttons.pass(go(5, 2, 0), false), Some(go(5, 0, 0)));
        assert_eq!(buttons.pass(go(0, 0, 0), false), Some(go(0, 0, 0)));
        assert_eq!(buttons.pass(go(0, 2, 0), false), Some(go(0, 2, 0)));
    }
}
